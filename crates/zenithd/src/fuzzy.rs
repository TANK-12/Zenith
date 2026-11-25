//! Forgiving matching for search: a whole word, the start of a word, the
//! first letters of the title's words ("mc" for Mission Control), the text
//! anywhere, the letters in order, then typos. A typo costs less when it is a
//! neighbouring key on a QWERTY keyboard, a swapped pair or a doubled letter,
//! so "calnder", "setings" and "musci" still find what was meant.

/// How a query matched, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum How {
    /// A whole word or alias, or a shortcut learnt from earlier picks.
    Exact,
    /// The start of a word.
    Prefix,
    /// The first letters of the title's words.
    Initials,
    /// Somewhere inside the text.
    Inside,
    /// Its letters in order inside the title.
    Letters,
    /// Within a few cheap typos of a word.
    Typo,
}

impl How {
    /// A guess (letters in order or typos) rather than the text as typed.
    pub fn is_close(self) -> bool {
        matches!(self, How::Letters | How::Typo)
    }

    /// Its name for the faces.
    pub fn name(self) -> &'static str {
        match self {
            How::Exact => "exact",
            How::Prefix => "prefix",
            How::Initials => "initials",
            How::Inside => "inside",
            How::Letters => "letters",
            How::Typo => "typo",
        }
    }
}

/// What one item is matched against.
pub struct Text<'a> {
    /// Its title: words, initials, letters in order and typos.
    pub title: &'a str,
    /// More words, such as ids and aliases: words and typos.
    pub words: &'a str,
    /// Matched only as written, never for typos (paths, help lines).
    pub detail: &'a str,
}

/// Words longer than this are compared by their start only.
const LONGEST: usize = 32;
/// Typo costs: a neighbouring key, any other key, a swapped pair, a missed
/// or extra letter, and a doubled letter typed once (or a letter typed twice).
const NEAR_KEY: f32 = 0.45;
const OTHER_KEY: f32 = 1.0;
const SWAP: f32 = 0.35;
const GAP: f32 = 0.8;
const DOUBLE: f32 = 0.5;

/// The most a term's typos may cost, however long it is: past about two
/// slips a "close" word is a different word ("calnder" is Calendar, not Ladder).
const MOST_BUDGET: f32 = 2.0;

/// The typo budget for a term of `n` letters (none under three).
pub fn budget(n: usize) -> f32 {
    if n < 3 {
        0.0
    } else {
        (0.35 * n as f32).clamp(1.0, MOST_BUDGET)
    }
}

/// Splits lower-case text into its words.
pub fn words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The score and kind of the best match of `query` (lower case, trimmed)
/// with `terms` (its words), or `None` when some term matches nothing.
pub fn score(query: &str, terms: &[&str], text: &Text) -> Option<(u32, How)> {
    let title = text.title.to_lowercase();
    let extra = text.words.to_lowercase();
    let detail = text.detail.to_lowercase();
    let tw = words(&title);
    let ww = words(&extra);
    let all = format!("{title} {detail} {extra}");
    let mut by_terms = Some((0u32, How::Exact));
    for t in terms {
        let Some((s, how)) = term(t, &tw, &ww, &all) else {
            by_terms = None;
            break;
        };
        by_terms = by_terms.map(|(total, worst)| (total + s, worst.max(how)));
    }
    if let Some((total, how)) = by_terms.as_mut() {
        // The title starting with the whole query still scores most, as before.
        if title.starts_with(query) {
            *total += 50;
            *how = (*how).min(How::Prefix);
        }
    }
    let by_initials = initials(query, &tw).then_some((120, How::Initials));
    match (by_terms, by_initials) {
        (Some(a), Some(b)) => Some(if b.0 > a.0 { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// "mc" for Mission Control: the query, without spaces, is the start of the
/// title's initials (two words at least, two letters at least).
fn initials(query: &str, title_words: &[&str]) -> bool {
    let q: String = query.chars().filter(|c| !c.is_whitespace()).collect();
    let n = q.chars().count();
    if title_words.len() < 2 || !(2..=6).contains(&n) || !q.chars().all(char::is_alphabetic) {
        return false;
    }
    let heads: String = title_words
        .iter()
        .filter_map(|w| w.chars().next())
        .collect();
    heads.starts_with(&q)
}

fn term(t: &str, tw: &[&str], ww: &[&str], all: &str) -> Option<(u32, How)> {
    if tw.contains(&t) {
        return Some((100, How::Exact));
    }
    if ww.contains(&t) {
        return Some((90, How::Exact));
    }
    if tw.iter().any(|w| w.starts_with(t)) {
        return Some((80, How::Prefix));
    }
    if ww.iter().any(|w| w.starts_with(t)) {
        return Some((70, How::Prefix));
    }
    if all.contains(t) {
        return Some((40, How::Inside));
    }
    let n = t.chars().count();
    let allowed = budget(n);
    if allowed > 0.0 {
        let mut best = f32::MAX;
        for w in tw.iter().chain(ww) {
            best = best.min(distance(t, w, allowed));
            // A word still being typed: its start, a little less sure than a whole word.
            let len = w.chars().count();
            if n >= 4 && len > n + 1 {
                for cut in [n, n + 1] {
                    let head: String = w.chars().take(cut).collect();
                    best = best.min(distance(t, &head, allowed) + 0.1);
                }
            }
        }
        if best <= allowed {
            return Some(((60.0 - 15.0 * best).max(10.0) as u32, How::Typo));
        }
    }
    if n >= 4 && in_order(t, tw) {
        return Some((20, How::Letters));
    }
    None
}

/// Whether the letters of `t` come in order in the title, starting at the
/// start of one of its words ("stngs" in Settings).
fn in_order(t: &str, tw: &[&str]) -> bool {
    let compact: Vec<char> = tw.iter().flat_map(|w| w.chars()).collect();
    let mut starts = Vec::new();
    let mut at = 0;
    for w in tw {
        starts.push(at);
        at += w.chars().count();
    }
    let want: Vec<char> = t.chars().collect();
    starts.into_iter().any(|s| {
        compact.get(s) == want.first() && {
            let mut need = want.iter().peekable();
            for c in &compact[s..] {
                if need.peek() == Some(&c) {
                    need.next();
                }
            }
            need.peek().is_none()
        }
    })
}

/// Where a key sits: row and column, the column shifted the way the rows are.
fn key(c: char) -> Option<(i32, f32)> {
    const ROWS: [(&str, f32); 3] = [("qwertyuiop", 0.0), ("asdfghjkl", 0.25), ("zxcvbnm", 0.75)];
    ROWS.iter()
        .enumerate()
        .find_map(|(r, (row, shift))| row.find(c).map(|i| (r as i32, i as f32 + shift)))
}

/// Whether two letters are neighbours on a QWERTY keyboard.
pub fn near(a: char, b: char) -> bool {
    match (key(a), key(b)) {
        (Some((ra, ca)), Some((rb, cb))) => {
            (ra == rb && (ca - cb).abs() == 1.0) || ((ra - rb).abs() == 1 && (ca - cb).abs() <= 0.8)
        }
        _ => false,
    }
}

/// The weighted typo distance from `a` to `b` (optimal string alignment:
/// each letter is edited once at most), or more than `limit` as soon as it
/// cannot be within it.
pub fn distance(a: &str, b: &str, limit: f32) -> f32 {
    let a: Vec<char> = a.chars().take(LONGEST).collect();
    let b: Vec<char> = b.chars().take(LONGEST).collect();
    let (n, m) = (a.len(), b.len());
    if (n.abs_diff(m) as f32) * DOUBLE > limit {
        return f32::MAX;
    }
    let gap = |s: &[char], i: usize| {
        if i > 0 && s[i] == s[i - 1] {
            DOUBLE
        } else {
            GAP
        }
    };
    // Three rolling rows: two back (for swaps), one back, and this one.
    let mut back2 = [0f32; LONGEST + 1];
    let mut back1 = [0f32; LONGEST + 1];
    let mut row = [0f32; LONGEST + 1];
    for j in 1..=m {
        back1[j] = back1[j - 1] + gap(&b, j - 1);
    }
    // A cell builds on the row before, or on the one before that through a swap.
    let mut lowest_before = 0f32;
    for i in 1..=n {
        row[0] = back1[0] + gap(&a, i - 1);
        let mut lowest = row[0];
        for j in 1..=m {
            let sub = if a[i - 1] == b[j - 1] {
                0.0
            } else if near(a[i - 1], b[j - 1]) {
                NEAR_KEY
            } else {
                OTHER_KEY
            };
            let mut best = (back1[j - 1] + sub)
                .min(back1[j] + gap(&a, i - 1))
                .min(row[j - 1] + gap(&b, j - 1));
            if i > 1
                && j > 1
                && a[i - 1] == b[j - 2]
                && a[i - 2] == b[j - 1]
                && a[i - 1] != a[i - 2]
            {
                best = best.min(back2[j - 2] + SWAP);
            }
            row[j] = best;
            lowest = lowest.min(best);
        }
        if lowest > limit && lowest_before + SWAP > limit {
            return f32::MAX;
        }
        lowest_before = lowest;
        back2 = back1;
        back1 = row;
    }
    back1[m]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_words_get_two_slips_at_most() {
        assert_eq!(budget(2), 0.0);
        assert_eq!(budget(3), 1.05);
        assert_eq!(budget(12), MOST_BUDGET);
        let calendar = Text {
            title: "Calendar",
            words: "",
            detail: "",
        };
        let ladder = Text {
            title: "Ladder",
            words: "",
            detail: "",
        };
        assert!(score("calnder", &["calnder"], &calendar).is_some());
        assert!(score("calnder", &["calnder"], &ladder).is_none());
    }

    fn find(query: &str, title: &str) -> Option<(u32, How)> {
        let q = query.to_lowercase();
        let terms: Vec<&str> = q.split_whitespace().collect();
        score(
            &q,
            &terms,
            &Text {
                title,
                words: "",
                detail: "",
            },
        )
    }

    #[test]
    fn neighbouring_keys_swaps_and_doubled_letters_cost_less() {
        assert!(near('a', 's') && near('e', 'd') && near('w', 'a') && near('n', 'm'));
        assert!(!near('a', 'd') && !near('q', 's') && !near('e', 'a') && !near('1', '2'));
        assert_eq!(distance("music", "music", 9.0), 0.0);
        assert_eq!(distance("musci", "music", 9.0), SWAP);
        assert_eq!(distance("setings", "settings", 9.0), DOUBLE);
        assert_eq!(distance("mudic", "music", 9.0), NEAR_KEY);
        assert_eq!(distance("mupic", "music", 9.0), OTHER_KEY);
        assert_eq!(distance("calnder", "calendar", 9.0), GAP + OTHER_KEY);
        assert_eq!(
            distance("music", "garden", 1.0),
            f32::MAX,
            "gives up past the limit"
        );
    }

    #[test]
    fn typos_find_what_was_meant_and_rank_under_exact_words() {
        for (typed, title) in [
            ("calnder", "Calendar"),
            ("setings", "Settings"),
            ("musci", "Music"),
            ("drak", "Dark"),
            ("abys", "Abyss"),
            ("devcies", "Devices"),
            ("calend", "Calendar"),
            ("calnd", "Calendar"),
        ] {
            let (_, how) = find(typed, title).unwrap_or_else(|| panic!("{typed} finds {title}"));
            assert!(how <= How::Typo, "{typed}: {how:?}");
        }
        assert_eq!(find("calnder", "Calendar").unwrap().1, How::Typo);
        assert!(find("music", "Music").unwrap().0 > find("musci", "Music").unwrap().0);
        assert!(find("mus", "Music").unwrap().0 > find("musci", "Music").unwrap().0);
        // Short words are never guessed at, and far-off words are not matched.
        assert_eq!(find("xy", "Music"), None);
        assert_eq!(find("garden", "Music"), None);
        assert_eq!(find("zzzz", "Calendar"), None);
    }

    #[test]
    fn initials_letters_in_order_and_every_term_must_match() {
        assert_eq!(find("mc", "Mission Control").unwrap().1, How::Initials);
        assert_eq!(find("stngs", "Settings").unwrap().1, How::Letters);
        assert_eq!(find("sound full", "Sound: Full").unwrap().1, How::Exact);
        assert_eq!(find("sound fulll", "Sound: Full").unwrap().1, How::Typo);
        assert_eq!(find("sound garden", "Sound: Full"), None);
        // The title starting with the query still beats a word inside it.
        assert!(find("mode", "Mode").unwrap().0 > find("mode", "Motion mode").unwrap().0);
    }

    #[test]
    fn details_match_only_as_written() {
        let text = Text {
            title: "One",
            words: "look.mode",
            detail: "album/one.mp3",
        };
        assert_eq!(score("album", &["album"], &text).unwrap().1, How::Inside);
        assert_eq!(score("albun", &["albun"], &text), None);
        assert_eq!(score("mode", &["mode"], &text).unwrap().1, How::Exact);
        assert_eq!(score("mdoe", &["mdoe"], &text).unwrap().1, How::Typo);
    }
}
