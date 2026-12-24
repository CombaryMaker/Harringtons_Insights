//! Opens real folders with two builds of rustyfiles in turn and times them with the project's own speed test (`rf_win::bench`).
//! Everything it reads and writes is in its own folder: the two programs' folders, `folders`, `settings`, RESULTS.txt.
use rf_win::bench::{App, AppKind, measure_open};
use std::{fmt::Write as _, path::Path, sync::atomic::AtomicBool, time::Duration};

const RUNS: usize = 11;

fn main() {
    let here = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let stop = AtomicBool::new(false);
    let mut out = String::new();
    let mut say = |s: String| { println!("{s}"); let _ = writeln!(out, "{s}"); };
    let app = |who: &str, sort: &str| {
        let cfg = here.join("settings").join(format!("{who}-{sort}"));
        std::fs::create_dir_all(&cfg).unwrap();
        // the project's own speed-test settings, plus the sort
        std::fs::write(cfg.join("settings.toml"), format!("restore_session = false\nrun_in_background = false\nauto_update = false\nstar_asked = true\nstarts = 1\nsearch_index = false\nname_index = false\ndirectlook_enabled = false\ntips_off = true\ndefault_sort = \"{sort}\"\n")).unwrap();
        App { kind: AppKind::Rustyfiles, exe: here.join(who).join("rustyfiles.exe"), env: vec![
            ("RUSTYFILES_MULTI_INSTANCE".into(), "1".into()),
            ("RUSTYFILES_CONFIG_DIR".into(), cfg.to_string_lossy().into_owned()),
            ("RUSTYFILES_MUTE".into(), "1".into()),
        ] }
    };
    say(format!("Rusty Files: original against speed upgrade, opening a folder. {RUNS} runs each, in turn, after 1 warm-up."));
    say(format!("{:?}", rf_win::bench::machine(&here)));
    // the folder of the project's own published speed test, made by its recipe (rf-app bench.rs `make_files`)
    let theirs = here.join("folders").join("rf-bench 100000");
    if !theirs.join(".rf-bench-done").exists() {
        println!("Making the project's own 100,000-file test folder (once)...");
        const EXTS: [&str; 10] = ["txt", "pdf", "docx", "zip", "mp3", "rs", "md", "json", "csv", "log"];
        std::fs::create_dir_all(&theirs).unwrap();
        let body = [b'x'; 600];
        for i in 0..100_000 {
            std::fs::write(theirs.join(format!("file {i:06}.{}", EXTS[i % EXTS.len()])), &body[..(i * 37) % 600]).unwrap();
        }
        std::fs::write(theirs.join(".rf-bench-done"), b"").unwrap();
    }
    let mut folders: Vec<_> = std::fs::read_dir(here.join("folders")).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    folders.sort();
    for dir in &folders {
        let n = std::fs::read_dir(dir).unwrap().count();
        say(format!("\n{} ({n} items)", dir.file_name().unwrap().to_string_lossy()));
        for sort in ["Name", "Modified", "Type"] {
            let apps = [app("original", sort), app("upgraded", sort)];
            let mut got: [Vec<(f64, f64)>; 2] = [vec![], vec![]];
            for run in 0..=RUNS {
                for k in if run % 2 == 0 { [0, 1] } else { [1, 0] } {
                    match measure_open(&apps[k], Path::new(dir), Duration::from_secs(45), &stop) {
                        Ok(r) if r.timed_out => say(format!("  {} timed out", ["original", "upgraded"][k])),
                        Ok(r) if run > 0 => got[k].push((r.settled_ms, r.cpu_ms)),
                        Ok(_) => {}
                        Err(e) => say(format!("  {} failed: {e}", ["original", "upgraded"][k])),
                    }
                }
            }
            for (what, pick) in [("ready", 0), ("processor time", 1)] {
                let mid = |v: &Vec<(f64, f64)>| { let mut v: Vec<f64> = v.iter().map(|x| if pick == 0 { x.0 } else { x.1 }).collect(); v.sort_by(f64::total_cmp); if v.is_empty() { (f64::NAN, f64::NAN, f64::NAN) } else { (v[v.len() / 2], v[0], v[v.len() - 1]) } };
                let (a, b) = (mid(&got[0]), mid(&got[1]));
                say(format!("  sorted by {sort:<9} {what:<15} original {:>7.1} ms ({:.0}-{:.0})   upgraded {:>7.1} ms ({:.0}-{:.0})   upgraded takes {:>5.1}% of the original's time", a.0, a.1, a.2, b.0, b.1, b.2, b.0 / a.0 * 100.0));
            }
        }
    }
    std::fs::write(here.join("RESULTS.txt"), out.replace('\n', "\r\n")).unwrap();
    println!("\nDone. Saved in RESULTS.txt. This window can be closed.");
    let _ = std::io::stdin().read_line(&mut String::new());
}
