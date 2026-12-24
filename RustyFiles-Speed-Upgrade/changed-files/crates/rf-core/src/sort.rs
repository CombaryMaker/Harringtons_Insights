use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::entry::Entry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SortKey {
    #[default]
    Name,
    Modified,
    Created,
    Size,
    Type,
    /// By tag (the order of the tags in Settings, untagged last). Needs one rank per entry:
    /// see `sortkeys`. Stored apart from the five above in the layout file.
    Tag,
    /// By the folder the item lies in, then its name (results from several folders).
    Path,
    /// By the sync column's state (online only, here, always here, no state last).
    Sync,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

impl SortDir {
    pub fn flip(self) -> Self {
        match self {
            SortDir::Asc => SortDir::Desc,
            SortDir::Desc => SortDir::Asc,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SortSpec {
    pub key: SortKey,
    pub dir: SortDir,
    pub dirs_first: bool,
    /// Files before folders (Files' "sort files first"); both false = mixed.
    pub files_first: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        Self { key: SortKey::Name, dir: SortDir::Asc, dirs_first: true, files_first: false }
    }
}

impl SortSpec {
    /// Clicking a column header: same key flips direction, new key starts ascending
    /// (except dates/size which feel more natural newest/biggest first).
    pub fn toggled(self, key: SortKey) -> Self {
        if self.key == key {
            Self { dir: self.dir.flip(), ..self }
        } else {
            self.with_key(key)
        }
    }

    /// Choosing `key` from the Sort menu: the same key stays as it is, a new key starts in its natural direction, as a header
    /// click does (issue 4521: the menu kept the old direction, so "Date modified" after a sort by name came oldest first, and a
    /// second trip to the menu was needed for the newest first that File Explorer gives).
    pub fn with_key(self, key: SortKey) -> Self {
        if self.key == key {
            return self;
        }
        let dir = match key {
            SortKey::Modified | SortKey::Created | SortKey::Size => SortDir::Desc,
            _ => SortDir::Asc,
        };
        Self { key, dir, ..self }
    }

    /// Folders before files (or the reverse), when the spec asks; `None` = decided by the key.
    fn folder_order(&self, a: &Entry, b: &Entry) -> Option<Ordering> {
        if self.dirs_first && a.is_dir() != b.is_dir() {
            return Some(if a.is_dir() { Ordering::Less } else { Ordering::Greater });
        }
        if self.files_first && a.is_dir() != b.is_dir() {
            return Some(if a.is_dir() { Ordering::Greater } else { Ordering::Less });
        }
        None
    }

    /// An item with no sync state sorts after every item that has one, in both directions, the
    /// way an untagged item does in a tag sort (issue 2613).
    fn sync_none_order(&self, a: &Entry, b: &Entry) -> Option<Ordering> {
        if self.key != SortKey::Sync {
            return None;
        }
        use crate::sortkeys::SYNC_NONE;
        match (crate::sortkeys::sync_rank(a) == SYNC_NONE, crate::sortkeys::sync_rank(b) == SYNC_NONE) {
            (true, false) => Some(Ordering::Greater),
            (false, true) => Some(Ordering::Less),
            _ => None,
        }
    }

    fn directed(&self, ord: Ordering) -> Ordering {
        match self.dir {
            SortDir::Asc => ord,
            SortDir::Desc => ord.reverse(),
        }
    }

    /// Compares two entries by their own fields. The keys that need a value made beforehand
    /// (`Tag`, `Path`: see [`SortSpec::compare_ranked`]) fall back to the name here.
    pub fn compare(&self, a: &Entry, b: &Entry) -> Ordering {
        self.compare_with(a, b, || natural_cmp(a.shown(), b.shown()))
    }

    /// [`compare`](Self::compare) with the order of the two names handed in: `names` is asked
    /// only where the name decides, and must give [`natural_cmp`]'s order (a sort gives it from
    /// [`NameKeys`]).
    fn compare_with(&self, a: &Entry, b: &Entry, names: impl FnOnce() -> Ordering) -> Ordering {
        if let Some(o) = self.folder_order(a, b) {
            return o;
        }
        if let Some(o) = self.sync_none_order(a, b) {
            return o;
        }
        let primary = match self.key {
            SortKey::Name | SortKey::Tag | SortKey::Path => Ordering::Equal,
            SortKey::Modified => a.modified_ms.cmp(&b.modified_ms),
            SortKey::Created => a.created_ms.cmp(&b.created_ms),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Type => a.ext.cmp(&b.ext),
            SortKey::Sync => crate::sortkeys::sync_rank(a).cmp(&crate::sortkeys::sync_rank(b)),
        };
        self.directed(primary.then_with(names))
    }

    /// [`compare`](Self::compare) by the key alone, without breaking ties by name: entries the
    /// key cannot tell apart compare equal, so a second sort can order them (the items inside
    /// one group of a grouped list, sorted by the column the user picked).
    pub fn compare_key(&self, a: &Entry, b: &Entry) -> Ordering {
        if let Some(o) = self.folder_order(a, b) {
            return o;
        }
        if let Some(o) = self.sync_none_order(a, b) {
            return o;
        }
        let primary = match self.key {
            SortKey::Name | SortKey::Tag | SortKey::Path => natural_cmp(a.shown(), b.shown()),
            SortKey::Modified => a.modified_ms.cmp(&b.modified_ms),
            SortKey::Created => a.created_ms.cmp(&b.created_ms),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Type => a.ext.cmp(&b.ext),
            SortKey::Sync => crate::sortkeys::sync_rank(a).cmp(&crate::sortkeys::sync_rank(b)),
        };
        self.directed(primary)
    }

    /// [`compare`](Self::compare) for the keys that sort by a rank made beforehand (one `u32` per
    /// entry: `ra`, `rb`). A tag sort keeps the entries without a tag ([`crate::sortkeys::NO_RANK`])
    /// last in both directions, the way folders stay first; ties are broken by name.
    pub fn compare_ranked(&self, a: &Entry, ra: u32, b: &Entry, rb: u32) -> Ordering {
        self.compare_ranked_with(a, ra, b, rb, || natural_cmp(a.shown(), b.shown()))
    }

    /// [`compare_ranked`](Self::compare_ranked) with the order of the two names handed in (see
    /// [`compare_with`](Self::compare_with)).
    fn compare_ranked_with(&self, a: &Entry, ra: u32, b: &Entry, rb: u32, names: impl FnOnce() -> Ordering) -> Ordering {
        if !self.key.needs_ranks() {
            return self.compare_with(a, b, names);
        }
        if self.key == SortKey::Path {
            // The folder of the hit comes first, so every folder's hits stay one run. "Folders
            // first" then applies inside a folder (a directory leads its own folder's hits);
            // putting every directory before every file would split each folder's hits in two.
            let by_folder = self.directed(ra.cmp(&rb));
            if by_folder != Ordering::Equal {
                return by_folder;
            }
            return self.folder_order(a, b).unwrap_or_else(|| self.directed(names()));
        }
        if let Some(o) = self.folder_order(a, b) {
            return o;
        }
        if self.key == SortKey::Tag {
            use crate::sortkeys::NO_RANK;
            match (ra == NO_RANK, rb == NO_RANK) {
                (true, false) => return Ordering::Greater,
                (false, true) => return Ordering::Less,
                _ => {}
            }
        }
        self.directed(ra.cmp(&rb).then_with(names))
    }

    /// Sorts indices into `entries` (we sort indices, not entries, so re-sorting is cheap).
    pub fn sort_indices(&self, entries: &[Entry], idx: &mut [u32]) {
        // Directory listings often arrive in name order. For a large listing, checking that
        // order avoids building a key for every name when there is nothing to rearrange.
        if self.key == SortKey::Name
            && idx.len() >= 20_000
            // A change at the end is common after a listing is updated.
            && self.compare(&entries[idx[idx.len() - 2] as usize], &entries[idx[idx.len() - 1] as usize]) != Ordering::Greater
            && idx.windows(2).all(|w| self.compare(&entries[w[0] as usize], &entries[w[1] as usize]) != Ordering::Greater)
        {
            return;
        }
        self.sort_levels(&SortThen::NONE, entries, &[], idx);
    }

    /// [`sort_indices`](Self::sort_indices) with one rank per entry (`ranks[i]` for `entries[i]`;
    /// a missing rank counts as none). Keys that need no rank sort as usual.
    pub fn sort_indices_ranked(&self, entries: &[Entry], ranks: &[u32], idx: &mut [u32]) {
        if !self.key.needs_ranks() {
            return self.sort_indices(entries, idx);
        }
        self.sort_levels(&SortThen::NONE, entries, ranks, idx);
    }

    /// The sort as the questions [`compare_ranked`](Self::compare_ranked) and [`compare_then`](Self::compare_then) ask in turn,
    /// each a number per entry (see `fastsort`). `ranks` is read for a key that needs one; empty, such a key sorts by name.
    fn sort_levels(&self, then: &SortThen, entries: &[Entry], ranks: &[u32], idx: &mut [u32]) {
        use crate::fastsort::Level;
        use crate::sortkeys::{NO_RANK, SYNC_NONE, sync_rank};
        // the direction is in the number: descending is its complement
        let turn = |dir: SortDir, k: u64| if dir == SortDir::Asc { k } else { !k };
        let signed = |t: i64| t as u64 ^ (1 << 63);
        let chain: Vec<(SortKey, SortDir)> = std::iter::once((self.key, self.dir)).chain(then.to_list()).collect();
        let exts = if chain.iter().any(|c| c.0 == SortKey::Type) { ext_ranks(entries, idx) } else { Vec::new() };
        let ranked = !ranks.is_empty();
        let rank = |i: u32| ranks.get(i as usize).copied().unwrap_or(NO_RANK);

        let folder = |_: u32, e: &Entry| u64::from(e.is_dir() != self.dirs_first);
        let by_path = |i: u32, _: &Entry| turn(self.dir, u64::from(rank(i)));
        // (no tag: last in both directions)
        let by_tag = |i: u32, _: &Entry| if rank(i) == NO_RANK { u64::MAX } else { turn(self.dir, u64::from(rank(i))) & (u64::MAX >> 1) };
        type Num<'a> = Box<dyn Fn(u32, &Entry) -> u64 + 'a>;
        let nums: Vec<Option<Num>> = chain
            .iter()
            .map(|&(key, dir)| -> Option<Num> {
                match key {
                    SortKey::Name | SortKey::Tag | SortKey::Path => None,
                    SortKey::Modified => Some(Box::new(move |_, e| turn(dir, signed(e.modified_ms)))),
                    SortKey::Created => Some(Box::new(move |_, e| turn(dir, signed(e.created_ms)))),
                    SortKey::Size => Some(Box::new(move |_, e| turn(dir, e.size))),
                    SortKey::Type => Some(Box::new({
                        let exts = &exts;
                        move |i, _| turn(dir, u64::from(exts[i as usize]))
                    })),
                    // (no state: last in both directions)
                    SortKey::Sync => Some(Box::new(move |_, e| match sync_rank(e) {
                        SYNC_NONE => u64::MAX,
                        s => turn(dir, u64::from(s)) & (u64::MAX >> 1),
                    })),
                }
            })
            .collect();

        let mut levels: Vec<Level> = Vec::new();
        // The folder of the hit comes first in a sort by path (see `compare_ranked_with`).
        if ranked && self.key == SortKey::Path {
            levels.push(Level::Num(&by_path));
        }
        if self.dirs_first || self.files_first {
            levels.push(Level::Num(&folder));
        }
        if ranked && self.key == SortKey::Tag {
            levels.push(Level::Num(&by_tag));
        }
        for (num, &(_, dir)) in nums.iter().zip(&chain) {
            levels.push(match num {
                Some(f) => Level::Num(f),
                None => Level::Name(dir),
            });
        }
        // what is left is decided by the name: in the direction of the only key, ascending under several
        if !matches!(levels.last(), Some(Level::Name(_))) {
            levels.push(Level::Name(if then.is_empty() { self.dir } else { SortDir::Asc }));
        }
        crate::fastsort::sort(entries, &levels, idx, COLLATOR.get().copied());
    }
}

/// The place of each entry's extension among the extensions of the list, by entry index.
fn ext_ranks(entries: &[Entry], idx: &[u32]) -> Vec<u32> {
    let mut ids: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    let mut names: Vec<&str> = Vec::new();
    let mut out = vec![0u32; entries.len()];
    // (neighbours mostly share the very same `Arc`: the listing hands out one per extension)
    let mut last: Option<(*const u8, usize, u32)> = None;
    for &i in idx {
        let ext: &str = &entries[i as usize].ext;
        let id = match last {
            Some((p, n, id)) if p == ext.as_ptr() && n == ext.len() => id,
            _ => *ids.entry(ext).or_insert_with(|| {
                names.push(ext);
                names.len() as u32 - 1
            }),
        };
        last = Some((ext.as_ptr(), ext.len(), id));
        out[i as usize] = id;
    }
    let mut order: Vec<u32> = (0..names.len() as u32).collect();
    order.sort_unstable_by_key(|&id| names[id as usize]);
    let mut place = vec![0u32; names.len()];
    for (at, &id) in order.iter().enumerate() {
        place[id as usize] = at as u32;
    }
    for &i in idx {
        out[i as usize] = place[out[i as usize] as usize];
    }
    out
}

/// Weight of the start of a digit run in a [`NameKeys`] key: the weight every digit has, so that
/// a run against any other character compares as the digit does in [`natural_cmp`] (no other
/// character's weight lies among the ten digits').
const DIGIT_RUN: u32 = 0x100 + b'0' as u32;

/// Each name of a sort turned once into the weights [`natural_cmp`] would work out on every
/// comparison. WHY: a sort compares ~n·log₂ n pairs, and `natural_cmp` reads both names again
/// for each, folding case and parsing digit runs every time; 100,000 names took about 130 ms of a
/// frozen window (see `rebuild_after_sort` in the folder view). Made once, the weights are compared
/// as plain numbers: the same order in less time (100,000 names: 59 ms → 35 ms on a Windows 11
/// desktop, 129 ms → 62 ms on a 2-core Linux VM).
///
/// A key is one weight per character ([`rank`]), and a digit run is `[DIGIT_RUN, digits without
/// leading zeros + 1, each of those digits + 1, all digits + 1]`, which orders two runs as
/// `cmp_digits` does: by value, then the shorter run (fewer leading zeros) first.
pub(crate) struct NameKeys {
    /// Every key, end to end (one block, not one allocation per name: 100,000 of those took a
    /// quarter of the time).
    weights: Vec<u32>,
    /// By entry index: where its key starts in `weights` and how long it is; [`NO_KEY`] for the
    /// entries not being sorted.
    spans: Vec<(u32, u32)>,
    /// The characters themselves at the places of the weights the platform's collation orders
    /// (`OTHER` and above), which it must be asked with as `natural_cmp` asks it. Beside
    /// `weights`, and empty until a name holds such a character (a folder of Latin names never
    /// fills it).
    others: Vec<char>,
    collate: Option<fn(char, char) -> Ordering>,
}

const NO_KEY: (u32, u32) = (u32::MAX, 0);

impl NameKeys {
    pub(crate) fn new(entries: &[Entry], idx: &[u32], collate: Option<fn(char, char) -> Ordering>) -> Self {
        let mut keys = NameKeys { weights: Vec::new(), spans: vec![NO_KEY; entries.len()], others: Vec::new(), collate };
        for &i in idx {
            if let Some(e) = entries.get(i as usize) {
                let start = keys.weights.len();
                keys.push_key(e.shown());
                keys.spans[i as usize] = (start as u32, (keys.weights.len() - start) as u32);
            }
        }
        keys
    }

    fn push_key(&mut self, name: &str) {
        let bytes = name.as_bytes();
        let mut chars = name.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c.is_ascii_digit() {
                let end = digit_end(bytes, i);
                let run = &bytes[i..end];
                let zeros = run.iter().take_while(|&&d| d == b'0').count();
                self.weights.push(DIGIT_RUN);
                self.weights.push((run.len() - zeros) as u32 + 1);
                self.weights.extend(run[zeros..].iter().map(|&d| u32::from(d - b'0') + 1));
                self.weights.push(run.len() as u32 + 1);
                while chars.peek().is_some_and(|&(k, _)| k < end) {
                    chars.next();
                }
            } else {
                let w = rank(c);
                self.weights.push(w);
                if w >= OTHER {
                    self.others.resize(self.weights.len(), '\0');
                    self.others[self.weights.len() - 1] = c;
                }
            }
        }
    }

    fn key(&self, i: u32) -> Option<(usize, &[u32])> {
        let &(start, len) = self.spans.get(i as usize)?;
        let start = start as usize;
        Some((start, self.weights.get(start..start + len as usize)?))
    }

    /// The order [`natural_cmp`] gives `a` and `b` (entries `x` and `y`).
    pub(crate) fn compare(&self, x: u32, y: u32, a: &Entry, b: &Entry) -> Ordering {
        let (Some((sa, ka)), Some((sb, kb))) = (self.key(x), self.key(y)) else {
            return natural_cmp_inner(self.collate, a.shown(), b.shown());
        };
        let by_weights = match ka.iter().zip(kb).position(|(p, q)| p != q) {
            Some(i) => {
                let (p, q) = (ka[i], kb[i]);
                // the same rule as `natural_cmp_inner`: only two characters the weights cannot place are the collation's
                let asked = if p >= OTHER && q >= OTHER { self.collated(sa + i, sb + i) } else { None };
                asked.unwrap_or(p.cmp(&q))
            }
            None => ka.len().cmp(&kb.len()),
        };
        // (names alike in every weight: their exact bytes, as `natural_cmp` breaks the tie)
        by_weights.then_with(|| a.shown().cmp(b.shown()))
    }

    fn collated(&self, at_a: usize, at_b: usize) -> Option<Ordering> {
        let (ca, cb) = (*self.others.get(at_a)?, *self.others.get(at_b)?);
        locale_order(self.collate, ca, cb)
    }
}

/// How many keys come after the first one in a sort by several columns (so four columns at most).
pub const MAX_THEN: usize = 3;

/// The keys that break a tie of the [`SortSpec`]'s own key, in order (Shift+click on more column
/// headers in Details). A separate small value, not a field of `SortSpec`: that struct is built
/// by field in the Mac app and elsewhere, and a new field would break those. Only keys an entry
/// alone can answer are kept (no tag or path: they need ranks made beforehand), each once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct SortThen {
    keys: [Option<(SortKey, SortDir)>; MAX_THEN],
}

impl SortThen {
    pub const NONE: SortThen = SortThen { keys: [None; MAX_THEN] };

    /// Builds from a list (a saved layout): keys that cannot be a second key, repeats and the
    /// ones past the limit are dropped. `first` is the spec's own key, which is never repeated.
    pub fn from_list(first: SortKey, list: &[(SortKey, SortDir)]) -> SortThen {
        let mut out = SortThen::NONE;
        let mut n = 0;
        for &(k, d) in list {
            if k.needs_ranks() || k == first || out.position(k).is_some() || n == MAX_THEN {
                continue;
            }
            out.keys[n] = Some((k, d));
            n += 1;
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.keys[0].is_none()
    }

    pub fn len(&self) -> usize {
        self.keys.iter().flatten().count()
    }

    pub fn to_list(&self) -> Vec<(SortKey, SortDir)> {
        self.keys.iter().flatten().copied().collect()
    }

    fn position(&self, key: SortKey) -> Option<usize> {
        self.keys.iter().position(|k| k.is_some_and(|(x, _)| x == key))
    }
}

impl SortSpec {
    /// Where `key` stands in the sort: `Some((0, dir))` for the spec's own key, `Some((1, dir))` for
    /// the first of `then`, and so on; `None` when it does not sort. The header draws its arrow
    /// and its number from this.
    pub fn place_of(&self, then: &SortThen, key: SortKey) -> Option<(usize, SortDir)> {
        if self.key == key {
            return Some((0, self.dir));
        }
        then.position(key).map(|i| (i + 1, then.keys[i].map_or(SortDir::Asc, |(_, d)| d)))
    }

    /// Shift+click on a header: a key already sorting flips its direction (the first key too), a new
    /// one becomes the next key, starting the way a plain click would start it. With the list full
    /// the last extra key is replaced. A key that cannot be a second key (tag, path) acts as a
    /// plain click.
    pub fn shift_toggled(self, then: SortThen, key: SortKey) -> (SortSpec, SortThen) {
        if key.needs_ranks() || self.key.needs_ranks() {
            return (self.toggled(key), SortThen::NONE);
        }
        if key == self.key {
            return (Self { dir: self.dir.flip(), ..self }, then);
        }
        let mut then = then;
        if let Some(i) = then.position(key) {
            then.keys[i] = then.keys[i].map(|(k, d)| (k, d.flip()));
            return (self, then);
        }
        let dir = self.toggled(key).dir;
        let slot = then.keys.iter().position(|k| k.is_none()).unwrap_or(MAX_THEN - 1);
        then.keys[slot] = Some((key, dir));
        (self, then)
    }

    /// [`compare`](Self::compare) with the keys of `then` breaking ties of the spec's own key, in
    /// order. Folders-first (or files-first) stays above every key. Entries equal in all keys are
    /// ordered by name, ascending, so the order is the same on every sort. With `then` empty this
    /// is `compare`.
    pub fn compare_then(&self, then: &SortThen, a: &Entry, b: &Entry) -> Ordering {
        if then.is_empty() {
            return self.compare(a, b);
        }
        let mut o = self.compare_key(a, b);
        for (key, dir) in then.keys.iter().flatten() {
            if o != Ordering::Equal {
                return o;
            }
            // (no folder preference here: it was applied by the first comparison)
            let next = SortSpec { key: *key, dir: *dir, dirs_first: false, files_first: false };
            o = next.compare_key(a, b);
        }
        o.then_with(|| natural_cmp(a.shown(), b.shown()))
    }

    /// [`sort_indices`](Self::sort_indices) with `then`. For a key that needs ranks the chain is
    /// not used (see [`shift_toggled`](Self::shift_toggled): such a spec has none).
    pub fn sort_indices_then(&self, then: &SortThen, entries: &[Entry], idx: &mut [u32]) {
        if then.is_empty() || self.key.needs_ranks() {
            return self.sort_indices(entries, idx);
        }
        self.sort_levels(then, entries, &[], idx);
    }
}

/// The platform's own order for two characters, once a platform crate has installed it (see
/// [`set_char_collator`]).
static COLLATOR: OnceLock<fn(char, char) -> Ordering> = OnceLock::new();

/// Gives name sorting the user's collation for the characters the weights below cannot place: on
/// a zh-CN Windows that is pinyin (白菜 before 苹果, as Explorer has it), on a Japanese one kana
/// among themselves. It orders those characters among themselves, never against a character the
/// weights already place: one source of order per pair, or three names can cycle and
/// `sort_unstable_by` may panic on a comparison that is not a total order. Installed once at
/// startup; where no platform installs one (tests, macOS for now) those characters keep code
/// point order.
pub fn set_char_collator(collate: fn(char, char) -> Ordering) {
    let _ = COLLATOR.set(collate);
}

/// Explorer-like "logical" comparison: case-insensitive, digit runs compared numerically
/// ("file2" < "file10"). Allocation-free on the ASCII path, which is the one a big folder takes
/// ~n·log n times; a character the weights cannot place pays a lookup (the platform's collator
/// caches its key).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    natural_cmp_inner(COLLATOR.get().copied(), a, b)
}

/// [`natural_cmp`] with the collation handed in: a platform crate's tests sort through their own
/// without installing it for every other test in the process (see the Turkish note below).
pub fn natural_cmp_with(collate: fn(char, char) -> Ordering, a: &str, b: &str) -> Ordering {
    natural_cmp_inner(Some(collate), a, b)
}

pub(crate) fn natural_cmp_inner(collate: Option<fn(char, char) -> Ordering>, a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return natural_ascii(a.as_bytes(), b.as_bytes()).then_with(|| a.cmp(b));
    }
    let mut ai = a.char_indices().peekable();
    let mut bi = b.char_indices().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b), // stable tiebreak on exact bytes
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some((ia, ca)), Some((ib, cb))) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let ea = digit_end(a.as_bytes(), ia);
                    let eb = digit_end(b.as_bytes(), ib);
                    let o = cmp_digits(&a.as_bytes()[ia..ea], &b.as_bytes()[ib..eb]);
                    if o != Ordering::Equal {
                        return o;
                    }
                    while ai.peek().is_some_and(|(i, _)| *i < ea) {
                        ai.next();
                    }
                    while bi.peek().is_some_and(|(i, _)| *i < eb) {
                        bi.next();
                    }
                } else {
                    let (la, lb) = (rank(ca), rank(cb));
                    if la != lb {
                        // One source of order for this pair: the weights decide every character
                        // they can place, and the collation only those they cannot, among
                        // themselves (issue 1071). Asking it about a pair the weights also have
                        // an opinion on lets the two disagree, and a < b < c < a is not a total
                        // order — `sort_unstable_by` may panic on one.
                        if la >= OTHER && lb >= OTHER {
                            if let Some(order) = locale_order(collate, ca, cb) {
                                return order;
                            }
                        }
                        return la.cmp(&lb);
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

/// The collation's answer for two characters, when it has one to give. Only characters the
/// weights cannot place reach it (see `rank`), so its order never has to agree with theirs.
fn locale_order(collate: Option<fn(char, char) -> Ordering>, a: char, b: char) -> Option<Ordering> {
    let order = collate?(a, b);
    (order != Ordering::Equal).then_some(order)
}

fn digit_end(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    i
}

/// Numeric comparison of two digit runs of any length (no overflow), then shorter run first.
fn cmp_digits(x: &[u8], y: &[u8]) -> Ordering {
    let tx = &x[x.iter().take_while(|&&c| c == b'0').count()..];
    let ty = &y[y.iter().take_while(|&&c| c == b'0').count()..];
    tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty)).then_with(|| x.len().cmp(&y.len()))
}

/// [`rank`] of every ASCII character, for a non-Turkish and a Turkish locale (they differ in `I`).
static ASCII_RANKS: [[u16; 128]; 2] = {
    let mut t = [[0u16; 128]; 2];
    let mut c = 0;
    while c < 128 {
        let l = (c as u8).to_ascii_lowercase();
        let w = match l {
            b'a'..=b'z' => 0x1000 + (l - b'a') as u16 * 4,
            b'0'..=b'9' => 0x100 + l as u16,
            _ => l as u16,
        };
        t[0][c] = w;
        t[1][c] = if c == b'I' as usize { w - 2 } else { w };
        c += 1;
    }
    t
};

fn natural_ascii(a: &[u8], b: &[u8]) -> Ordering {
    let ranks = &ASCII_RANKS[usize::from(turkish())];
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (ca, cb) = (a[i], b[j]);
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let (ea, eb) = (digit_end(a, i), digit_end(b, j));
            let o = cmp_digits(&a[i..ea], &b[j..eb]);
            if o != Ordering::Equal {
                return o;
            }
            i = ea;
            j = eb;
        } else {
            // (the same byte has the same weight: most pairs of a sorted list share their start)
            if ca != cb {
                let (la, lb) = (ranks[usize::from(ca & 127)], ranks[usize::from(cb & 127)]);
                if la != lb {
                    return la.cmp(&lb);
                }
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

static TURKISH: AtomicBool = AtomicBool::new(false);

/// First weight of a character the table above has no place for: every character it can place
/// sorts below this, so a pair above it is the collation's and a pair straddling it is the
/// weights' (see `natural_cmp_inner`).
const OTHER: u32 = 0x10000;

/// Turkish collation: capital `I` is the capital of dotless `ı` (as Explorer sorts on Turkish
/// Windows). Set once at startup from the user locale.
pub fn set_turkish_collation(on: bool) {
    TURKISH.store(on, AtomicOrdering::Relaxed);
}

pub(crate) fn turkish() -> bool {
    TURKISH.load(AtomicOrdering::Relaxed)
}

/// Uppercase. On a Turkish locale, words that are visibly Turkish (contain ç ğ ı ö ş ü or
/// their capitals, or İ) use Turkish rules (i → İ); other words — English file names such as
/// "windows", "readme" — use standard rules, so they don't turn into "WİNDOWS".
pub fn upper(s: &str) -> String {
    upper_with(s, turkish())
}

/// Lowercase; see `upper` for when Turkish rules (I → ı) apply. İ always becomes plain i.
pub fn lower(s: &str) -> String {
    lower_with(s, turkish())
}

fn is_turkish_word(w: &str) -> bool {
    w.chars().any(|c| matches!(c, 'ç' | 'ğ' | 'ı' | 'ö' | 'ş' | 'ü' | 'Ç' | 'Ğ' | 'İ' | 'Ö' | 'Ş' | 'Ü'))
}

/// Applies `f(word, turkish_rules)` to each alphanumeric run, keeping separators as they are.
fn map_words(s: &str, turkish: bool, f: impl Fn(&str, bool) -> String) -> String {
    let mut out = String::with_capacity(s.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            out.push_str(&f(word, turkish && is_turkish_word(word)));
            word.clear();
        }
    };
    for c in s.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn upper_char(c: char, tr: bool) -> String {
    match c {
        'i' if tr => "İ".into(),
        'ı' => "I".into(),
        _ => c.to_uppercase().collect(),
    }
}

fn lower_char(c: char, tr: bool) -> String {
    match c {
        'I' if tr => "ı".into(),
        'İ' => "i".into(),
        _ => c.to_lowercase().collect(),
    }
}

fn upper_with(s: &str, turkish: bool) -> String {
    map_words(s, turkish, |w, tr| w.chars().map(|c| upper_char(c, tr)).collect())
}

fn lower_with(s: &str, turkish: bool) -> String {
    map_words(s, turkish, |w, tr| w.chars().map(|c| lower_char(c, tr)).collect())
}

/// "hELLO wORLD-foo" → "Hello World-Foo", with the same per-word Turkish rule.
pub fn title(s: &str) -> String {
    title_with(s, turkish())
}

/// The apostrophes a word can keep (straight and curly).
fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
}

/// Title Case of one word that may hold apostrophes (issues 1919, 1924): the part after an
/// apostrophe is only joined to the word when it is a contraction or possessive ending (s, t, d,
/// m, re, ve, ll, am, i, n), so "Life's" stays "Life's" and "ma'am" is not "Ma'Am". Any other part
/// starts a new word, which keeps the capital of a name: "O'Brien", "D'Angelo".
fn title_word(w: &str, tr: bool) -> String {
    const JOINED: [&str; 10] = ["s", "t", "d", "m", "re", "ve", "ll", "am", "i", "n"];
    let mut out = String::with_capacity(w.len());
    let mut rest = w;
    let mut first = true;
    loop {
        let (part, tail) = match rest.find(is_apostrophe) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        let joined = !first && JOINED.iter().any(|e| part.eq_ignore_ascii_case(e));
        let mut cs = part.chars();
        if joined {
            out.extend(cs.map(|c| lower_char(c, tr)));
        } else if let Some(f) = cs.next() {
            out.push_str(&upper_char(f, tr));
            out.extend(cs.map(|c| lower_char(c, tr)));
        }
        let Some(apos) = tail.chars().next() else { break };
        out.push(apos);
        rest = &tail[apos.len_utf8()..];
        first = false;
    }
    out
}

fn title_with(s: &str, turkish: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            out.push_str(&title_word(word, turkish && is_turkish_word(word)));
            word.clear();
        }
    };
    // an apostrophe between two letters belongs to the word, so the part after it can be judged
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_alphanumeric() {
            word.push(c);
        } else if is_apostrophe(c) && !word.is_empty() && chars.peek().is_some_and(|n| n.is_alphanumeric()) {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Case-insensitive sort weight of a character (two digits are compared as numbers before this is asked).
/// - Punctuation and symbols (ASCII) before digits and letters, as in Explorer. WHY the digits have a weight of their own (issue
///   315): by code point `_` and the other signs after `9` (`: ; = @ [ ] ^ { } ~`) came after the digits, so "_test" stood below
///   "1_test" where Explorer has it on top.
/// - Digits, then letters.
/// - Latin letters in alphabet order, with the Turkish letters right after their base letter
///   (c ç d … g ğ h ı i … o ö p … s ş t u ü v) instead of after `z` by code point.
/// - Everything else after, by code point — or, where a collation is installed
///   ([`set_char_collator`]), in the collation's order among themselves. These are the characters
///   whose place in the alphabet a code point cannot name (Han, kana, accented Latin).
#[inline]
fn rank(c: char) -> u32 {
    const LETTERS: u32 = 0x1000;
    const DIGITS: u32 = 0x100;
    let r = |b: char| LETTERS + (b as u32 - 'a' as u32) * 4;
    let c = match c {
        'I' if TURKISH.load(AtomicOrdering::Relaxed) => 'ı',
        'İ' => 'i',
        _ => c,
    };
    let l = if c.is_ascii() { c.to_ascii_lowercase() } else { c.to_lowercase().next().unwrap_or(c) };
    match l {
        'a'..='z' => r(l),
        '0'..='9' => DIGITS + l as u32,
        'ç' => r('c') + 2,
        'ğ' => r('g') + 2,
        'ı' => r('i') - 2,
        'ö' => r('o') + 2,
        'ş' => r('s') + 2,
        'ü' => r('u') + 2,
        _ if l.is_ascii() => l as u32,
        _ => match latin_base(l) {
            Some(b) => r(b),
            None => OTHER + l as u32,
        },
    }
}

/// [`rank`] in one byte, in the same order and never 0; `None` for a character the collation places (`OTHER` and above).
pub(crate) fn weight_byte(c: char) -> Option<u8> {
    match rank(c) {
        w @ 0..0x80 => Some(w as u8 + 1),
        w @ 0x80..0x1000 => Some(if w >= DIGIT_RUN { 129 } else { return None }),
        // (letters stand 4 apart, the Turkish ones 2 beside their base: every weight is even, the last 0x1000 + 100)
        w @ 0x1000..OTHER => Some(130 + ((w - 0x1000) / 2) as u8),
        _ => None,
    }
}

/// The letter an accented Latin letter is written on (`l` in lower case): á, ă, â, ạ are an a, đ a d, ơ an o, ư a u, é an e. Such a
/// name sorts by its letters, as Explorer sorts it, where the weights above put every one of them after z (Vietnamese names,
/// Discord, 2026-12-20; French and German names the same). The Turkish letters keep their own places above. `None` for anything
/// else, which the collation orders.
fn latin_base(l: char) -> Option<char> {
    const GROUPS: [(&str, char); 19] = [
        ("àáâãäåāăą", 'a'),
        ("ćĉċč", 'c'),
        ("ðďđ", 'd'),
        ("èéêëēĕėęě", 'e'),
        ("ĝġģ", 'g'),
        ("ĥħ", 'h'),
        ("ìíîïĩīĭį", 'i'),
        ("ĵ", 'j'),
        ("ķ", 'k'),
        ("ĺļľŀł", 'l'),
        ("ñńņňŉ", 'n'),
        ("òóôõøōŏőơ", 'o'),
        ("ŕŗř", 'r'),
        ("śŝš", 's'),
        ("ţťŧ", 't'),
        ("ùúûũūŭůűųư", 'u'),
        ("ŵ", 'w'),
        ("ýÿŷ", 'y'),
        ("źżž", 'z'),
    ];
    // Vietnamese: the block of letters with a tone mark (Ạ U+1EA0 to ỹ U+1EF9) runs a, e, i, o, u, y in order
    match l as u32 {
        0x1EA0..=0x1EB7 => return Some('a'),
        0x1EB8..=0x1EC7 => return Some('e'),
        0x1EC8..=0x1ECB => return Some('i'),
        0x1ECC..=0x1EE3 => return Some('o'),
        0x1EE4..=0x1EF1 => return Some('u'),
        0x1EF2..=0x1EF9 => return Some('y'),
        _ => {}
    }
    // (every letter of the table is in the Latin blocks: a Han, kana, Cyrillic or Arabic name does not read it through per character)
    if !('\u{C0}'..'\u{250}').contains(&l) {
        return None;
    }
    GROUPS.iter().find(|(letters, _)| letters.contains(l)).map(|&(_, base)| base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryKind;

    #[test]
    fn an_accented_latin_letter_sorts_by_its_letter_not_after_z() {
        // Vietnamese (Discord, 2026-12-20), with a French one among them: each by the letter it is written on
        let mut v = vec!["Zoo", "bình", "ăn", "an", "đá", "dê", "ước", "uống", "ơi", "ở", "éclair", "em"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["an", "ăn", "bình", "đá", "dê", "éclair", "em", "ở", "ơi", "ước", "uống", "Zoo"]);
        assert_eq!(natural_cmp("Ạn", "b"), Ordering::Less);
        assert_eq!(natural_cmp("Đà Nẵng", "Dz"), Ordering::Less);
        assert_eq!(natural_cmp("Ỹ", "z"), Ordering::Less);
        // the Turkish letters keep their places
        assert_eq!(natural_cmp("çay", "cz"), Ordering::Greater);
        // still a total order: a list of every letter of the Vietnamese block sorts without a panic and the same both ways
        let all: Vec<String> = (0x1EA0u32..=0x1EF9).filter_map(char::from_u32).map(|c| format!("{c}x")).chain(["ax".into(), "zx".into()]).collect();
        let mut fwd = all.clone();
        fwd.sort_by(|a, b| natural_cmp(a, b));
        let mut back: Vec<String> = all.into_iter().rev().collect();
        back.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(fwd, back);
        assert_eq!(fwd.last().map(String::as_str), Some("zx"));
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["file10", "File2", "file1", "a", "B", "file02"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["a", "B", "file1", "File2", "file02", "file10"]);
        // non-ASCII path agrees with the ASCII fast path
        let mut t = vec!["dosya10", "Çalışma2", "dosya2", "çalışma10", "Dosya1"];
        t.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(t, vec!["Çalışma2", "çalışma10", "Dosya1", "dosya2", "dosya10"]);
        assert_eq!(natural_cmp("x99999999999999999999999", "x100000000000000000000000"), Ordering::Less);
        // Turkish letters next to their base letter, not after z
        let mut tr = vec!["Zebra", "Çanta", "Dosya", "Ceket", "Şeker", "Su", "Tuz", "Ödev", "Ov", "Üzüm", "Uçak", "Vazo", "ılık", "iki", "hava", "ğ", "h"];
        tr.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(tr, vec!["Ceket", "Çanta", "Dosya", "ğ", "h", "hava", "ılık", "iki", "Ov", "Ödev", "Su", "Şeker", "Tuz", "Uçak", "Üzüm", "Vazo", "Zebra"]);
        // Turkish case rules only when enabled
        // (explicit flag: tests must not flip the global while others run in parallel)
        // Turkish words get Turkish rules, English-looking words standard ones
        assert_eq!(upper_with("işlem ılık windows", true), "İŞLEM ILIK WINDOWS");
        assert_eq!(lower_with("İZMİR WINDOWS README", true), "izmir windows readme");
        assert_eq!(upper_with("istanbul", false), "ISTANBUL");
        assert_eq!(title_with("şİMDİ readME", true), "Şimdi Readme");
        // consistent total order between the ASCII fast path and the general path
        let words = ["a", "B", "_x", "ç", "c", "I", "ı", "i", "İ", "z", "10", "9", "~", "é", "e"];
        for x in words {
            for y in words {
                assert_eq!(natural_cmp(x, y), natural_cmp(y, x).reverse(), "{x} {y}");
            }
        }
    }

    #[test]
    fn the_collation_orders_the_scripts_the_weights_only_know_by_code_point() {
        // a stand-in for Windows' CompareStringEx: the pinyin order of these four
        fn pinyin(a: char, b: char) -> Ordering {
            let weight = |c| match c {
                '白' => 0,
                '大' => 1,
                '电' => 2,
                '苹' => 3,
                _ => 4,
            };
            weight(a).cmp(&weight(b))
        }
        let mut v = vec!["苹果", "白菜", "大米", "电脑"];
        v.sort_by(|a, b| natural_cmp_with(pinyin, a, b));
        assert_eq!(v, vec!["白菜", "大米", "电脑", "苹果"]);
        // without one, the code point order is what it always was
        let mut w = vec!["苹果", "白菜", "大米", "电脑"];
        w.sort_by(|a, b| natural_cmp_inner(None, a, b));
        assert_eq!(w, vec!["大米", "电脑", "白菜", "苹果"]);
        // and ASCII names never reach it: the fast path answers first
        fn never(_: char, _: char) -> Ordering {
            panic!("an ASCII name must not ask the collation")
        }
        assert_eq!(natural_cmp_with(never, "file2", "file10"), Ordering::Less);
        assert_eq!(natural_cmp_with(never, "_test.txt", "1_test.txt"), Ordering::Less);
        // in a name that mixes the two, only the pairs the weights cannot place are handed over:
        // a character they place is never compared by the collation, even against one they cannot
        fn placed(_: char, _: char) -> Ordering {
            panic!("a character the weights place must not ask the collation")
        }
        assert_eq!(natural_cmp_with(placed, "苹.txt", "a.txt"), Ordering::Greater);
        assert_eq!(natural_cmp_with(placed, "苹.txt", "1.txt"), Ordering::Greater);
    }

    /// Names of every kind the weights treat apart: signs, digit runs with and without leading
    /// zeros, cases, Turkish letters, accented Latin, Han and kana, prefixes of each other.
    fn mixed_names(count: usize, seed: u64) -> Vec<String> {
        const PARTS: [&str; 30] = [
            "a", "A", "b", "z", "Z", "file", "File", "_", "-", " ", ".", "~", "(", "0", "00", "007", "1", "9", "10", "42",
            "ç", "Ç", "ı", "I", "i", "İ", "é", "ö", "白", "苹",
        ];
        const MORE: [&str; 10] = ["大", "あ", "ア", "電", "Ö", "e", "É", "Ñ", "ñ", "à"];
        let mut s = seed;
        let mut next = move |n: usize| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % n as u64) as usize
        };
        (0..count)
            .map(|_| {
                let len = 1 + next(6);
                (0..len).map(|_| if next(5) == 0 { MORE[next(MORE.len())] } else { PARTS[next(PARTS.len())] }).collect()
            })
            .collect()
    }

    /// The order made from the keys of a sort is `natural_cmp`'s, with no collation, with one that
    /// orders Han and kana its own way, and with one that reverses the code points.
    #[test]
    fn name_keys_give_natural_cmps_order() {
        fn pinyin(a: char, b: char) -> Ordering {
            let w = |c| match c {
                '白' => 0,
                '大' => 1,
                '电' | '電' => 2,
                '苹' => 3,
                _ => 9,
            };
            w(a).cmp(&w(b))
        }
        // (case comes last in a real collation, as in Windows' sort keys: one that let case
        // decide between É and à but not between É and é would make even `natural_cmp` circle)
        fn reversed(a: char, b: char) -> Ordering {
            let low = |c: char| c.to_lowercase().next().unwrap_or(c);
            low(b).cmp(&low(a))
        }
        let names = mixed_names(4000, 0x5eed);
        let entries: Vec<Entry> = names.iter().map(|n| e(n, EntryKind::File, 0, 0)).collect();
        let all: Vec<u32> = (0..entries.len() as u32).collect();
        for collate in [None, Some(pinyin as fn(char, char) -> Ordering), Some(reversed as fn(char, char) -> Ordering)] {
            let keys = NameKeys::new(&entries, &all, collate);
            let mut by_keys = all.clone();
            by_keys.sort_by(|&x, &y| keys.compare(x, y, &entries[x as usize], &entries[y as usize]));
            let mut by_cmp = all.clone();
            by_cmp.sort_by(|&x, &y| natural_cmp_inner(collate, entries[x as usize].shown(), entries[y as usize].shown()));
            let shown = |v: &[u32]| v.iter().map(|&i| entries[i as usize].name.to_string()).collect::<Vec<_>>();
            assert_eq!(shown(&by_keys), shown(&by_cmp));
            // and pair by pair, so a difference the sort happens not to meet is caught as well
            for x in (0..entries.len() as u32).step_by(7) {
                for y in (0..entries.len() as u32).step_by(13) {
                    let (a, b) = (&entries[x as usize], &entries[y as usize]);
                    assert_eq!(keys.compare(x, y, a, b), natural_cmp_inner(collate, a.shown(), b.shown()), "{:?} vs {:?}", a.name, b.name);
                }
            }
        }
    }

    /// The collation is asked with the characters of the names, as `natural_cmp` asks it, not
    /// with the lower-case ones the weights are made of. (Greek: the weights place accented Latin letters by their letter now.)
    #[test]
    fn name_keys_ask_the_collation_with_the_names_own_characters() {
        fn capital_omega_first(a: char, b: char) -> Ordering {
            match (a, b) {
                ('Ω', _) => Ordering::Less,
                (_, 'Ω') => Ordering::Greater,
                _ => Ordering::Equal,
            }
        }
        let entries = [e("Ω1", EntryKind::File, 0, 0), e("α1", EntryKind::File, 0, 0)];
        let keys = NameKeys::new(&entries, &[0, 1], Some(capital_omega_first));
        assert_eq!(keys.compare(0, 1, &entries[0], &entries[1]), natural_cmp_inner(Some(capital_omega_first), "Ω1", "α1"));
        assert_eq!(keys.compare(0, 1, &entries[0], &entries[1]), Ordering::Less);
    }

    /// A whole sort through the keys is the order of `compare`, folders first and a localized
    /// label included, for the keys that use them and the ones that do not.
    #[test]
    fn sort_indices_keeps_the_order_of_compare() {
        let names = mixed_names(3000, 0xf01d);
        let mut entries: Vec<Entry> = names
            .iter()
            .enumerate()
            .map(|(i, n)| e(n, if i % 9 == 0 { EntryKind::Dir } else { EntryKind::File }, (i % 5) as u64, (i % 3) as i64))
            .collect();
        entries[4].label = Some("İndirilenler".into());
        for key in [SortKey::Name, SortKey::Type, SortKey::Size, SortKey::Modified, SortKey::Sync] {
            for dir in [SortDir::Asc, SortDir::Desc] {
                let spec = SortSpec { key, dir, ..SortSpec::default() };
                let mut fast: Vec<u32> = (0..entries.len() as u32).collect();
                spec.sort_indices(&entries, &mut fast);
                let mut plain = fast.clone();
                plain.sort_by(|&x, &y| spec.compare(&entries[x as usize], &entries[y as usize]));
                assert!(fast.windows(2).all(|w| spec.compare(&entries[w[0] as usize], &entries[w[1] as usize]) != Ordering::Greater), "{key:?} {dir:?}");
                let shown = |v: &[u32]| v.iter().map(|&i| entries[i as usize].shown().to_string()).collect::<Vec<_>>();
                assert_eq!(shown(&fast), shown(&plain), "{key:?} {dir:?}");
            }
        }
    }

    #[test]
    fn large_name_sorts_keep_the_requested_order() {
        let entries: Vec<Entry> = (0..25_000)
            .map(|i| e(&format!("item {i}"), if i < 100 { EntryKind::Dir } else { EntryKind::File }, 0, 0))
            .collect();
        for dir in [SortDir::Asc, SortDir::Desc] {
            let spec = SortSpec { dir, ..SortSpec::default() };
            let mut indices: Vec<u32> = (0..entries.len() as u32).collect();
            spec.sort_indices(&entries, &mut indices);
            let sorted = indices.clone();
            spec.sort_indices(&entries, &mut indices);
            assert_eq!(indices, sorted);
            indices.reverse();
            spec.sort_indices(&entries, &mut indices);
            assert!(indices.windows(2).all(|w| spec.compare(&entries[w[0] as usize], &entries[w[1] as usize]) != Ordering::Greater));
            assert_eq!(indices, sorted);
        }
    }

    #[test]
    fn signs_stand_before_digits_and_digits_before_letters() {
        let mut v = vec!["2_test.txt", "a.txt", "1_test.txt", "_test.txt", "~x", "[x]", "9"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["[x]", "_test.txt", "~x", "1_test.txt", "2_test.txt", "9", "a.txt"]);
        // the same with a letter that takes the other path
        let mut t = vec!["1_ç", "_ç", "ç"];
        t.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(t, vec!["_ç", "1_ç", "ç"]);
        // inside a name too: a sign against a digit
        assert_eq!(natural_cmp("a_1", "a1"), Ordering::Less);
    }

    fn e(name: &str, kind: EntryKind, size: u64, modified: i64) -> Entry {
        Entry::new(name, kind, size, modified, 0, 0)
    }

    fn order(spec: &SortSpec, then: &SortThen, es: &[Entry]) -> Vec<String> {
        let mut idx: Vec<u32> = (0..es.len() as u32).collect();
        spec.sort_indices_then(then, es, &mut idx);
        idx.iter().map(|&i| es[i as usize].name.to_string()).collect()
    }

    /// The chain after a sort by size (what most of these tests sort by).
    fn then_of(list: &[(SortKey, SortDir)]) -> SortThen {
        SortThen::from_list(SortKey::Size, list)
    }

    #[test]
    fn two_keys_the_second_breaks_a_tie_of_the_first() {
        let es = vec![
            e("c.txt", EntryKind::File, 5, 1),
            e("a.txt", EntryKind::File, 9, 1),
            e("b.txt", EntryKind::File, 5, 1),
            e("d.txt", EntryKind::File, 1, 1),
        ];
        // by size, then by name
        let spec = SortSpec { key: SortKey::Size, ..SortSpec::default() };
        assert_eq!(order(&spec, &then_of(&[(SortKey::Name, SortDir::Asc)]), &es), ["d.txt", "b.txt", "c.txt", "a.txt"]);
        // the second key has its own direction
        assert_eq!(order(&spec, &then_of(&[(SortKey::Name, SortDir::Desc)]), &es), ["d.txt", "c.txt", "b.txt", "a.txt"]);
        // the first key's direction does not touch the second
        let desc = SortSpec { dir: SortDir::Desc, ..spec };
        assert_eq!(order(&desc, &then_of(&[(SortKey::Name, SortDir::Asc)]), &es), ["a.txt", "b.txt", "c.txt", "d.txt"]);
    }

    #[test]
    fn three_keys_go_in_order() {
        // type, then size (biggest first), then modified (oldest first)
        let mut es = vec![
            e("a.png", EntryKind::File, 10, 5),
            e("b.png", EntryKind::File, 10, 2),
            e("c.png", EntryKind::File, 30, 9),
            e("d.doc", EntryKind::File, 1, 1),
        ];
        let spec = SortSpec { key: SortKey::Type, ..SortSpec::default() };
        let then = SortThen::from_list(SortKey::Type, &[(SortKey::Size, SortDir::Desc), (SortKey::Modified, SortDir::Asc)]);
        assert_eq!(then.len(), 2);
        assert_eq!(order(&spec, &then, &es), ["d.doc", "c.png", "b.png", "a.png"]);
        // flip the third key
        let then = SortThen::from_list(SortKey::Type, &[(SortKey::Size, SortDir::Desc), (SortKey::Modified, SortDir::Desc)]);
        assert_eq!(order(&spec, &then, &es), ["d.doc", "c.png", "a.png", "b.png"]);
        es.reverse();
        assert_eq!(order(&spec, &then, &es), ["d.doc", "c.png", "a.png", "b.png"], "the input order does not matter");
    }

    #[test]
    fn entries_equal_in_every_key_are_ordered_by_name_each_time() {
        let es = vec![e("b", EntryKind::File, 1, 1), e("a", EntryKind::File, 1, 1), e("c", EntryKind::File, 1, 1)];
        let spec = SortSpec { key: SortKey::Size, dir: SortDir::Desc, ..SortSpec::default() };
        let then = then_of(&[(SortKey::Modified, SortDir::Desc)]);
        assert_eq!(order(&spec, &then, &es), ["a", "b", "c"]);
        let mut rev = es.clone();
        rev.reverse();
        assert_eq!(order(&spec, &then, &rev), ["a", "b", "c"]);
    }

    #[test]
    fn folders_stay_above_every_key() {
        let es = vec![
            e("big.bin", EntryKind::File, 100, 1),
            e("zdir", EntryKind::Dir, 0, 1),
            e("adir", EntryKind::Dir, 0, 2),
            e("small.bin", EntryKind::File, 100, 1),
        ];
        let spec = SortSpec { key: SortKey::Size, dir: SortDir::Desc, ..SortSpec::default() };
        let then = then_of(&[(SortKey::Modified, SortDir::Desc), (SortKey::Name, SortDir::Desc)]);
        // folders by the keys (equal size, newer first), then the files (equal size and date: name, descending)
        assert_eq!(order(&spec, &then, &es), ["adir", "zdir", "small.bin", "big.bin"]);
        // files first puts them above, the keys still order each group
        let files = SortSpec { dirs_first: false, files_first: true, ..spec };
        assert_eq!(order(&files, &then, &es), ["small.bin", "big.bin", "adir", "zdir"]);
        // mixed: the keys alone (the files are bigger, so they lead)
        let mixed = SortSpec { dirs_first: false, ..spec };
        assert_eq!(order(&mixed, &then, &es), ["small.bin", "big.bin", "adir", "zdir"]);
    }

    #[test]
    fn an_empty_chain_sorts_as_the_single_key_does() {
        let es = vec![e("z", EntryKind::File, 3, 1), e("a", EntryKind::File, 3, 1), e("m", EntryKind::File, 1, 1)];
        let spec = SortSpec { key: SortKey::Size, dir: SortDir::Desc, ..SortSpec::default() };
        let mut one: Vec<u32> = (0..3).collect();
        spec.sort_indices(&es, &mut one);
        let mut chain: Vec<u32> = (0..3).collect();
        spec.sort_indices_then(&SortThen::NONE, &es, &mut chain);
        assert_eq!(one, chain);
    }

    #[test]
    fn shift_click_adds_flips_and_a_plain_click_goes_back_to_one() {
        let spec = SortSpec::default(); // name, ascending
        // a new column becomes the next key, starting as a plain click would (size: biggest first)
        let (s, t) = spec.shift_toggled(SortThen::NONE, SortKey::Size);
        assert_eq!(s, spec);
        assert_eq!(t.to_list(), vec![(SortKey::Size, SortDir::Desc)]);
        assert_eq!(s.place_of(&t, SortKey::Name), Some((0, SortDir::Asc)));
        assert_eq!(s.place_of(&t, SortKey::Size), Some((1, SortDir::Desc)));
        assert_eq!(s.place_of(&t, SortKey::Type), None);
        let (s, t) = s.shift_toggled(t, SortKey::Type);
        assert_eq!(t.to_list(), vec![(SortKey::Size, SortDir::Desc), (SortKey::Type, SortDir::Asc)]);
        assert_eq!(s.place_of(&t, SortKey::Type), Some((2, SortDir::Asc)));
        // a key in the list flips; so does the first one, the others stay
        let (s, t) = s.shift_toggled(t, SortKey::Size);
        assert_eq!(t.to_list(), vec![(SortKey::Size, SortDir::Asc), (SortKey::Type, SortDir::Asc)]);
        let (s, t) = s.shift_toggled(t, SortKey::Name);
        assert_eq!(s.dir, SortDir::Desc);
        assert_eq!(t.len(), 2);
        // the list is full: the last extra key is replaced, never a fourth extra
        let (s, t) = s.shift_toggled(t, SortKey::Modified);
        assert_eq!(t.len(), 3);
        let (s, t) = s.shift_toggled(t, SortKey::Created);
        assert_eq!(t.len(), MAX_THEN);
        assert_eq!(t.to_list().last(), Some(&(SortKey::Created, SortDir::Desc)));
        // a plain click is `toggled` and the caller drops the chain
        assert_eq!(s.toggled(SortKey::Modified).key, SortKey::Modified);
        // a key that needs ranks cannot be a second key
        let (s, t) = SortSpec::default().shift_toggled(SortThen::NONE, SortKey::Tag);
        assert_eq!(s.key, SortKey::Tag);
        assert!(t.is_empty());
    }

    #[test]
    fn a_saved_chain_is_cleaned_when_read() {
        let list = [
            (SortKey::Name, SortDir::Desc),  // the first key itself
            (SortKey::Tag, SortDir::Asc),    // needs ranks
            (SortKey::Size, SortDir::Desc),
            (SortKey::Size, SortDir::Asc),   // a repeat
            (SortKey::Type, SortDir::Asc),
            (SortKey::Modified, SortDir::Asc),
            (SortKey::Created, SortDir::Asc), // past the limit
        ];
        let t = SortThen::from_list(SortKey::Name, &list);
        assert_eq!(t.to_list(), vec![(SortKey::Size, SortDir::Desc), (SortKey::Type, SortDir::Asc), (SortKey::Modified, SortDir::Asc)]);
        // an old file has no chain: it reads as none
        assert!(SortThen::default().is_empty());
    }

    #[test]
    fn dirs_first_and_toggle() {
        let es = vec![
            Entry::new("z.txt", EntryKind::File, 10, 5, 0, 0),
            Entry::new("adir", EntryKind::Dir, 0, 1, 0, 0),
            Entry::new("b.txt", EntryKind::File, 99, 9, 0, 0),
        ];
        let mut idx: Vec<u32> = (0..3).collect();
        SortSpec::default().sort_indices(&es, &mut idx);
        assert_eq!(idx, vec![1, 2, 0]);
        let s = SortSpec::default().toggled(SortKey::Size);
        assert_eq!(s.dir, SortDir::Desc);
        s.sort_indices(&es, &mut idx);
        assert_eq!(idx, vec![1, 2, 0]);
        let s = s.toggled(SortKey::Size);
        assert_eq!(s.dir, SortDir::Asc);
    }

    /// Issue 4521: the Sort menu starts a new key in its natural direction (dates and size newest or biggest first, as File
    /// Explorer does) and leaves the sort alone when the key it already has is chosen.
    #[test]
    fn the_sort_menu_starts_a_date_newest_first() {
        let by_name = SortSpec::default();
        assert_eq!(by_name.with_key(SortKey::Modified).dir, SortDir::Desc);
        assert_eq!(by_name.with_key(SortKey::Created).dir, SortDir::Desc);
        assert_eq!(by_name.with_key(SortKey::Size).dir, SortDir::Desc);
        let newest = by_name.with_key(SortKey::Modified);
        assert_eq!(newest.with_key(SortKey::Type).dir, SortDir::Asc);
        let oldest = SortSpec { dir: SortDir::Asc, ..newest };
        assert_eq!(oldest.with_key(SortKey::Modified), oldest, "the same key: as it is");
    }

    /// Issues 1919 and 1924: an apostrophe stays inside the word, so "Life's" is not "Life'S",
    /// while a name after it keeps its capital ("O'Brien", "D'Angelo").
    #[test]
    fn an_apostrophe_keeps_its_word_together_in_title_case() {
        assert_eq!(title_with("Life's", true), "Life's");
        assert_eq!(title_with("Life’s", true), "Life’s", "the curly apostrophe too");
        assert_eq!(title_with("don't we're I'll they've he'd I'm", true), "Don't We're I'll They've He'd I'm");
        assert_eq!(title_with("O'Brien D'Angelo", true), "O'Brien D'Angelo");
    }

    /// Issue 1919, the endings the list above does not name yet: "ma'am" is not "Ma'Am".
    #[test]
    fn a_short_ending_after_an_apostrophe_stays_lowercase() {
        assert_eq!(title_with("ma'am hawai'i rock'n'roll", true), "Ma'am Hawai'i Rock'n'Roll");
        assert_eq!(title_with("MA'AM HAWAI'I", true), "Ma'am Hawai'i", "any case of the source");
        // a name is still capitalized
        assert_eq!(title_with("d'angelo o'brien l'oreal", true), "D'Angelo O'Brien L'Oreal");
    }
}
