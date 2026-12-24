// Copyright (c) 2026 Michael Hugh Harrington. All rights reserved. PATENT PENDING. See NOTICE.txt.

//! The order of a file list, worked out level by level instead of pair by pair.
//!
//! WHY: a comparison sort asks about ~n·log₂ n pairs, and each question walks two entries (two cache misses) and two names. Here
//! each level of the sort (folders first, the column, the name) is turned once into one plain number per entry; the numbers are
//! sorted, and only the entries a level could not tell apart go down to the next one. A name is the last level, read 8 bytes at a
//! time the same way, so most names are settled by one number.
//!
//! The order is exactly the one of [`SortSpec::compare`](crate::sort::SortSpec::compare) and its siblings. Entries that are equal
//! there in everything (the same name twice, in a list from several folders) keep the order they came in.

use std::cmp::Ordering;

use crate::entry::Entry;
use crate::sort::{NameKeys, SortDir};

/// One question of the sort, asked of the entries that all the questions before it left equal.
pub(crate) enum Level<'a> {
    /// A number per entry, smallest first (the direction is already in it).
    Num(&'a dyn Fn(u32, &Entry) -> u64),
    /// The shown name, in [`natural_cmp`](crate::sort::natural_cmp)'s order.
    Name(SortDir),
}

#[derive(Clone, Copy)]
struct Rec {
    k: u64,
    i: u32,
}

/// Under this many entries the names are compared directly, from where they are known to differ.
const SMALL: usize = 24;

pub(crate) fn sort(entries: &[Entry], levels: &[Level], idx: &mut [u32], collate: Option<fn(char, char) -> Ordering>) {
    let mut recs: Vec<Rec> = idx.iter().map(|&i| Rec { k: 0, i }).collect();
    let mut s = Sorter { entries, levels, keys: Keys::new(entries.len()), hard: None, collate };
    s.level(&mut recs, 0);
    for (to, r) in idx.iter_mut().zip(&recs) {
        *to = r.i;
    }
}

struct Sorter<'a> {
    entries: &'a [Entry],
    levels: &'a [Level<'a>],
    keys: Keys,
    /// The full weights of the names the byte keys stop short in, made when two of them first meet.
    hard: Option<NameKeys>,
    collate: Option<fn(char, char) -> Ordering>,
}

impl Sorter<'_> {
    fn level(&mut self, recs: &mut [Rec], l: usize) {
        if recs.len() < 2 {
            return;
        }
        let levels = self.levels;
        match levels.get(l) {
            None => recs.sort_unstable_by_key(|r| r.i),
            Some(Level::Num(f)) => {
                for r in recs.iter_mut() {
                    r.k = f(r.i, &self.entries[r.i as usize]);
                }
                sort_recs(recs);
                runs(recs, |run| self.level(run, l + 1));
            }
            Some(&Level::Name(dir)) => {
                for r in recs.iter() {
                    self.keys.make(r.i, self.entries[r.i as usize].shown());
                }
                self.names(recs, 0);
                if dir == SortDir::Desc {
                    // (entries equal by name go on to the next level after the turn, not before it)
                    recs.reverse();
                }
                self.same_names(recs, l);
            }
        }
    }

    /// Sorts by name, ascending, entries whose keys are alike in their first `at` bytes.
    fn names(&mut self, recs: &mut [Rec], at: usize) {
        if recs.len() < 2 {
            return;
        }
        if recs.len() <= SMALL {
            if recs.iter().any(|r| self.keys.stops_short(r.i)) {
                return self.names_in_full(recs);
            }
            let (keys, entries) = (&self.keys, self.entries);
            recs.sort_unstable_by(|a, b| {
                keys.rest(a.i, at).cmp(keys.rest(b.i, at)).then_with(|| entries[a.i as usize].shown().cmp(entries[b.i as usize].shown()))
            });
            return;
        }
        for r in recs.iter_mut() {
            r.k = self.keys.eight(r.i, at);
        }
        sort_recs(recs);
        runs(recs, |run| {
            // 0 is only ever past the end of a key: a last byte of 0 means these keys ended, all of them alike
            if run[0].k & 0xff != 0 {
                self.names(run, at + 8);
            } else if self.keys.stops_short(run[0].i) {
                self.names_in_full(run);
            } else {
                // alike in every weight: their exact bytes, as `natural_cmp` breaks the tie
                let entries = self.entries;
                run.sort_unstable_by(|a, b| entries[a.i as usize].shown().cmp(entries[b.i as usize].shown()));
            }
        });
    }

    /// Names with characters whose place the platform's collation gives.
    fn names_in_full(&mut self, recs: &mut [Rec]) {
        let entries = self.entries;
        if recs.len() <= SMALL && self.hard.is_none() {
            let c = self.collate;
            recs.sort_unstable_by(|a, b| crate::sort::natural_cmp_inner(c, entries[a.i as usize].shown(), entries[b.i as usize].shown()));
            return;
        }
        let keys = &self.keys;
        let hard = self.hard.get_or_insert_with(|| {
            let of: Vec<u32> = (0..entries.len() as u32).filter(|&i| keys.stops_short(i)).collect();
            NameKeys::new(entries, &of, self.collate)
        });
        recs.sort_unstable_by(|a, b| hard.compare(a.i, b.i, &entries[a.i as usize], &entries[b.i as usize]));
    }

    /// Hands each run of the very same name (a list from several folders has them) to the next level.
    fn same_names(&mut self, recs: &mut [Rec], l: usize) {
        let entries = self.entries;
        let name = |r: &Rec| entries[r.i as usize].shown();
        let mut from = 0;
        while from < recs.len() {
            let mut to = from + 1;
            while to < recs.len() && name(&recs[from]) == name(&recs[to]) {
                to += 1;
            }
            self.level(&mut recs[from..to], l + 1);
            from = to;
        }
    }
}

fn sort_recs(recs: &mut [Rec]) {
    // (a level that says the same of every entry, the size of folders for one, costs one pass)
    if recs.iter().any(|r| r.k != recs[0].k) {
        recs.sort_unstable_by_key(|r| r.k);
    }
}

/// Calls `f` for every run of two or more records with the same number.
fn runs(recs: &mut [Rec], mut f: impl FnMut(&mut [Rec])) {
    let mut from = 0;
    while from < recs.len() {
        let k = recs[from].k;
        let mut to = from + 1;
        while to < recs.len() && recs[to].k == k {
            to += 1;
        }
        if to - from > 1 {
            f(&mut recs[from..to]);
        }
        from = to;
    }
}

/// A byte key per name that compares, byte by byte, as [`natural_cmp`](crate::sort::natural_cmp) compares the names. A character
/// only the collation can place is [`PAST`], and the key stops there: two keys that both stop short at the same place need the
/// names themselves. No byte of a key is 0.
struct Keys {
    bytes: Vec<u8>,
    spans: Vec<(u32, u32)>,
    ascii: [u8; 128],
}

const PAST: u8 = 255;
const NO_KEY: (u32, u32) = (u32::MAX, 0);

impl Keys {
    fn new(entries: usize) -> Keys {
        let mut ascii = [0; 128];
        for (c, to) in ascii.iter_mut().enumerate() {
            *to = crate::sort::weight_byte(c as u8 as char).unwrap_or(PAST);
        }
        Keys { bytes: Vec::new(), spans: vec![NO_KEY; entries], ascii }
    }

    fn make(&mut self, i: u32, name: &str) {
        if self.spans[i as usize] != NO_KEY {
            return;
        }
        let start = self.bytes.len();
        let b = name.as_bytes();
        self.bytes.reserve(b.len() * 2 + 16);
        let mut at = 0;
        while at < b.len() {
            let c = b[at];
            if c.is_ascii_digit() {
                let end = at + b[at..].iter().take_while(|d| d.is_ascii_digit()).count();
                let run = &b[at..end];
                let digits = &run[run.iter().take_while(|&&d| d == b'0').count()..];
                // the value (longer is bigger), then the shorter run first: see `cmp_digits`. A length that does not fit a byte
                // is above all that do, and the key stops there.
                self.bytes.push(self.ascii[b'0' as usize]);
                if digits.len() > 250 {
                    self.bytes.push(PAST);
                    break;
                }
                self.bytes.push(digits.len() as u8 + 1);
                self.bytes.extend_from_slice(digits);
                if run.len() > 250 {
                    self.bytes.push(PAST);
                    break;
                }
                self.bytes.push(run.len() as u8 + 1);
                at = end;
            } else if c < 128 {
                self.bytes.push(self.ascii[c as usize]);
                at += 1;
            } else {
                let Some(ch) = name[at..].chars().next() else { break };
                match crate::sort::weight_byte(ch) {
                    Some(w) => self.bytes.push(w),
                    None => {
                        self.bytes.push(PAST);
                        break;
                    }
                }
                at += ch.len_utf8();
            }
        }
        self.spans[i as usize] = (start as u32, (self.bytes.len() - start) as u32);
    }

    fn key(&self, i: u32) -> &[u8] {
        let (start, len) = self.spans[i as usize];
        if len == 0 { &[] } else { &self.bytes[start as usize..(start + len) as usize] }
    }

    fn rest(&self, i: u32, at: usize) -> &[u8] {
        self.key(i).get(at..).unwrap_or(&[])
    }

    /// Eight bytes of the key from `at`, the first the most significant, zeros past its end.
    fn eight(&self, i: u32, at: usize) -> u64 {
        let rest = self.rest(i, at);
        match rest.first_chunk::<8>() {
            Some(b) => u64::from_be_bytes(*b),
            None => {
                let mut b = [0; 8];
                b[..rest.len()].copy_from_slice(rest);
                u64::from_be_bytes(b)
            }
        }
    }

    fn stops_short(&self, i: u32) -> bool {
        self.key(i).last() == Some(&PAST)
    }
}
