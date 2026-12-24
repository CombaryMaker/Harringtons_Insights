// Copyright (c) 2026 Michael Hugh Harrington. All rights reserved. See NOTICE.txt.

//! Finding a short ASCII text in names without case: what the filter box and the name index do for every name there is.
//!
//! Two bytes of the text, picked for being rare in file names, are looked for 16 places at a time; only a place that has both is
//! compared in full. [`Needle::mark_names`] goes over the index's name pool in one sweep instead of name by name.

/// An ASCII text to find, any case.
#[derive(Clone, Debug)]
pub struct Needle {
    text: Box<[u8]>,
    /// The places of the two bytes looked for (the same place for a text of one byte).
    at: [usize; 2],
}

/// How common a byte is in file names, roughly: higher is more common.
fn common(b: u8) -> u8 {
    match b.to_ascii_lowercase() {
        b'e' => 20,
        b't' | b's' | b'a' | b'i' => 18,
        b'r' | b'n' | b'o' => 17,
        b'c' | b'l' => 14,
        b'.' | b'_' | b'-' | b'd' | b'p' | b'm' => 13,
        b'0'..=b'9' => 12,
        b'u' | b'h' | b'f' | b'g' | b'b' | b' ' => 10,
        b'y' | b'x' | b'v' | b'w' | b'k' | b'j' => 6,
        _ => 3,
    }
}

/// `(b | or) == is` holds for `n` in either case (`is` is `n` with `or` set), and for no other letter.
fn probe(n: u8) -> (u8, u8) {
    if n.is_ascii_alphabetic() { (0x20, n | 0x20) } else { (0, n) }
}

impl Needle {
    /// `text` is ASCII; its case does not matter.
    pub fn new(text: &[u8]) -> Needle {
        debug_assert!(text.is_ascii());
        let mut at = [0, text.len().saturating_sub(1)];
        for (i, &b) in text.iter().enumerate() {
            if common(b) < common(text[at[0]]) {
                at[0] = i;
            }
        }
        if at[1] == at[0] && at[0] > 0 {
            at[1] = 0;
        }
        for (i, &b) in text.iter().enumerate() {
            if i != at[0] && common(b) < common(text[at[1]]) {
                at[1] = i;
            }
        }
        Needle { text: text.into(), at }
    }

    /// Is the text in `hay`, in any case? An empty text is in every name.
    pub fn is_in(&self, hay: &[u8]) -> bool {
        let n = self.text.len();
        if n == 0 {
            return true;
        }
        if hay.len() < n {
            return false;
        }
        self.find(hay, 0).is_some()
    }

    /// The first place of the text in `hay` at or after `from`.
    #[cfg(target_arch = "x86_64")]
    fn find(&self, hay: &[u8], from: usize) -> Option<usize> {
        use std::arch::x86_64::*;
        let n = self.text.len();
        let last = hay.len().checked_sub(n)?;
        let [p, q] = self.at;
        let ((op, ip), (oq, iq)) = (probe(self.text[p]), probe(self.text[q]));
        let far = p.max(q);
        let mut i = from;
        // SAFETY: SSE2 is part of every x86_64. Each load reads 16 bytes from `i + p` and `i + q`, and `i + far + 16 <= hay.len()`.
        unsafe {
            let (op, ip) = (_mm_set1_epi8(op as i8), _mm_set1_epi8(ip as i8));
            let (oq, iq) = (_mm_set1_epi8(oq as i8), _mm_set1_epi8(iq as i8));
            while i <= last && i + far + 16 <= hay.len() {
                let a = _mm_loadu_si128(hay.as_ptr().add(i + p).cast());
                let b = _mm_loadu_si128(hay.as_ptr().add(i + q).cast());
                let both = _mm_and_si128(_mm_cmpeq_epi8(_mm_or_si128(a, op), ip), _mm_cmpeq_epi8(_mm_or_si128(b, oq), iq));
                let mut m = _mm_movemask_epi8(both) as u32;
                while m != 0 {
                    let at = i + m.trailing_zeros() as usize;
                    if at <= last && self.stands_at(hay, at) {
                        return Some(at);
                    }
                    m &= m - 1;
                }
                i += 16;
            }
        }
        self.find_plain(hay, i)
    }

    #[cfg(not(target_arch = "x86_64"))]
    fn find(&self, hay: &[u8], from: usize) -> Option<usize> {
        let last = hay.len().checked_sub(self.text.len())?;
        let p = self.at[0];
        let c = self.text[p];
        let mut i = from;
        while i <= last {
            let window = &hay[i + p..=last + p];
            let hit = i + memchr::memchr2(c.to_ascii_lowercase(), c.to_ascii_uppercase(), window)?;
            if self.stands_at(hay, hit) {
                return Some(hit);
            }
            i = hit + 1;
        }
        None
    }

    #[cfg(target_arch = "x86_64")]
    fn find_plain(&self, hay: &[u8], from: usize) -> Option<usize> {
        let last = hay.len().checked_sub(self.text.len())?;
        let p = self.at[0];
        let (or, is) = probe(self.text[p]);
        (from..=last).find(|&i| hay[i + p] | or == is && self.stands_at(hay, i))
    }

    fn stands_at(&self, hay: &[u8], at: usize) -> bool {
        hay[at..at + self.text.len()].eq_ignore_ascii_case(&self.text)
    }

    /// Sets the bit of every name the text is in, for the names from `first` on that `out` has bits for: name `k` is
    /// `pool[off[k]..off[k + 1]]`, and its bit is bit `k - first`. A name with other letters than ASCII is asked of `other`
    /// instead. True when any bit was set.
    pub fn mark_names(&self, pool: &[u8], off: &[u32], first: usize, out: &mut [u64], other: impl Fn(&[u8]) -> bool) -> bool {
        let names = off.len() - 1;
        let end = names.min(first + out.len() * 64);
        if first >= end {
            return false;
        }
        let start_of = |k: usize| off[k] as usize;
        let mut any = false;
        let mut mark = |k: usize| {
            out[(k - first) / 64] |= 1 << ((k - first) % 64);
            any = true;
        };
        // Stretches of the pool that are plain ASCII are swept whole; a stretch that is not is gone over name by name.
        const STRETCH: usize = 32;
        let n = self.text.len();
        let mut k = first;
        while k < end {
            let to = (k + STRETCH).min(end);
            let bytes = &pool[start_of(k)..start_of(to)];
            if bytes.is_ascii() {
                let base = start_of(k);
                let mut name = k;
                let mut at = 0;
                while let Some(hit) = self.find(bytes, at) {
                    while start_of(name + 1) <= base + hit {
                        name += 1;
                    }
                    if base + hit + n <= start_of(name + 1) {
                        mark(name);
                        // on to the next name: one hit is enough
                        at = start_of(name + 1) - base;
                    } else {
                        // it runs over the end of the name into the next one
                        at = hit + 1;
                    }
                }
            } else {
                for name in k..to {
                    let b = &pool[start_of(name)..start_of(name + 1)];
                    if if b.is_ascii() { self.is_in(b) } else { other(b) } {
                        mark(name);
                    }
                }
            }
            k = to;
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(hay: &[u8], n: &[u8]) -> bool {
        n.is_empty() || (hay.len() >= n.len() && hay.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n)))
    }

    #[test]
    fn finds_what_a_plain_search_finds() {
        let hays = ["", "a", "Readme.MD", "asyncFunctionDeclaration15_es5.errors.txt", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab", "x@y`z[{", "0123456789abcdef0123456789ABCDEF"];
        for h in hays {
            for g in hays {
                for from in 0..=g.len() {
                    for to in from..=g.len() {
                        let n = &g.as_bytes()[from..to];
                        assert_eq!(Needle::new(n).is_in(h.as_bytes()), plain(h.as_bytes(), n), "{h:?} {:?}", &g[from..to]);
                    }
                }
            }
        }
        // `@` and a backtick are 0x20 apart, as a letter's two cases are, and are not the same sign
        assert!(!Needle::new(b"@").is_in(b"`") && !Needle::new(b"[").is_in(b"{"));
    }

    #[test]
    fn a_text_across_two_names_is_in_neither() {
        let names = ["ab", "cab", "", "şab", "CAB", "b", "ca", "b"];
        let (mut pool, mut off) = (Vec::new(), vec![0u32]);
        for n in names.iter().cycle().take(200) {
            pool.extend_from_slice(n.as_bytes());
            off.push(pool.len() as u32);
        }
        for first in [0, 64, 128] {
            let mut out = vec![0u64; 1];
            Needle::new(b"cab").mark_names(&pool, &off, first, &mut out, |_| true);
            for k in 0..64 {
                let want = names[(first + k) % 8];
                assert_eq!(out[0] >> k & 1 == 1, !want.is_ascii() || plain(want.as_bytes(), b"cab"), "{want}");
            }
        }
    }
}
