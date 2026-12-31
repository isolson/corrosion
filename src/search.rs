// Ranked, typo-tolerant search over text folded once per scan or refresh.
#[cfg(any(feature = "live-tv", test))]
use serde_json::Value as V;

// Lowercase, strip Latin diacritics, drop apostrophes, and turn every other
// run of non-alphanumeric characters into one space.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    let push = |out: &mut String, text: &str, gap: &mut bool| {
        if *gap && !out.is_empty() {
            out.push(' ')
        }
        *gap = false;
        out.push_str(text)
    };
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            '\'' | '\u{2019}' | '\u{0300}'..='\u{036f}' => {}
            _ => match latin(c) {
                Some(base) => push(&mut out, base, &mut gap),
                None if c.is_alphanumeric() => push(&mut out, c.encode_utf8(&mut [0; 4]), &mut gap),
                None => gap = true,
            },
        }
    }
    out
}
fn latin(c: char) -> Option<&'static str> {
    Some(match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ð' | 'ď' | 'đ' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'þ' => "th",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}
// Folded search text for one item or channel.
#[derive(Clone, Default)]
pub struct Entry {
    name: Box<str>,
    compact: Box<str>,
    // Year, genres and series name.
    extra: Box<str>,
    overview: Box<str>,
    // 0 for movies and series, 1 for other kinds, MAX for views (never matched).
    rank: u8,
}
impl Entry {
    pub fn from_parts<'a>(
        name: &str,
        kind: &str,
        year: Option<u32>,
        genres: impl Iterator<Item = &'a str>,
        series_name: Option<&'a str>,
        overview: &str,
    ) -> Self {
        let name = fold(name);
        let mut extra = year.map(|y| y.to_string()).unwrap_or_default();
        for word in genres.chain(series_name).map(fold) {
            if !word.is_empty() {
                if !extra.is_empty() {
                    extra.push(' ');
                }
                extra.push_str(&word);
            }
        }
        Self {
            compact: name.replace(' ', "").into(),
            name: name.into(),
            extra: extra.into(),
            overview: fold(overview).into(),
            rank: match kind {
                "Movie" | "Series" => 0,
                "CollectionFolder" => u8::MAX,
                _ => 1,
            },
        }
    }
    #[cfg(any(feature = "live-tv", test))]
    pub fn new(x: &V) -> Self {
        let genres = x["Genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str);
        Self::from_parts(
            x["Name"].as_str().unwrap_or(""),
            x["Type"].as_str().unwrap_or(""),
            x["ProductionYear"]
                .as_u64()
                .and_then(|y| u32::try_from(y).ok()),
            genres,
            x["SeriesName"].as_str(),
            x["Overview"].as_str().unwrap_or(""),
        )
    }
    // The folded name, also used for A-Z jumps.
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn rank(&self) -> u8 {
        self.rank
    }
}
const QUERY_BYTES: usize = 256;
const QUERY_TOKENS: usize = 8;
// The largest char boundary at or below `max`.
fn floor(s: &str, max: usize) -> usize {
    (0..=max.min(s.len()))
        .rev()
        .find(|&i| s.is_char_boundary(i))
        .unwrap_or(0)
}
pub struct Query {
    folded: String,
    compact: String,
    // Each token, the same token after a space (for word-start matches), and its ASCII char mask.
    tokens: Vec<(String, String, u64)>,
}
// Bitmask of ASCII lowercase letters (0..26) and digits (26..36). Returns None for non-ASCII.
fn ascii_mask(bytes: &[u8]) -> Option<u64> {
    let mut mask = 0u64;
    for &b in bytes {
        match b {
            b'a'..=b'z' => mask |= 1u64 << (b - b'a'),
            b'0'..=b'9' => mask |= 1u64 << (26 + (b - b'0')),
            _ => return None,
        }
    }
    Some(mask)
}
impl Query {
    // Bounded work for any input: at most QUERY_BYTES of folded text and
    // QUERY_TOKENS distinct tokens.
    pub fn new(raw: &str) -> Option<Self> {
        let mut folded = fold(&raw[..floor(raw, 4 * QUERY_BYTES)]);
        folded.truncate(floor(&folded, QUERY_BYTES));
        let mut tokens = Vec::<(String, String, u64)>::new();
        for t in folded.split(' ').filter(|t| !t.is_empty()) {
            if tokens.len() == QUERY_TOKENS {
                break;
            }
            if !tokens.iter().any(|(seen, _, _)| seen == t) {
                let mask = ascii_mask(t.as_bytes()).unwrap_or(0);
                tokens.push((t.to_owned(), format!(" {t}"), mask))
            }
        }
        (!tokens.is_empty()).then(|| Self {
            compact: folded.replace(' ', ""),
            folded,
            tokens,
        })
    }
}
// Every token must match. Whole-name matches outrank per-token matches.
pub fn score(e: &Entry, q: &Query) -> Option<u32> {
    if e.rank == u8::MAX {
        return None;
    }
    let mut total = 0;
    for (t, spaced, mask) in &q.tokens {
        total += token(e, t, spaced, *mask)?;
    }
    let whole = if *e.name == q.folded {
        5000
    } else if e.name.starts_with(&q.folded) {
        4000
    } else if *e.compact == q.compact {
        3000
    } else if e.compact.starts_with(&q.compact) {
        2000
    } else {
        0
    };
    Some(whole + total)
}
fn starts_word(hay: &str, t: &str, spaced: &str) -> bool {
    hay.starts_with(t) || hay.contains(spaced)
}
// Title word > title word prefix > compact title > typo in a title word >
// year, genre or series name > overview word.
fn token(e: &Entry, t: &str, spaced: &str, t_mask: u64) -> Option<u32> {
    let mut prefix = false;
    for w in e.name.split(' ') {
        if w == t {
            return Some(720);
        }
        prefix |= w.starts_with(t);
    }
    if prefix {
        return Some(700);
    }
    if t.len() >= 3 && e.compact.contains(t) {
        return Some(600);
    }
    // Only words of letters tolerate typos; S01E02 never matches S01E03.
    let max = match t.len() {
        _ if !t.bytes().all(|b| b.is_ascii_lowercase()) => 0,
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    };
    if max > 0 {
        let typo = e
            .name
            .split(' ')
            .filter_map(|w| edits_masked(w.as_bytes(), t.as_bytes(), max, t_mask))
            .min();
        if let Some(d) = typo {
            return Some(500 - 100 * d as u32);
        }
    }
    if starts_word(&e.extra, t, spaced) {
        return Some(250);
    }
    (t.len() >= 3 && starts_word(&e.overview, t, spaced)).then_some(100)
}
#[cfg(test)]
fn edits(a: &[u8], b: &[u8], max: usize) -> Option<usize> {
    edits_masked(a, b, max, ascii_mask(b).unwrap_or(0))
}
// Optimal string alignment distance (Damerau-Levenshtein with adjacent
// transpositions), or None once it must exceed `max`.
fn edits_masked(a: &[u8], b: &[u8], max: usize, b_mask: u64) -> Option<usize> {
    const N: usize = 32;
    if max == 0 || a.len().abs_diff(b.len()) > max || a.len() >= N || b.len() >= N {
        return None;
    }
    // Each edit operation changes at most 2 distinct characters in the presence set.
    if b_mask != 0
        && let Some(a_mask) = ascii_mask(a)
        && (a_mask ^ b_mask).count_ones() > (max * 2) as u32
    {
        return None;
    }
    let max_u8 = max as u8;
    let (mut before, mut prev, mut row) = ([0u8; N], [0u8; N], [0u8; N]);
    for (j, cell) in prev.iter_mut().enumerate().take(b.len() + 1) {
        *cell = j as u8
    }
    for i in 1..=a.len() {
        row[0] = i as u8;
        let mut low = i as u8;
        for j in 1..=b.len() {
            let cost = u8::from(a[i - 1] != b[j - 1]);
            row[j] = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1)
            }
            low = low.min(row[j]);
        }
        if low > max_u8 {
            return None;
        }
        before = prev;
        prev = row;
    }
    Some(usize::from(prev[b.len()])).filter(|d| *d <= max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn entry(name: &str, kind: &str) -> Entry {
        Entry::new(
            &json!({"Name":name,"Type":kind,"ProductionYear":2004,"Genres":["Comedy"],
            "Overview":"A lonely robot cleans the Earth."}),
        )
    }
    fn hit(name: &str, q: &str) -> Option<u32> {
        score(&entry(name, "Movie"), &Query::new(q)?)
    }
    #[test]
    fn folds_case_accents_and_punctuation() {
        for (raw, folded) in [
            ("Spider-Man", "spider man"),
            ("WALL·E", "wall e"),
            ("Amélie", "amelie"),
            ("Über Señor Ærø", "uber senor aero"),
            ("Schindler's List", "schindlers list"),
            ("  30 Rock!! ", "30 rock"),
            ("Ame\u{301}lie", "amelie"),
        ] {
            assert_eq!(fold(raw), folded, "{raw}");
        }
    }
    #[test]
    fn ranks_exact_prefix_compact_typo_extra_and_overview() {
        let exact = hit("Interstellar", "interstellar").unwrap();
        let prefix = hit("Interstellar", "inter").unwrap();
        let compact = hit("Spider-Man", "spiderman").unwrap();
        let word = hit("The Amazing Spider-Man", "spider").unwrap();
        let typo = hit("Interstellar", "interstelar").unwrap();
        let typo2 = hit("The Shawshank Redemption", "shawshnk").unwrap();
        let extra = hit("Garden State", "comedy").unwrap();
        let overview = hit("WALL·E", "robot").unwrap();
        assert!(
            exact > prefix && prefix > compact && compact > word,
            "{exact} {prefix} {compact} {word}"
        );
        assert!(word > typo2 && typo > extra && extra > overview);
        assert!(hit("WALL·E", "walle").is_some());
        assert!(hit("30 Rock", "30rock").is_some());
        assert!(hit("Amélie", "amelie").unwrap() >= 5000);
        // Every token must match.
        assert!(hit("Garden State", "comedy 2004").is_some());
        assert!(hit("Garden State", "comedy 1999").is_none());
        // Short words and numbers never fuzzy match.
        assert!(hit("Cat", "bat").is_none());
        assert!(hit("Cats", "bats").is_some());
        assert!(hit("Show S01E02", "s01e03").is_none());
        assert!(hit("Interstellar", "intersteller").is_some());
        assert!(hit("Interstellar", "xyzerstellar").is_none());
        // Views never match.
        assert!(
            score(
                &entry("Movies", "CollectionFolder"),
                &Query::new("movies").unwrap()
            )
            .is_none()
        );
        assert!(Query::new(" -- ").is_none());
    }
    #[test]
    fn queries_are_bounded_and_deduplicated() {
        let q = Query::new(&"the ".repeat(50_000)).unwrap();
        assert_eq!(q.tokens.len(), 1);
        assert!(q.folded.len() <= QUERY_BYTES);
        let many = (0..100).map(|n| format!("w{n} é")).collect::<String>();
        let q = Query::new(&many).unwrap();
        assert_eq!(q.tokens.len(), QUERY_TOKENS);
        assert!(q.folded.len() <= QUERY_BYTES);
        // Truncation never splits a character.
        let q = Query::new(&"ж".repeat(1000)).unwrap();
        assert!(q.folded.len() <= QUERY_BYTES && q.folded.chars().all(|c| c == 'ж'));
    }
    #[test]
    fn edit_distance_counts_transpositions_once() {
        assert_eq!(edits(b"interstellar", b"interstelar", 2), Some(1));
        assert_eq!(edits(b"shawshank", b"shawshnak", 2), Some(1));
        assert_eq!(edits(b"abcd", b"abcd", 1), Some(0));
        assert_eq!(edits(b"abcd", b"wxyz", 2), None);
    }
    // cargo test --release -- --ignored search_scales
    #[test]
    #[ignore]
    fn search_scales_to_ten_thousand_titles() {
        let words = [
            "red", "night", "river", "storm", "shadow", "garden", "empire", "winter",
        ];
        let entries = (0..10_000)
            .map(|n| {
                let name = format!("{} {} {n}", words[n % 8], words[(n / 8) % 8]);
                Entry::new(&json!({"Name":name,"Type":"Episode","ProductionYear":1990 + n % 30,
                    "Genres":["Drama","Comedy"],"SeriesName":words[n % 5],
                    "Overview":"A long overview with many words that describe the plot in detail for the viewer."}))
            })
            .collect::<Vec<_>>();
        for q in ["shadw", "interstelar", "river storm", "comedy 2004", "e"] {
            let q = Query::new(q).unwrap();
            let start = std::time::Instant::now();
            let n = entries.iter().filter_map(|e| score(e, &q)).count();
            let took = start.elapsed();
            eprintln!("{} hits in {took:?}", n);
            assert!(took < std::time::Duration::from_millis(5));
        }
    }
}
