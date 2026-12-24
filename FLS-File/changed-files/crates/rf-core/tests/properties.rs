// Property tests: a rule that must hold for every input, tried on a few hundred generated ones. The example tests next to the code
// pin the cases someone thought of; these look for the ones nobody did.

use proptest::prelude::*;
use rf_core::format::duration;
use rf_core::rename::tidy_name;
use rf_core::sort::natural_cmp;
use rf_core::sortkeys::path_cmp;
use std::cmp::Ordering;

// Names made of the characters that matter (the forbidden ones, spaces, dots, digits, letters, a non-ASCII one), so the generator
// hits them far more often than a plain `any::<String>()` would.
fn namey() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[ab01 9.:/\\\\|*?<>\"\\-_Zİ\\x01]{0,24}").unwrap()
}

proptest! {
    // Guards issue 370: a name that tidy_name gives back must be one Windows accepts for a rename: none of `\ / : * ? " < > |`,
    // no control character, no space or dot at the end, no space at the start, no run of two spaces.
    #[test]
    fn tidy_name_gives_a_name_windows_accepts(s in namey()) {
        let t = tidy_name(&s);
        prop_assert!(!t.chars().any(|c| "\\/:*?\"<>|".contains(c) || (c as u32) < 0x20), "{t:?}");
        prop_assert!(!t.ends_with(' ') && !t.ends_with('.') && !t.starts_with(' '), "{t:?}");
        prop_assert!(!t.contains("  "), "{t:?}");
    }

    // Guards the live rename box: tidying a name that was already tidied must not change it again, or the text would
    // jump under the cursor on every keystroke.
    #[test]
    fn tidy_name_is_idempotent(s in namey()) {
        let once = tidy_name(&s);
        prop_assert_eq!(tidy_name(&once), once);
    }

    // Guards the file list's sort: natural_cmp must be a total order (a sort that is handed an inconsistent one may panic or
    // leave rows in an order that changes between frames). Antisymmetry, then transitivity.
    #[test]
    fn natural_cmp_is_a_total_order(a in namey(), b in namey(), c in namey()) {
        prop_assert_eq!(natural_cmp(&a, &a), Ordering::Equal);
        prop_assert_eq!(natural_cmp(&a, &b), natural_cmp(&b, &a).reverse());
        if natural_cmp(&a, &b) != Ordering::Greater && natural_cmp(&b, &c) != Ordering::Greater {
            prop_assert!(natural_cmp(&a, &c) != Ordering::Greater, "{a:?} {b:?} {c:?}");
        }
    }

    // Guards the Path sort and its ranks: folder paths compare as a total order, whatever slashes they are written with.
    #[test]
    fn path_cmp_is_a_total_order(a in namey(), b in namey(), c in namey()) {
        prop_assert_eq!(path_cmp(&a, &b), path_cmp(&b, &a).reverse());
        if path_cmp(&a, &b) != Ordering::Greater && path_cmp(&b, &c) != Ordering::Greater {
            prop_assert!(path_cmp(&a, &c) != Ordering::Greater, "{a:?} {b:?} {c:?}");
        }
    }

    // Guards the player clock shown in the list: "h:mm:ss" / "m:ss" reads back as the seconds it was made from, for any
    // number of seconds (hours go past 24 and do not roll over).
    #[test]
    fn duration_reads_back_as_its_seconds(secs in any::<u64>()) {
        let s = duration(secs);
        let parts: Vec<u64> = s.split(':').map(|p| p.parse().unwrap()).collect();
        let back = parts.iter().fold(0u64, |acc, p| acc * 60 + p);
        prop_assert_eq!(back, secs, "{}", s);
    }
}

/// Names made to meet in their first characters: digit runs with leading zeros and past any length a byte holds, both cases,
/// signs, accented, Turkish and Han letters.
fn close_name() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        "[abAB]{0,2}", "[0-3]{1,3}", "0{1,3}[0-9]", "[iI\u{131}\u{130}\u{e9}\u{f6}\u{212a}]", "[\u{4e00}-\u{4e04}]", "[_ .~\\[-]", Just("a".repeat(9)),
        (248usize..254, "[12]").prop_map(|(n, d)| d.repeat(n)), (248usize..254, "[12]").prop_map(|(n, d)| "0".repeat(n) + &d),
    ];
    proptest::collection::vec(part, 0..4).prop_map(|v| v.concat())
}

proptest! {
    // The list's sort works level by level (`fastsort`), not by asking `compare`: it must give the order `compare` gives.
    #[test]
    fn a_sorted_list_is_in_the_order_compare_gives(
        items in proptest::collection::vec((close_name(), any::<bool>(), 0u64..3, -2i64..2, 0u32..3), 0..90),
        key in 0usize..8, desc in any::<bool>(), folders in 0..3,
    ) {
        use rf_core::sort::{SortDir, SortKey, SortSpec, SortThen};
        use rf_core::{Entry, EntryKind};
        let keys = [SortKey::Name, SortKey::Modified, SortKey::Created, SortKey::Size, SortKey::Type, SortKey::Tag, SortKey::Path, SortKey::Sync];
        let spec = SortSpec { key: keys[key], dir: if desc { SortDir::Desc } else { SortDir::Asc }, dirs_first: folders == 1, files_first: folders == 2 };
        let entries: Vec<Entry> = items
            .iter()
            .map(|(n, d, size, t, a)| {
                let mut e = Entry::new(n, if *d { EntryKind::Dir } else { EntryKind::File }, *size, *t, -*t, [0, 0x1000, 0x80000][*a as usize]);
                e.cloud = *size == 1;
                e
            })
            .collect();
        let ranks: Vec<u32> = items.iter().map(|i| if i.4 == 2 { u32::MAX } else { i.4 }).collect();
        let all: Vec<u32> = (0..entries.len() as u32).collect();
        let whole = |v: &[u32]| { let mut w = v.to_vec(); w.sort_unstable(); w == all };

        let mut v = all.clone();
        spec.sort_indices_ranked(&entries, &ranks, &mut v);
        prop_assert!(whole(&v));
        for w in v.windows(2) {
            let (a, b) = (w[0] as usize, w[1] as usize);
            let o = spec.compare_ranked(&entries[a], ranks[a], &entries[b], ranks[b]);
            prop_assert!(o == Ordering::Less || (o == Ordering::Equal && a < b), "{:?} {:?}", entries[a], entries[b]);
        }
        if !spec.key.needs_ranks() {
            let then = SortThen::from_list(spec.key, &[(SortKey::Size, SortDir::Desc), (SortKey::Name, SortDir::Desc), (SortKey::Type, SortDir::Asc)]);
            let mut v = all.clone();
            spec.sort_indices_then(&then, &entries, &mut v);
            prop_assert!(whole(&v));
            for w in v.windows(2) {
                let (a, b) = (&entries[w[0] as usize], &entries[w[1] as usize]);
                prop_assert!(spec.compare_then(&then, a, b) != Ordering::Greater, "{a:?} {b:?}");
            }
        }
    }
}
