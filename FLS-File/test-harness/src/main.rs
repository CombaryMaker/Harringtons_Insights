#![allow(dead_code)]
mod m_old; mod m_new;
use std::{fs, path::Path, time::Instant, cmp::Ordering};
type Raw = (String, String, bool, u64, i64, i64, u32); // folder, name, dir, size, mtime, ctime, attrs
fn walk(d: &Path, deep: bool, out: &mut Vec<Raw>) {
    let mut dirs = vec![d.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let m = e.metadata().unwrap();
            let n = e.file_name().to_string_lossy().into_owned();
            if n == ".git" { continue }
            use std::os::unix::fs::MetadataExt;
            out.push((d.to_string_lossy().into_owned(), n, m.is_dir(), if m.is_dir() {0} else {m.len()}, m.mtime()*1000 + m.mtime_nsec()/1_000_000, m.ctime()*1000 + m.ctime_nsec()/1_000_000, 0));
            if deep && m.is_dir() { dirs.push(e.path()) }
        }
    }
}
fn race<A, B>(what: &str, runs: usize, mut a: impl FnMut() -> A, mut b: impl FnMut() -> B) {
    let (mut ta, mut tb) = (vec![], vec![]);
    for _ in 0..runs {
        let t = Instant::now(); std::hint::black_box(a()); ta.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now(); std::hint::black_box(b()); tb.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ta.sort_by(f64::total_cmp); tb.sort_by(f64::total_cmp);
    let (x, y) = (ta[runs / 2], tb[runs / 2]);
    println!("  {what:<34} {x:>9.3} ms {y:>9.3} ms  {:>6.2}x", x / y);
}
fn old_name_matches(pool: &[u8], off: &[u32], pattern: &str) -> Vec<u64> {
    let needle = pattern.to_ascii_lowercase(); let needle = needle.as_bytes();
    let names = off.len() - 1;
    let mut matched = vec![0u64; names.div_ceil(64)];
    for (w, word) in matched.iter_mut().enumerate() { for b in 0..64 {
        let k = w * 64 + b; if k >= names { break }
        let name = &pool[off[k] as usize..off[k + 1] as usize];
        let hit = if name.is_ascii() { name.len() >= needle.len() && name.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle)) }
            else { old::entry::fold_search(std::str::from_utf8(name).unwrap()).contains(pattern) };
        if hit { *word |= 1 << b }
    } }
    matched
}
fn new_name_matches(pool: &[u8], off: &[u32], pattern: &str) -> Vec<u64> {
    let names = off.len() - 1;
    let mut m = vec![0u64; names.div_ceil(64)];
    new::textfind::Needle::new(pattern.as_bytes()).mark_names(pool, off, 0, &mut m, |n| old::entry::fold_search(std::str::from_utf8(n).unwrap()).contains(pattern));
    m
}
fn main() {
    let collate = std::env::var("COLLATE").is_ok();
    if collate { // an order unlike code points, as a platform's is
        fn c(a: char, b: char) -> Ordering { (a as u32).reverse_bits().cmp(&(b as u32).reverse_bits()) }
        old::sort::set_char_collator(c); new::sort::set_char_collator(c);
    }
    if std::env::var("TURKISH").is_ok() { old::sort::set_turkish_collation(true); new::sort::set_turkish_collation(true); }
    let mut a = std::env::args().skip(1);
    let dir = a.next().unwrap(); let deep = a.next().unwrap() == "deep";
    let queries: Vec<String> = a.collect();
    let mut raw = vec![]; walk(Path::new(&dir), deep, &mut raw);
    // (every 7th folder/file gets a different tag rank: for exactness only, not timed)
    let n = raw.len();
    let runs = if n > 50_000 { 21 } else { 41 };
    println!("{dir} ({}): {n} entries, {} not plain ASCII", if deep {"with subfolders"} else {"one folder"}, raw.iter().filter(|r| !r.1.is_ascii()).count());
    println!("  {:<34} {:>12} {:>12}", "median", "original", "ours");
    macro_rules! make { ($c:ident) => { raw.iter().map(|r| $c::entry::Entry::new(&r.1, if r.2 {$c::entry::EntryKind::Dir} else {$c::entry::EntryKind::File}, r.3, r.4, r.5, r.6)).collect::<Vec<_>>() } }
    race("make the entries", runs, || make!(old), || make!(new));
    let (eo, en) = (make!(old), make!(new));
    for (a, b) in eo.iter().zip(&en) { assert_eq!(a.ext, b.ext); }
    macro_rules! spec { ($c:ident, $k:ident, $d:ident, $df:expr, $ff:expr) => { $c::sort::SortSpec { key: $c::sort::SortKey::$k, dir: $c::sort::SortDir::$d, dirs_first: $df, files_first: $ff } } }
    let ids: Vec<u32> = (0..n as u32).collect();
    let folders: Vec<&str> = raw.iter().map(|r| &*r.0).collect();
    let pr = old::sortkeys::rank_paths(folders.iter().copied());
    assert_eq!(pr, new::sortkeys::rank_paths(folders.iter().copied()));
    let tr: Vec<u32> = (0..n as u32).map(|i| if i % 7 == 0 { i % 5 } else { u32::MAX }).collect();
    let mut checked = 0;
    macro_rules! same { ($k:ident) => {{ // every direction and folder rule: the same names in the same places
        for (df, ff) in [(true, false), (false, true), (false, false)] {
            macro_rules! one { ($d:ident) => {{
                let (so, sn) = (spec!(old, $k, $d, df, ff), spec!(new, $k, $d, df, ff));
                for ranks in [&pr, &tr] {
                    let (mut x, mut y) = (ids.clone(), ids.clone());
                    so.sort_indices_ranked(&eo, ranks, &mut x); sn.sort_indices_ranked(&en, ranks, &mut y);
                    let mut z = y.clone(); z.sort_unstable(); assert!(z == ids);
                    for (&p, &q) in x.iter().zip(&y) { assert!(p == q || so.compare_ranked(&eo[p as usize], ranks[p as usize], &eo[q as usize], ranks[q as usize]) == Ordering::Equal, "{} {}", raw[p as usize].1, raw[q as usize].1); }
                    checked += 1;
                }
                let lo = [(old::sort::SortKey::Type, old::sort::SortDir::Desc), (old::sort::SortKey::Size, old::sort::SortDir::Asc), (old::sort::SortKey::Name, old::sort::SortDir::Desc)];
                let ln = [(new::sort::SortKey::Type, new::sort::SortDir::Desc), (new::sort::SortKey::Size, new::sort::SortDir::Asc), (new::sort::SortKey::Name, new::sort::SortDir::Desc)];
                for m in 1..=3 {
                    let (to, tn) = (old::sort::SortThen::from_list(so.key, &lo[..m]), new::sort::SortThen::from_list(sn.key, &ln[..m]));
                    let (mut x, mut y) = (ids.clone(), ids.clone());
                    so.sort_indices_then(&to, &eo, &mut x); sn.sort_indices_then(&tn, &en, &mut y);
                    for (&p, &q) in x.iter().zip(&y) { assert!(p == q || (if so.key.needs_ranks() { so.compare(&eo[p as usize], &eo[q as usize]) } else { so.compare_then(&to, &eo[p as usize], &eo[q as usize]) }) == Ordering::Equal, "{:?} {m} {:?} {:?}", so, raw[p as usize], raw[q as usize]); }
                    checked += 1;
                }
            }} }
            one!(Asc); one!(Desc);
        }
    }} }
    same!(Name); same!(Modified); same!(Created); same!(Size); same!(Type); same!(Sync); same!(Tag); same!(Path);
    macro_rules! t { ($w:expr, $k:ident, $d:ident) => { race($w, runs,
        || { let mut x = ids.clone(); spec!(old, $k, $d, true, false).sort_indices_ranked(&eo, &pr, &mut x); x },
        || { let mut x = ids.clone(); spec!(new, $k, $d, true, false).sort_indices_ranked(&en, &pr, &mut x); x }) } }
    t!("sort by name", Name, Asc); t!("sort by name, Z to A", Name, Desc); t!("sort by type", Type, Asc); t!("sort by size", Size, Desc); t!("sort by date", Modified, Desc);
    if deep { t!("sort by folder path", Path, Asc); }
    let to = old::sort::SortThen::from_list(old::sort::SortKey::Type, &[(old::sort::SortKey::Size, old::sort::SortDir::Desc)]);
    let tn = new::sort::SortThen::from_list(new::sort::SortKey::Type, &[(new::sort::SortKey::Size, new::sort::SortDir::Desc)]);
    race("sort by type, then size", runs, || { let mut x = ids.clone(); spec!(old, Type, Asc, true, false).sort_indices_then(&to, &eo, &mut x); x },
        || { let mut x = ids.clone(); spec!(new, Type, Asc, true, false).sort_indices_then(&tn, &en, &mut x); x });
    let mut sorted = ids.clone(); spec!(old, Name, Asc, true, false).sort_indices(&eo, &mut sorted);
    race("sort by name, already in order", runs, || { let mut x = sorted.clone(); spec!(old, Name, Asc, true, false).sort_indices(&eo, &mut x); x },
        || { let mut x = sorted.clone(); spec!(new, Name, Asc, true, false).sort_indices(&en, &mut x); x });
    let mut uniq: Vec<&str> = raw.iter().map(|r| &*r.1).collect(); uniq.sort_unstable(); uniq.dedup();
    // walk order, as the index keeps them
    let mut seen = std::collections::HashSet::new(); let (mut pool, mut off) = (vec![], vec![0u32]);
    for r in &raw { if seen.insert(&*r.1) { pool.extend_from_slice(r.1.as_bytes()); off.push(pool.len() as u32); } }
    let names: Vec<&str> = raw.iter().map(|r| &*r.1).collect();
    for q in &queries {
        let (fo, fnw) = (old::entry::Filter { query: q.clone(), ..Default::default() }, new::entry::Filter { query: q.clone(), ..Default::default() });
        let hits: Vec<bool> = eo.iter().map(|e| fo.accepts(e)).collect();
        assert!(hits == en.iter().map(|e| fnw.accepts(e)).collect::<Vec<_>>());
        checked += 1;
        race(&format!("filter box \"{q}\" ({} hits)", hits.iter().filter(|h| **h).count()), runs, || eo.iter().filter(|e| fo.accepts(e)).count(), || en.iter().filter(|e| fnw.accepts(e)).count());
        if !q.contains(['*', '?', ':']) && q.is_ascii() {
            assert!(old_name_matches(&pool, &off, q) == new_name_matches(&pool, &off, q)); checked += 1;
            race(&format!("name index \"{q}\""), runs, || old_name_matches(&pool, &off, q), || new_name_matches(&pool, &off, q));
        } else if !q.contains(':') {
            assert!(names.iter().all(|n| old::entry::matches_patterns(q, n) == new::entry::matches_patterns(q, n))); checked += 1;
            race(&format!("open/save dialog type \"{q}\""), runs, || names.iter().filter(|n| old::entry::matches_patterns(q, n)).count(), || names.iter().filter(|n| new::entry::matches_patterns(q, n)).count());
        }
        { let (mo, mn) = (m_old::Matcher::new(q), m_new::Matcher::new(q));
          assert!(names.iter().all(|n| mo.is_match(n) == mn.is_match(n))); checked += 1;
          race(&format!("subfolder search \"{q}\""), runs, || names.iter().filter(|n| mo.is_match(n)).count(), || names.iter().filter(|n| mn.is_match(n)).count()); }
        for from in [0, n / 3] { assert_eq!(old::entry::typeahead_row(&names, q, from), new::entry::typeahead_row(&names, q, from)); checked += 1; }
    }
    race("type-ahead, name not there", runs, || old::entry::typeahead_row(&names, "zzqx", 0), || new::entry::typeahead_row(&names, "zzqx", 0));
    println!("  {checked} result checks against the original: all the same");
}
