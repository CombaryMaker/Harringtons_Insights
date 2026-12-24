use std::sync::Arc;

/// Windows file attribute bits we care about (same values as FILE_ATTRIBUTE_*).
pub mod attrs {
    pub const READONLY: u32 = 0x1;
    pub const HIDDEN: u32 = 0x2;
    pub const SYSTEM: u32 = 0x4;
    pub const DIRECTORY: u32 = 0x10;
    pub const ARCHIVE: u32 = 0x20;
    pub const REPARSE_POINT: u32 = 0x400;
    pub const COMPRESSED: u32 = 0x800;
    pub const OFFLINE: u32 = 0x1000;
    pub const ENCRYPTED: u32 = 0x4000;
    pub const RECALL_ON_OPEN: u32 = 0x40000;
    pub const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Dir,
    File,
}

/// One item inside a directory listing. The parent path is stored once on the listing,
/// so an entry only carries its own name (keeps 100k-item folders compact).
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: Arc<str>,
    /// Lower-case extension without the dot ("" for none / directories).
    pub ext: Arc<str>,
    pub kind: EntryKind,
    pub size: u64,
    /// Unix time in milliseconds (0 = unknown).
    pub modified_ms: i64,
    pub created_ms: i64,
    pub attrs: u32,
    /// The name Explorer shows for a folder with a localized name (desktop.ini
    /// `LocalizedResourceName`: Downloads → "İndirilenler"). The real name stays in `name`.
    pub label: Option<Arc<str>>,
    /// A symbolic link or a junction: the item stands for another place (issue 50: "it does not highlight them like regular Windows
    /// File Explorer, this misleads the user into thinking the folders/files are not in place"). The list marks it with Explorer's
    /// arrow. Other reparse points (cloud placeholders, deduplicated files) are not links. Set by the folder listing.
    pub link: bool,
    /// An item of a cloud sync folder, whether or not it is on this device: it carries a Cloud Files placeholder tag (some providers
    /// mark their folders only with the tag, without the "online only" attributes, issue 1719: Huawei Family Storage) or it stands
    /// inside a registered sync root (a folder on this device has no tag left, issue 4222). Set by the folder listing.
    pub cloud: bool,
}

impl Entry {
    pub fn new(name: &str, kind: EntryKind, size: u64, modified_ms: i64, created_ms: i64, attrs: u32) -> Self {
        let ext = match name.rfind('.') {
            Some(i) if kind == EntryKind::File && i > 0 && i + 1 < name.len() => shared_ext(&name[i + 1..]),
            _ => shared_ext(""),
        };
        Self { name: name.into(), ext, kind, size, modified_ms, created_ms, attrs, label: None, link: false, cloud: false }
    }

    /// The name to show (and sort and type-select by): the localized one when there is one.
    pub fn shown(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }

    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }
    pub fn is_hidden(&self) -> bool {
        self.attrs & attrs::HIDDEN != 0
    }
    pub fn is_system(&self) -> bool {
        self.attrs & attrs::SYSTEM != 0
    }
    pub fn is_symlink(&self) -> bool {
        self.attrs & attrs::REPARSE_POINT != 0
    }
    /// Cloud placeholder not present locally (OneDrive "online-only").
    pub fn is_cloud_placeholder(&self) -> bool {
        self.attrs & (attrs::OFFLINE | attrs::RECALL_ON_OPEN | attrs::RECALL_ON_DATA_ACCESS) != 0
    }
    /// Name without the extension (for rename selection).
    pub fn stem_len(&self) -> usize {
        // From the original name: `ext` is lower-cased and may differ in byte length
        // (e.g. "İ" → "i̇"), so never derive offsets from it.
        if self.ext.is_empty() {
            return self.name.len();
        }
        match self.name.rfind('.') {
            Some(i) if i > 0 => i,
            _ => self.name.len(),
        }
    }
}

/// Visibility filter applied on top of a listing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub show_hidden: bool,
    pub show_system: bool,
    /// Names starting with "." count as hidden (Settings: "show dot files" off).
    pub dot_hidden: bool,
    /// Case-insensitive substring on the name; empty = no filter.
    pub query: String,
    /// Open/Save dialog: files are shown only when they match these patterns ("*.txt;*.md");
    /// empty = all. Folders always show.
    pub patterns: String,
    /// Open/Save dialog picking a folder: files are hidden.
    pub folders_only: bool,
}

impl Filter {
    pub fn accepts(&self, e: &Entry) -> bool {
        if !self.show_hidden && (e.is_hidden() || (self.dot_hidden && e.name.starts_with('.'))) {
            return false;
        }
        if !self.show_system && e.is_system() && e.is_hidden() {
            return false;
        }
        // (a shortcut is kept whatever the type filter: it may lead to a folder, and Windows' own dialog shows it; issue 1298)
        let shortcut = &*e.ext == "lnk";
        if !e.is_dir() && (self.folders_only || (!self.patterns.is_empty() && !shortcut && !matches_patterns(&self.patterns, &e.name))) {
            return false;
        }
        // the shown (localized) name or the real one: "İndir" and "Down" both find Downloads
        // (a query with * or ? is a pattern, as it is once Enter sends it to the subfolder search: "*.pdf" typed in the search box
        // emptied the list until Enter)
        // ("ext:pdf" words ask for the extension, the words beside them for the name: see `namefilter`)
        if !self.query.is_empty() {
            let kept = with_query(&self.query, |q| {
                let found = |name: &str| q.finds(name);
                !(q.by_ext.as_ref().is_some_and(|f| !f.ext_ok(&e.name)) || (!found(&e.name) && !e.label.as_deref().is_some_and(found)))
            });
            if !kept {
                return false;
            }
        }
        true
    }
}

/// A filter text taken apart once for all the names of a folder, not once per name.
struct Query {
    query: String,
    by_ext: Option<crate::namefilter::NameFilter>,
    /// Any of them finds a name; none finds every name.
    conds: Vec<Cond>,
}

enum Cond {
    Regex(regex::Regex),
    /// `*` / `?` patterns, folded.
    Patterns(Vec<String>),
    /// Folded: see [`contains_folded`]. The needle is there for a plain ASCII text.
    Text(String, Option<crate::textfind::Needle>),
}

impl Query {
    /// `;` separates conditions once a regular expression is among them (`re:`), so a regex can be combined with the `*` / `?`
    /// patterns and plain words (issue 1788). Without one the text is a single condition: a `;` in a name is still found.
    fn new(query: &str) -> Self {
        let by_ext = crate::namefilter::has_ext_word(query).then(|| crate::namefilter::parse(query));
        let text = by_ext.as_ref().map_or(query, |f| f.name.as_str());
        let has_regex = text.split(';').any(|p| p.trim_start().get(..3).is_some_and(|q| q.eq_ignore_ascii_case("re:")));
        let cond = |p: &str| match regex_query(p) {
            Some(re) => Cond::Regex(re),
            None if p.contains(['*', '?']) => Cond::Patterns(p.split(';').map(|p| fold_case(p.trim())).filter(|p| !p.is_empty()).collect()),
            // (folded once here, not once per name)
            None => {
                let t = fold_case(p);
                let needle = t.is_ascii().then(|| crate::textfind::Needle::new(t.as_bytes()));
                Cond::Text(t, needle)
            }
        };
        let conds = if text.is_empty() {
            Vec::new()
        } else if has_regex {
            text.split(';').map(str::trim).filter(|p| !p.is_empty()).map(cond).collect()
        } else {
            vec![cond(text)]
        };
        Query { query: query.to_string(), by_ext, conds }
    }

    fn finds(&self, name: &str) -> bool {
        self.conds.is_empty()
            || self.conds.iter().any(|c| match c {
                Cond::Regex(re) => re.is_match(name),
                Cond::Patterns(p) => matches_folded(p, name),
                Cond::Text(_, Some(n)) if name.is_ascii() => n.is_in(name.as_bytes()),
                Cond::Text(t, _) => contains_folded(name, t),
            })
    }
}

/// Runs `f` with the [`Query`] of `query`, kept per thread until the text changes.
fn with_query<R>(query: &str, f: impl FnOnce(&Query) -> R) -> R {
    thread_local! {
        static LAST: std::cell::RefCell<Option<Query>> = const { std::cell::RefCell::new(None) };
    }
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if last.as_ref().is_none_or(|q| q.query != query) {
            *last = Some(Query::new(query));
        }
        f(last.as_ref().unwrap())
    })
}

/// [`matches_patterns`] with the patterns folded beforehand.
fn matches_folded(patterns: &[String], name: &str) -> bool {
    if patterns.iter().any(|p| p == "*" || p == "*.*") {
        return true;
    }
    if name.is_ascii() {
        // (a pattern with another letter in it asks for that letter, which this name does not have)
        return patterns.iter().any(|p| p.is_ascii() && glob_ascii::<true>(p.as_bytes(), name.as_bytes()));
    }
    let name: Vec<char> = fold_case(name).chars().collect();
    patterns.iter().any(|p| glob(&p.chars().collect::<Vec<_>>(), &name))
}

/// [`glob`] on an ASCII name against an ASCII pattern, without case. `LOWER`: the pattern is in lower case already.
fn glob_ascii<const LOWER: bool>(p: &[u8], s: &[u8]) -> bool {
    let same = |p: u8, s: u8| if LOWER { p == s.to_ascii_lowercase() } else { p.eq_ignore_ascii_case(&s) };
    // The letters after the last `*` or `?` end the name, or nothing matches: "*.pdf" is answered here for most names.
    if let (Some(&f), Some(&g)) = (p.first(), s.first())
        && !matches!(f, b'*' | b'?')
        && !same(f, g)
    {
        return false;
    }
    let tail = p.iter().rev().take_while(|c| !matches!(c, b'*' | b'?')).count();
    if tail > s.len() || !p[p.len() - tail..].iter().rev().zip(s.iter().rev()).all(|(&p, &s)| same(p, s)) {
        return false;
    }
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == b'?' || same(p[pi], s[si])) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// Does the ASCII `name` match the lower-case ASCII pattern `p` (`*`, `?`), in any case?
pub fn glob_plain(p: &[u8], name: &[u8]) -> bool {
    glob_ascii::<true>(p, name)
}

/// Does `name` match one of the patterns of `spec` ("*.txt;*.md", "*.*", "rapor-??.pdf")?
/// Case-insensitive, like Windows.
pub fn matches_patterns(spec: &str, name: &str) -> bool {
    // (plain ASCII on both sides, nearly every call: nothing is made for the name or the patterns)
    if spec.is_ascii() && name.is_ascii() {
        return spec.split(';').map(str::trim).filter(|p| !p.is_empty()).any(|p| p == "*" || p == "*.*" || glob_ascii::<false>(p.as_bytes(), name.as_bytes()));
    }
    let name: Vec<char> = fold_case(name).chars().collect();
    spec.split(';').map(|p| fold_case(p.trim())).filter(|p| !p.is_empty()).any(|p| p == "*" || p == "*.*" || glob(&p.chars().collect::<Vec<_>>(), &name))
}

/// '*' any run, '?' one character.
fn glob(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_ascii() && haystack.is_ascii() {
        crate::textfind::Needle::new(needle.as_bytes()).is_in(haystack.as_bytes())
    } else {
        fold_case(haystack).contains(&fold_case(needle))
    }
}

/// [`contains_ignore_case`] for a needle that is folded already (`fold_case`), which a filter does once for all the names of a
/// folder. A name that is not plain ASCII is folded in a buffer kept per thread: typing in the filter box of a 100,000-file folder
/// with a Turkish letter in the text or in the names no longer allocates two strings per name per keystroke.
pub fn contains_folded(haystack: &str, folded_needle: &str) -> bool {
    if folded_needle.is_empty() {
        return true;
    }
    if folded_needle.is_ascii() && haystack.is_ascii() {
        return crate::textfind::Needle::new(folded_needle.as_bytes()).is_in(haystack.as_bytes());
    }
    if haystack.is_ascii() {
        // (its folded form is ASCII too, and the text asks for a letter that is not)
        return false;
    }
    thread_local! {
        static NAME: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    NAME.with(|buf| {
        let mut buf = buf.borrow_mut();
        fold_case_into(haystack, &mut buf);
        buf.contains(folded_needle)
    })
}

/// Lenient case and normalization folding for matching typed text against names: compose NFD to
/// NFC (macOS APFS/Finder hands out NFD for accented Latin and Arabic Hamza forms while keyboards
/// send NFC), lowercase, drop the combining dot `"İ".to_lowercase()` produces (so "işlem" finds
/// "İşlem"), strip Arabic Tashkeel/Tatweel (`\u{0640}`, `\u{064B}..=\u{065F}`, `\u{0670}`), map
/// Alef Wasla (`ٱ`) to bare Alef (`ا`), and treat dotless `ı` as `i`.
pub fn fold_case(s: &str) -> String {
    let mut out = String::new();
    fold_case_into(s, &mut out);
    out
}

/// [`fold_case`] into `out` (its old text goes), for a caller that folds many names with one buffer.
pub fn fold_case_into(s: &str, out: &mut String) {
    use unicode_normalization::{IsNormalized, UnicodeNormalization as _, is_nfc_quick};
    out.clear();
    // (plain ASCII, and a name already composed, which nearly every name made on Windows is, skip the composing: this runs for
    // every name a filter or a pattern looks at)
    if s.is_ascii() {
        out.push_str(s);
        out.make_ascii_lowercase();
        return;
    }
    let composed: std::borrow::Cow<str> = if is_nfc_quick(s.chars()) == IsNormalized::Yes { s.into() } else { s.nfc().collect::<String>().into() };
    out.extend(
        composed
            .chars()
            .flat_map(char::to_lowercase)
            .filter(|&c| {
                c != '\u{307}'
                    && c != '\u{0640}'
                    && !('\u{064B}'..='\u{065F}').contains(&c)
                    && c != '\u{0670}'
            })
            .map(|c| match c {
                'ı' => 'i',
                '\u{0671}' => 'ا',
                _ => c,
            }),
    );
}

/// [`fold_case`] plus the plain-letter spellings a search box accepts: the Turkish letters count
/// as their plain ones too (ş = s, ğ = g, ü = u, ö = o, ç = c, and the circumflexed â î û), as do
/// the accented a/e forms, so "sarki" finds "Şarkı" and "cafe" finds "café" as people type on a
/// keyboard without them, and the Arabic letters and digits people type for one another ("احمد"
/// finds "أحمد"). The folder filter keeps the stricter [`fold_case`] ("sek" does not find
/// "Şeker" there); every search surface folds through here so a name found in one search is found
/// in the others, Arabic vocalization and NFD names included.
pub fn fold_search(s: &str) -> String {
    // (plain ASCII, which most names are, has no letter to spell plainly: its folded case is all there is)
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    fold_case(s).chars().filter(|c| !unseen_mark(*c)).map(plain_letter).collect()
}

/// [`fold_search`] as the characters a matcher compares, with no text made in between: this runs for every name a search
/// walks past (measured on 200,000 names, plain ASCII: 205 ns a name before the searches shared one folding, 255 ns through a
/// text first, 28 ns this way; names with Turkish letters: 335, 590 and 470 ns).
pub fn fold_search_chars(s: &str) -> Vec<char> {
    if s.is_ascii() {
        return s.bytes().map(|b| b.to_ascii_lowercase() as char).collect();
    }
    fold_case(s).chars().filter(|c| !unseen_mark(*c)).map(plain_letter).collect()
}

/// The marks between letters that show nothing: the half-space (U+200C), which Persian is written with and without ("می‌خواهم",
/// "میخواهم"), the joiner, and the left-to-right and right-to-left marks a pasted name can carry.
fn unseen_mark(c: char) -> bool {
    matches!(c, '\u{200C}'..='\u{200F}')
}

/// A folded letter as the plain one a search accepts for it.
fn plain_letter(c: char) -> char {
    match c {
        'ş' => 's',
        'ğ' => 'g',
        'ü' | 'û' => 'u',
        'ö' => 'o',
        'ç' => 'c',
        'î' => 'i',
        'â' | 'á' | 'à' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        // Arabic as people type it: the hamza or madda on a letter is mostly left out, and a final ة / ى is written ه / ي
        'أ' | 'إ' | 'آ' => 'ا',
        'ؤ' => 'و',
        'ة' => 'ه',
        // (U+06CC and U+06A9: the Persian keyboard's yeh and kaf, which look the same)
        'ى' | 'ئ' | '\u{06CC}' => 'ي',
        '\u{06A9}' => 'ك',
        // Arabic and Persian digits: "2026" finds "٢٠٢٦"
        '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
        '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
        c => c,
    }
}

/// The row type-ahead ("find as you type") lands on: the next name, from `from`, whose folded
/// form starts with the folded `typed` text, wrapping at the end — the Windows list's rule
/// (`folder_view.rs` `on_typeahead`, issue 2347). `from` is where the search starts (the row
/// after the cursor for a fresh text, the cursor itself while one is being extended); the caller
/// knows its own buffer and decides. A name's leading dot is part of the name, on both sides,
/// so "o" finds `OrbStack` and ".o" finds `.orbstack`. `None` for an empty text or no match.
pub fn typeahead_row(names: &[impl AsRef<str>], typed: &str, from: usize) -> Option<usize> {
    let needle = fold_case(typed);
    let n = names.len();
    if needle.is_empty() || n == 0 {
        return None;
    }
    let start = from % n;
    let plain = needle.is_ascii();
    let hit = |name: &str| {
        // (an ASCII name folds to its lower case: compared as it is, with no text made for it)
        if name.is_ascii() {
            return plain && name.len() >= needle.len() && name.as_bytes()[..needle.len()].eq_ignore_ascii_case(needle.as_bytes());
        }
        fold_case(name).starts_with(&needle)
    };
    (start..n).chain(0..start).find(|&i| hit(names[i].as_ref()))
}

/// The regular expression of a filter text written as `re:<pattern>` (the prefix in any case),
/// for the filter of an open folder (issue 1788: it knew only a substring and the `*` / `?`
/// patterns). `None` for any other text, for an empty pattern and for one that does not compile:
/// the text is then read as it always was, so a half-typed expression still filters something
/// instead of hiding every name.
///
/// The expression is matched against the shown name without case, like the rest of the filter
/// (and Windows' own search box).
fn regex_query(text: &str) -> Option<regex::Regex> {
    let pattern = text.get(..3).filter(|p| p.eq_ignore_ascii_case("re:")).map(|_| text[3..].trim_start())?;
    if pattern.is_empty() {
        return None;
    }
    regex::RegexBuilder::new(pattern).case_insensitive(true).build().ok()
}

#[cfg(test)]
mod fold_tests {
    use super::*;

    #[test]
    fn turkish_matching() {
        assert!(contains_ignore_case("İşlem raporu.txt", "işlem"));
        assert!(contains_ignore_case("ılık.txt", "ilik"));
        assert!(contains_ignore_case("IMG_001.jpg", "ımg"));
        assert!(contains_ignore_case("Şeker.txt", "şek"));
        assert!(!contains_ignore_case("Şeker.txt", "sek"));
    }

    #[test]
    fn nfd_and_arabic_tashkeel_matching() {
        // NFD names from macOS Finder/Safari matched against NFC keyboard input
        assert!(contains_ignore_case("cafe\u{0301}.pdf", "café"));
        assert!(contains_ignore_case("go\u{0308}ru\u{0308}ntu\u{0308}.jpg", "görüntü"));
        assert!(contains_ignore_case("ت\u{0627}\u{0654}مين_المشروع.pdf", "تأمين"));
        // Vocalized (Tashkeel) and Kashida (Tatweel) Arabic filenames matched by plain query
        assert!(contains_ignore_case("بِسْمِ_اللَّهِ.pdf", "بسم الله".split_whitespace().next().unwrap()));
        assert!(contains_ignore_case("مُشْرُوعـنا.docx", "مشروعنا"));
        assert!(contains_ignore_case("ٱلْكِتَاب.pdf", "الكتاب"));
    }

    #[test]
    fn search_folding_matches_the_filter_and_plain_spellings() {
        // the Arabic name the folder filter finds by its plain spelling is found by search too
        assert!(fold_search("ٱلْكِتَاب.pdf").contains(&fold_search("الكتاب")));
        assert!(fold_search("مُشْرُوعـنا.docx").contains(&fold_search("مشروعنا")));
        // a decomposed name and a plain-spelling query meet in the middle
        assert!(fold_search("cafe\u{0301}.pdf").contains(&fold_search("cafe")));
        // the plain Turkish spellings search has always accepted stay accepted
        assert!(fold_search("Şarkı.mp3").contains(&fold_search("sarki")));
        assert!(fold_search("IŞIK.txt").contains(&fold_search("isik")));
        // while the folder filter itself stays strict
        assert!(!contains_ignore_case("Şeker.txt", "sek"));
        // the matcher's form is the same folding, letter for letter
        for name in ["Report (copy).DOCX", "Şarkı.mp3", "IŞIK.txt", "ٱلْكِتَاب.pdf", "cafe\u{0301}.pdf", ""] {
            assert_eq!(fold_search_chars(name).into_iter().collect::<String>(), fold_search(name), "{name:?}");
        }
    }

    #[test]
    fn search_does_not_need_the_marks_nobody_sees() {
        for (typed, name) in [
            // Persian with and without its half-space
            ("میخواهم", "می\u{200C}خواهم.txt"),
            ("می\u{200C}خواهم", "میخواهم.txt"),
            ("کتابها", "کتاب\u{200C}ها"),
            // direction marks that came along with a pasted name
            ("report 2026", "\u{200F}report\u{200E} 2026.pdf"),
        ] {
            assert!(fold_search(name).contains(&fold_search(typed)), "{typed} -> {name}");
            assert_eq!(fold_search_chars(name).into_iter().collect::<String>(), fold_search(name), "{name:?}");
        }
        // the organizing rules, which move files, fold with `fold_case` and still tell the two apart
        assert_ne!(fold_case("می\u{200C}خواهم"), fold_case("میخواهم"));
    }

    #[test]
    fn search_finds_arabic_names_as_people_type_them() {
        for (typed, name) in [
            ("احمد", "أحمد.pdf"),
            ("أحمد", "احمد.pdf"),
            ("ايصال الايجار", "إيصال الإيجار.pdf"),
            ("اخر", "آخر تقرير.docx"),
            ("مومن", "مؤمن.pdf"),
            ("سوال", "سؤال.docx"),
            ("رييس", "رئيس القسم.pdf"),
            // (the hamza as a mark of its own, as macOS stores it)
            ("مومن", "مو\u{0654}من.pdf"),
            ("فاتوره", "فاتورة.pdf"),
            ("مستشفي", "مستشفى.pdf"),
            // Arabic and Persian digits, typed either way
            ("2026", "تقرير ٢٠٢٦.pdf"),
            ("٢٠٢٦", "report 2026.pdf"),
            ("1405", "گزارش ۱۴۰۵.pdf"),
            // the Persian keyboard's kaf and yeh
            ("كتابي", "\u{06A9}تاب\u{06CC}.pdf"),
        ] {
            assert!(fold_search(name).contains(&fold_search(typed)), "{typed} -> {name}");
        }
        assert!(!fold_search("سعد.txt").contains(&fold_search("سعيد")));
        // the folder filter and the organizing rules, which move files, keep these letters apart
        assert!(!contains_ignore_case("أحمد.pdf", "احمد"));
        assert!(!contains_ignore_case("مؤمن.pdf", "مومن"));
        assert!(!matches_patterns("فاتوره*", "فاتورة.pdf"));
    }

    #[test]
    fn typeahead_finds_the_next_match() {
        // the reporter's folder (issue 2347): "o" from the top lands on OrbStack, not on the
        // lowercase dotfolder, whose leading dot is part of its name
        let names = [".orbstack", "OrbStack", "ote.txt", "Pictures"];
        assert_eq!(typeahead_row(&names, "o", 0), Some(1));
        assert_eq!(typeahead_row(&names, "O", 0), Some(1));
        // a fresh text starts after the cursor; an extending one at the cursor (the caller picks)
        assert_eq!(typeahead_row(&names, "o", 2), Some(2));
        assert_eq!(typeahead_row(&names, "o", 3), Some(1)); // wraps
        assert_eq!(typeahead_row(&names, "orb", 1), Some(1)); // stays on the match being extended
        assert_eq!(typeahead_row(&names, "orbsta", 1), Some(1)); // still a prefix of OrbStack
        assert_eq!(typeahead_row(&names, "orbsz", 1), None); // no name starts with this
        assert_eq!(typeahead_row(&names, ".o", 0), Some(0));
        assert_eq!(typeahead_row(&names, "z", 0), None);
        assert_eq!(typeahead_row(&names, "", 0), None);
        assert_eq!(typeahead_row(&[] as &[&str], "o", 0), None);
    }

    #[test]
    fn typeahead_folds_case_and_script() {
        let names = ["İşlem.txt", "ilik.txt", "cafe\u{0301}.pdf"];
        assert_eq!(typeahead_row(&names, "iş", 0), Some(0)); // Turkish dotted capital
        assert_eq!(typeahead_row(&names, "ıl", 0), Some(1)); // dotless ı matches the i of ilik
        assert_eq!(typeahead_row(&names, "café", 0), Some(2)); // composed needle, decomposed name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ext_parsing() {
        assert_eq!(&*Entry::new("a.TXT", EntryKind::File, 0, 0, 0, 0).ext, "txt");
        assert_eq!(&*Entry::new(".gitignore", EntryKind::File, 0, 0, 0, 0).ext, "");
        assert_eq!(&*Entry::new("noext", EntryKind::File, 0, 0, 0, 0).ext, "");
        assert_eq!(&*Entry::new("trailing.", EntryKind::File, 0, 0, 0, 0).ext, "");
        assert_eq!(&*Entry::new("dir.d", EntryKind::Dir, 0, 0, 0, 0).ext, "");
        assert_eq!(Entry::new("photo.jpeg", EntryKind::File, 0, 0, 0, 0).stem_len(), 5);
        // lower-casing changes byte length: must not underflow or split a char
        let e = Entry::new("x.İİİ", EntryKind::File, 0, 0, 0, 0);
        assert_eq!(&e.name[..e.stem_len()], "x");
        let k = Entry::new("a.\u{212A}", EntryKind::File, 0, 0, 0, 0);
        assert_eq!(&k.name[..k.stem_len()], "a");
    }

    /// Issue 1298: an Open/Save dialog's type filter keeps shortcuts, which may lead to a folder (Windows' own dialog shows them);
    /// a folder picker still lists folders only.
    #[test]
    fn a_dialog_type_filter_keeps_shortcuts() {
        let link = Entry::new("Projeler.lnk", EntryKind::File, 0, 0, 0, 0);
        let other = Entry::new("a.rs", EntryKind::File, 0, 0, 0, 0);
        let f = Filter { patterns: "*.txt".into(), ..Default::default() };
        assert!(f.accepts(&link));
        assert!(!f.accepts(&other));
        let folders = Filter { folders_only: true, ..Default::default() };
        assert!(!folders.accepts(&link));
    }

    #[test]
    fn filter_hidden_and_query() {
        let hidden = Entry::new("h", EntryKind::File, 0, 0, 0, attrs::HIDDEN);
        let normal = Entry::new("Rapor.pdf", EntryKind::File, 0, 0, 0, 0);
        let f = Filter::default();
        assert!(!f.accepts(&hidden));
        assert!(f.accepts(&normal));
        assert!(matches_patterns("*.txt;*.MD", "Notlar.md") && !matches_patterns("*.txt", "a.rs") && matches_patterns("*.*", "README"));
        assert!(matches_patterns("rapor-??.pdf", "RAPOR-01.pdf") && !matches_patterns("rapor-??.pdf", "rapor-1.pdf"));
        let f = Filter { query: "rap".into(), show_hidden: true, ..Default::default() };
        assert!(f.accepts(&normal));
        assert!(!f.accepts(&hidden));
        assert!(contains_ignore_case("Çalışma", "çalış"));
        // the folded needle finds what contains_ignore_case finds, for every mix of ASCII and other letters
        for (h, n) in [
            ("İşlem raporu.txt", "işlem"), ("ılık.txt", "ilik"), ("IMG_001.jpg", "ımg"), ("Şeker.txt", "şek"), ("Şeker.txt", "sek"),
            ("cafe\u{0301}.pdf", "café"), ("مُشْرُوعـنا.docx", "مشروعنا"), ("Report.PDF", "port"), ("Report.PDF", "PORT"), ("Çalışma", "A"),
            ("ılık", "I"), ("abc", "\u{307}"), ("abc", "x"), ("", "a"), ("Rapor Şubat.PDF", "ş"), ("Rapor Şubat.PDF", "S"),
        ] {
            assert_eq!(contains_folded(h, &fold_case(n)), contains_ignore_case(h, n), "{h:?} / {n:?}");
        }
        assert!(contains_folded("abc", ""), "an empty needle finds everything");
        let mut buf = String::from("old");
        fold_case_into("ÇALIŞ", &mut buf);
        assert_eq!(buf, fold_case("ÇALIŞ"));
    }

    #[test]
    fn a_query_with_a_star_is_a_pattern() {
        let pdf = Entry::new("Rapor.PDF", EntryKind::File, 0, 0, 0, 0);
        let txt = Entry::new("pdf notes.txt", EntryKind::File, 0, 0, 0, 0);
        let f = Filter { query: "*.pdf".into(), ..Default::default() };
        assert!(f.accepts(&pdf) && !f.accepts(&txt));
        let f = Filter { query: "rap?r*".into(), ..Default::default() };
        assert!(f.accepts(&pdf) && !f.accepts(&txt));
        // without one it stays "contains"
        let f = Filter { query: "pdf".into(), ..Default::default() };
        assert!(f.accepts(&pdf) && f.accepts(&txt));
        // an extension asked for, alone and beside a part of the name
        let f = Filter { query: "ext:pdf".into(), ..Default::default() };
        assert!(f.accepts(&pdf) && !f.accepts(&txt));
        let f = Filter { query: "notes ext:txt,md".into(), ..Default::default() };
        assert!(f.accepts(&txt) && !f.accepts(&pdf));
        let f = Filter { query: "rapor ext:txt".into(), ..Default::default() };
        assert!(!f.accepts(&txt) && !f.accepts(&pdf));
    }
}

#[cfg(test)]
mod regex_filter_tests {
    use super::*;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 0, 0, 0, 0)
    }

    /// Issue 1788: `re:` in the filter is a regular expression, not text to find in the name.
    #[test]
    fn a_regex_after_re_is_matched_as_one() {
        let f = Filter { query: r"re:^rapor-\d+\.pdf$".into(), ..Default::default() };
        assert!(f.accepts(&file("rapor-12.pdf")));
        assert!(!f.accepts(&file("xrapor-12.pdf")), "the ^ is an anchor, not a character to find");
        assert!(!f.accepts(&file("rapor-x.pdf")));
        // the prefix is read in any case, and the expression ignores case like the rest of the filter
        assert!(Filter { query: "RE:^readme".into(), ..Default::default() }.accepts(&file("README.md")));
        // the words beside it still work: an extension asked for, with a regex for the name
        let g = Filter { query: "re:^a ext:pdf".into(), ..Default::default() };
        assert!(g.accepts(&file("a.pdf")) && !g.accepts(&file("a.txt")) && !g.accepts(&file("b.pdf")));
    }

    #[test]
    fn a_regex_and_a_pattern_can_be_asked_for_together() {
        let f = Filter { query: r"re:^rapor-\d+\.pdf$;*.md".into(), ..Default::default() };
        assert!(f.accepts(&file("rapor-12.pdf")), "the regex condition");
        assert!(f.accepts(&file("notes.md")), "the pattern beside it");
        assert!(!f.accepts(&file("notes.txt")));
    }

    #[test]
    fn an_empty_or_broken_expression_stays_plain_text() {
        // it does not compile: the text is looked for as it is, so what was typed is still seen
        assert!(Filter { query: "re:[".into(), ..Default::default() }.accepts(&file("re:[ notes.txt")));
        // an empty pattern is no regex either: "re:" is text like any other
        assert!(Filter { query: "re:".into(), ..Default::default() }.accepts(&file("re: notes.txt")));
        // a query without the prefix is filtered as it always was
        assert!(Filter { query: "notes".into(), ..Default::default() }.accepts(&file("my notes.txt")));
    }

    #[test]
    fn each_new_filter_text_is_matched_as_itself() {
        // a session types many expressions: every key of one makes a new one
        for i in 0..100 {
            let f = Filter { query: format!("re:^n{i}$"), ..Default::default() };
            assert!(f.accepts(&file(&format!("N{i}"))) && !f.accepts(&file(&format!("n{i}x"))), "{i}");
        }
        let names = ["Rapor-12.PDF", "notes.md", "işlem.txt", "a;b.txt"];
        let kept = |q: &str| names.iter().map(|n| Filter { query: q.into(), ..Default::default() }.accepts(&file(n))).collect::<Vec<_>>();
        assert_eq!(kept("*.pdf"), [true, false, false, false]);
        assert_eq!(kept("r?por*"), [true, false, false, false]);
        assert_eq!(kept("İŞ*.TXT"), [false, false, true, false]);
        assert_eq!(kept("*.md;*.txt"), [false, true, true, true]);
        assert_eq!(kept("a;b"), [false, false, false, true]);
        assert_eq!(kept("re:^n;*.pdf"), [true, true, false, false]);
        assert_eq!(kept("*.pdf"), [true, false, false, false]);
        assert_eq!(kept("ext:txt"), [false, false, true, true]);
        assert_eq!(kept("*"), [true, true, true, true]);
    }
}

/// One `Arc` per extension and listing thread instead of one per entry: a folder of 100,000
/// photos holds a handful of different extensions, each then counted, not copied.
fn shared_ext(raw: &str) -> Arc<str> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static EXTS: RefCell<HashMap<Box<str>, Arc<str>>> = RefCell::new(HashMap::new());
        // The extensions met last, by length and two letters: a folder has a few, over and over.
        static RECENT: RefCell<[Option<Arc<str>>; 64]> = const { RefCell::new([const { None }; 64]) };
    }
    let b = raw.as_bytes();
    let slot = match (b.first(), b.last()) {
        (Some(&f), Some(&l)) => (b.len() ^ (usize::from(f) << 2) ^ (usize::from(l) * 5)) & 63,
        _ => 0,
    };
    // (only a text that is its own lower case is ever in there as it stands)
    if let Some(a) = RECENT.with(|r| r.borrow()[slot].as_ref().filter(|a| ***a == *raw).cloned()) {
        return a;
    }
    let a = known_ext(raw, &EXTS);
    if *a == *raw {
        RECENT.with(|r| r.borrow_mut()[slot] = Some(a.clone()));
    }
    return a;

    fn known_ext(raw: &str, exts: &'static std::thread::LocalKey<RefCell<HashMap<Box<str>, Arc<str>>>>) -> Arc<str> {
    // most extensions are lower-case already: no allocation to look them up
    let lower;
    let key: &str = if raw.bytes().any(|b| b.is_ascii_uppercase()) || !raw.is_ascii() {
        lower = raw.to_lowercase();
        &lower
    } else {
        raw
    };
    exts.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(a) = m.get(key) {
            return a.clone();
        }
        let a: Arc<str> = key.into();
        // long-tail extensions (hashes, numbered parts) must not grow it without bound
        if m.len() < 4096 {
            m.insert(key.into(), a.clone());
        }
        a
    })
    }
}
