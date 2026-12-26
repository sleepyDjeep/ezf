//! Title matching for metadata lookup.
//!
//! `normalize` folds case, punctuation, `&`, articles, contractions, camelCase
//! splits, and Roman numerals. `score` compares two titles from 0.0 to 1.0
//! using word overlap and character bigrams.

use std::collections::{HashMap, HashSet};

/// Minimum score to accept an IGDB search result as the match.
pub const MATCH_THRESHOLD: f64 = 0.5;

/// Split a Roman numeral suffix from an all-caps token:
/// "GTAIV" -> "GTA IV".
fn split_roman_suffixes(s: &str) -> String {
    s.split_whitespace()
        .map(|word| {
            let upper = word.to_uppercase();
            if word.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && word.len() >= 4
            {
                for suffix in ["VIII", "VII", "III", "IV", "VI", "II", "IX"] {
                    if upper.ends_with(suffix) && upper.len() >= suffix.len() + 2 {
                        let cut = upper.len() - suffix.len();
                        return format!("{} {}", &upper[..cut], &upper[cut..]);
                    }
                }
            }
            word.to_string()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Fold common Latin accents to plain ASCII so "Mörker" matches "Morker".
fn fold_char(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
        'æ' => "ae",
        'ç' => "c",
        'è' | 'é' | 'ê' | 'ë' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
        'œ' => "oe",
        'ß' => "ss",
        'ù' | 'ú' | 'û' | 'ü' => "u",
        'ý' | 'ÿ' => "y",
        _ => return None,
    })
}

/// Split camelCase, acronym boundaries, and letter/digit boundaries.
/// Examples: "TheForest" -> "The Forest", "SWZeroCompany" -> "SW Zero Company",
/// "XCom2" -> "X Com 2", "60Parsecs" -> "60 Parsecs".
fn split_camel_digits(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).and_then(|j| chars.get(j)).copied();
        let next = chars.get(i + 1).copied();
        let boundary = match prev {
            Some(p) => {
                (p.is_lowercase() && c.is_uppercase())
                    || (p.is_uppercase()
                        && c.is_uppercase()
                        && next.map(|n| n.is_lowercase()).unwrap_or(false))
                    || (p.is_alphabetic() && c.is_numeric())
                    || (p.is_numeric() && c.is_alphabetic())
            }
            None => false,
        };
        if boundary && !out.ends_with(' ') {
            out.push(' ');
        }
        out.push(*c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Insert spaces only where letters meet digits:
/// "XCom2" -> "XCom 2", "60Parsecs" -> "60 Parsecs", "crocotile3d" -> "crocotile 3d".
fn split_digit_boundaries(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).and_then(|j| chars.get(j)).copied();
        if let Some(p) = prev {
            if (p.is_alphabetic() && c.is_numeric()) || (p.is_numeric() && c.is_alphabetic()) {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
        }
        out.push(*c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Common English contractions after apostrophes are removed: "im" -> "i am".
fn contraction_words(word: &str) -> Option<&'static [&'static str]> {
    Some(match word {
        "im" => &["i", "am"],
        "ive" => &["i", "have"],
        "isnt" => &["is", "not"],
        "arent" => &["are", "not"],
        "wasnt" => &["was", "not"],
        "werent" => &["were", "not"],
        "dont" => &["do", "not"],
        "doesnt" => &["does", "not"],
        "didnt" => &["did", "not"],
        "cant" => &["can", "not"],
        "wont" => &["will", "not"],
        "couldnt" => &["could", "not"],
        "shouldnt" => &["should", "not"],
        "wouldnt" => &["would", "not"],
        "hasnt" => &["has", "not"],
        "havent" => &["have", "not"],
        "hadnt" => &["had", "not"],
        _ => return None,
    })
}

/// Turn split contraction words into the usual apostrophe form for search
/// queries: "No Im Not A Human" -> "No I'm Not A Human".
fn display_contractions(s: &str) -> String {
    s.split_whitespace()
        .map(|w| match w.to_lowercase().as_str() {
            "im" => "I'm",
            "ive" => "I've",
            "isnt" => "isn't",
            "arent" => "aren't",
            "wasnt" => "wasn't",
            "werent" => "weren't",
            "dont" => "don't",
            "doesnt" => "doesn't",
            "didnt" => "didn't",
            "cant" => "can't",
            "wont" => "won't",
            "couldnt" => "couldn't",
            "shouldnt" => "shouldn't",
            "wouldnt" => "wouldn't",
            "hasnt" => "hasn't",
            "havent" => "haven't",
            "hadnt" => "hadn't",
            _ => w,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Map common multi-letter Roman numerals to digits so "Assassin's Creed IV"
/// and "Assassin's Creed 4" compare as equal. Single letters are left alone
/// ("X" in "XCOM", "I" in "I Am").
fn roman_to_number(word: &str) -> Option<u32> {
    Some(match word {
        "ii" => 2,
        "iii" => 3,
        "iv" => 4,
        "vi" => 6,
        "vii" => 7,
        "viii" => 8,
        "ix" => 9,
        "xi" => 11,
        "xii" => 12,
        "xiii" => 13,
        "xiv" => 14,
        "xv" => 15,
        "xvi" => 16,
        "xvii" => 17,
        "xviii" => 18,
        "xix" => 19,
        "xx" => 20,
        _ => return None,
    })
}

/// Expand the shorthand "GOTY" to "Game of the Year Edition" for search.
fn expand_goty(s: &str) -> Option<String> {
    let tokens: Vec<&str> = s.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut changed = false;
    for (i, token) in tokens.iter().enumerate() {
        let clean: String = token
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        if clean == "goty" {
            out.extend(
                ["Game", "of", "the", "Year"]
                    .iter()
                    .map(|w| w.to_string()),
            );
            let next_edition = tokens
                .get(i + 1)
                .map(|n| {
                    n.to_lowercase()
                        .trim_matches(|c: char| !c.is_alphanumeric())
                        .starts_with("edition")
                })
                .unwrap_or(false);
            if !next_edition {
                out.push("Edition".to_string());
            }
            changed = true;
        } else {
            out.push((*token).to_string());
        }
    }
    changed.then(|| out.join(" "))
}

/// Normalize a title for matching: split camelCase/digits, lowercase,
/// `&` -> `and`, remove apostrophes, expand contractions and `GOTY`, map
/// Roman numerals to digits, punctuation to spaces, drop articles
/// (`the`, `a`, `an`), collapse spaces.
pub fn normalize(title: &str) -> String {
    normalize_impl(title, true)
}

/// Like `normalize`, but keeps camelCase words together (used to compare an
/// exe abbreviation like "Mech3" with the folder word "MechWarrior 3").
fn normalize_plain(title: &str) -> String {
    normalize_impl(title, false)
}

fn normalize_impl(title: &str, split_words: bool) -> String {
    let prepared = if split_words {
        split_camel_digits(&split_roman_suffixes(title))
    } else {
        split_roman_suffixes(title)
    };
    let lower = prepared.to_lowercase().replace('&', " and ");
    let mut cleaned = String::new();
    for c in lower.chars() {
        if c == '\'' || c == '’' {
            continue;
        }
        if let Some(folded) = fold_char(c) {
            cleaned.push_str(folded);
        } else if c.is_alphanumeric() {
            cleaned.push(c);
        } else {
            cleaned.push(' ');
        }
    }
    let mut expanded: Vec<String> = Vec::new();
    for word in cleaned.split_whitespace() {
        if let Some(parts) = contraction_words(word) {
            expanded.extend(parts.iter().map(|s| s.to_string()));
        } else if word == "goty" {
            expanded.extend(
                ["game", "of", "the", "year", "edition"]
                    .iter()
                    .map(|s| s.to_string()),
            );
        } else if let Some(number) = roman_to_number(word) {
            expanded.push(number.to_string());
        } else {
            expanded.push(word.to_string());
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < expanded.len() {
        let w = expanded[i].as_str();
        // Build/platform suffixes: "DX12" splits to "dx 12".
        if w == "dx"
            && expanded
                .get(i + 1)
                .map(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false)
        {
            i += 2;
            continue;
        }
        i += 1;
        if is_platform_word(w) || matches!(w, "the" | "a" | "an") {
            continue;
        }
        out.push(w.to_string());
    }
    out.join(" ")
}

/// Platform/build words that can sit at the end of a loose exe title
/// ("CivilizationVI DX12", "game.x64").
fn is_platform_word(w: &str) -> bool {
    matches!(
        w,
        "dx9" | "dx10" | "dx11" | "dx12" | "vulkan" | "x64" | "x86" | "win64" | "win32"
            | "shipping"
    )
}

/// Drop platform/build suffixes from a title before searching IGDB.
pub fn clean_title(title: &str) -> String {
    let kept: Vec<&str> = title
        .split_whitespace()
        .filter(|word| {
            let low: String = word
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_lowercase();
            !is_platform_word(&low)
        })
        .collect();
    if kept.is_empty() {
        title.trim().to_string()
    } else {
        kept.join(" ")
    }
}

/// Alternative IGDB names sometimes include an exe file name
/// ("QZSim.exe", "FalloutLauncher.exe"). Drop the file extension.
pub fn clean_alt_name(name: &str) -> String {
    let mut s = name.trim();
    for ext in [".exe", ".bat", ".cmd", ".lnk"] {
        if s.len() < ext.len() {
            continue;
        }
        // `get` returns None when the cut is inside a non-ASCII character.
        if let Some(tail) = s.get(s.len() - ext.len()..) {
            if tail.eq_ignore_ascii_case(ext) {
                s = s[..s.len() - ext.len()].trim();
            }
        }
    }
    s.to_string()
}

/// Placeholder exe titles that say nothing about the game ("Game",
/// "Launcher", "Client"). For these the folder names are the only clue.
pub fn is_generic_title(title: &str) -> bool {
    matches!(
        normalize(title).as_str(),
        "game" | "launcher" | "start" | "client" | "play" | "main" | "run" | "app"
    )
}

/// Remove version suffixes from a folder name: "the.forest.v2025.10.03" ->
/// "the.forest", "slime.rancher.2.v1.3.0" -> "slime.rancher.2".
fn strip_version_suffix(name: &str) -> &str {
    let lower = name.to_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if (bytes[i] == b'.' || bytes[i] == b' ' || bytes[i] == b'_')
            && bytes[i + 1] == b'v'
            && bytes[i + 2].is_ascii_digit()
        {
            return &name[..i];
        }
        i += 1;
    }
    name
}

const GENERIC_DIRS: &[&str] = &[
    "games",
    "gog",
    "gog games",
    "steamfiles",
    "steamapps",
    "common",
    "steam",
    "epic games",
    "binaries",
    "win64",
    "win32",
    "bin",
    "x64",
    "resources",
    "base",
    "data",
    "public_tools",
    "tools",
    "engine",
    "redist",
    "redistributables",
    "_commonredist",
    "launcher",
];

/// Folder names from a game's install path that can be used as extra search
/// titles. Useful when an exe name is a codename ("AC4BFSP", "SWZeroCompany")
/// or an internal build name ("anubis Shipping Steam x64").
pub fn match_aliases(install_dir: &str) -> Vec<String> {
    let dir = install_dir.trim();
    if dir.is_empty() {
        return Vec::new();
    }
    let lower = dir.to_lowercase().replace('/', "\\");
    // Tool and redistributable folders are not the game itself.
    if lower.contains("\\public_tools\\") || lower.ends_with("\\public_tools") {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for part in dir.split(['\\', '/']).rev() {
        let part = part.trim();
        if part.is_empty() || part.ends_with(':') {
            continue;
        }
        let low = part.to_lowercase();
        if GENERIC_DIRS.contains(&low.as_str())
            || low.starts_with("win64")
            || low.starts_with("win32")
        {
            continue;
        }
        let cleaned = strip_version_suffix(part)
            .replace(['.', '_'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let cleaned = cleaned
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
            .to_string();
        // "diablo ii resurrected launcher" -> "diablo ii resurrected".
        let mut words: Vec<&str> = cleaned.split_whitespace().collect();
        while words.len() > 1
            && matches!(
                words.last().map(|w| w.to_lowercase()).as_deref(),
                Some("launcher" | "client" | "setup" | "installer")
            )
        {
            words.pop();
        }
        let cleaned = words.join(" ");
        if cleaned.chars().count() < 2 {
            continue;
        }
        if cleaned.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if !out.iter().any(|a: &String| a.to_lowercase() == cleaned.to_lowercase()) {
            out.push(cleaned);
        }
        if out.len() >= 4 {
            break;
        }
    }
    out
}

/// Search queries to try, best first. The original title always comes first;
/// later forms only run when the earlier searches did not produce a strong
/// match.
pub fn search_queries(title: &str, aliases: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |query: &str| {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        let key = query.to_lowercase();
        if seen.insert(key) {
            out.push(query.to_string());
        }
    };

    let cleaned = clean_title(title.trim());
    let title: &str = if cleaned.is_empty() { title.trim() } else { &cleaned };
    push(title);
    let spaced = split_camel_digits(title);
    push(&display_contractions(&spaced));
    push(&display_contractions(&split_digit_boundaries(title)));
    if let Some(query) = expand_goty(title) {
        push(&query);
    }
    if let Some(query) = expand_goty(&display_contractions(&spaced)) {
        push(&query);
    }
    for sep in [":", " - ", " – ", " — "] {
        if let Some((main, _)) = title.split_once(sep) {
            push(main);
        }
    }
    if let Some(separator) = title.find(" - ") {
        push(&title[..separator]);
    }
    // Full title with digits removed ("Dark Sun 2: Wake of the Ravager" ->
    // "Dark Sun Wake of the Ravager").
    let no_numbers = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .filter(|word| !word.chars().all(|c| c.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join(" ");
    push(&no_numbers);
    for alias in aliases {
        push(alias);
        let spaced = split_camel_digits(alias);
        push(&display_contractions(&spaced));
        if let Some(query) = expand_goty(&spaced) {
            push(&query);
        }
    }
    out
}

/// Compact lowercase form for abbreviation checks.
fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// First letters of the words. Digit words keep all their digits so
/// "Diablo II Resurrected" gives "d2r".
fn initials(tokens: &[&str]) -> String {
    let mut out = String::new();
    for t in tokens {
        if t.is_empty() {
            continue;
        }
        if t.chars().all(|c| c.is_ascii_digit()) {
            out.push_str(t);
        } else if let Some(c) = t.chars().next() {
            out.push(c);
        }
    }
    out
}

/// True when `token` names `word`: same word, a word prefix of 3+ letters
/// ("mech" -> "mechwarrior"), or a consonant-style abbreviation
/// ("mw" -> "mechwarrior", "st" -> "starship", "hr" -> "hard").
fn consonant_abbrev(token: &str, word: &str) -> bool {
    if token == word {
        return true;
    }
    if token.chars().count() >= 3 && word.starts_with(token) {
        return true;
    }
    if token.chars().count() < 2
        || token.chars().count() > word.chars().count()
        || !token.chars().all(|c| c.is_ascii_alphabetic())
    {
        return false;
    }
    let mut tc = token.chars();
    let Some(first) = tc.next() else {
        return false;
    };
    let mut wc = word.chars();
    if wc.next() != Some(first) {
        return false;
    }
    let consonants: Vec<char> = wc
        .filter(|c| !matches!(c, 'a' | 'e' | 'i' | 'o' | 'u'))
        .collect();
    let mut pos = 0;
    for ch in tc {
        match consonants[pos..].iter().position(|c| *c == ch) {
            Some(found) => pos += found + 1,
            None => return false,
        }
    }
    true
}

/// Words that may follow the main title in a folder name ("hard reset redux").
const VARIANT_WORDS: &[&str] = &[
    "redux",
    "remastered",
    "remake",
    "edition",
    "definitive",
    "classic",
    "complete",
    "goty",
    "deluxe",
    "hd",
    "enhanced",
    "reloaded",
];

/// True when the title words can be matched against the alias words from the
/// start: equal words, prefixes ("mech" -> "mechwarrior"), or word initials
/// ("sw" -> "star wars", "gta" -> "grand theft auto").
fn tokens_match_alias(title_tokens: &[&str], alias_tokens: &[&str]) -> bool {
    fn rec(title: &[&str], ti: usize, alias: &[&str], ai: usize) -> bool {
        if ti == title.len() {
            return ai == alias.len() || alias[ai..].iter().all(|w| VARIANT_WORDS.contains(w));
        }
        if ai >= alias.len() {
            return false;
        }
        let t = title[ti];
        if consonant_abbrev(t, alias[ai]) && rec(title, ti + 1, alias, ai + 1) {
            return true;
        }
        let mut abbreviated = String::new();
        for (offset, word) in alias[ai..].iter().enumerate() {
            if !word.is_empty() {
                if word.chars().all(|c| c.is_ascii_digit()) {
                    abbreviated.push_str(word);
                } else if let Some(first) = word.chars().next() {
                    abbreviated.push(first);
                }
            }
            if abbreviated == t && rec(title, ti + 1, alias, ai + offset + 1) {
                return true;
            }
            if !t.starts_with(&abbreviated) || abbreviated.chars().count() >= t.chars().count() {
                break;
            }
        }
        false
    }
    // Brand prefixes can be left out ("GRAW2" for "Tom Clancy's Ghost
    // Recon Advanced Warfighter 2"), but no unrelated trailing words may be
    // left over.
    (0..=alias_tokens.len()).any(|start| rec(title_tokens, 0, alias_tokens, start))
}

/// A folder alias may only help when it is related to the exe title: the same
/// words, a word prefix, or an abbreviation such as "SWZeroCompany" for
/// "Star Wars Zero Company" or "AC4BFSP" for "Assassin's Creed 4 Black Flag".
/// This stops tools like "elementviewer" or "DOS4GW" from taking the game
/// metadata of the folder they sit in.
pub fn alias_is_plausible(title: &str, alias: &str) -> bool {
    let t = normalize(title);
    let a = normalize_plain(alias);
    if t.is_empty() || a.is_empty() {
        return false;
    }
    let tc = compact(&t);
    let ac = compact(&a);
    if tc == ac {
        return true;
    }
    let mut title_tokens: Vec<&str> = t.split(' ').collect();
    let alias_tokens: Vec<&str> = a.split(' ').collect();
    // "STGame" is the game "ST" in a wrapper exe.
    if title_tokens.len() > 1 && title_tokens.last() == Some(&"game") {
        title_tokens.pop();
    }
    // A folder name that contains the game title word is a real title:
    // "Riddick" in "the chronicles of riddick - escape from butcher bay",
    // "DARK" in "1 dark forces". Short words need a longer folder name.
    let n = title_tokens.len();
    if n >= 1
        && alias_tokens.len() > n
        && alias_tokens.windows(n).any(|w| w == title_tokens.as_slice())
    {
        if alias_tokens.len() >= n + 3 {
            return true;
        }
        if n == 1 && title_tokens[0].chars().count() <= 5 {
            return true;
        }
    }
    let alias_initials = initials(&alias_tokens);
    if tc == alias_initials {
        return true;
    }
    if alias_initials.chars().count() >= 3 && tc.starts_with(&alias_initials) {
        return true;
    }
    if tc.chars().count() >= 5 && ac.starts_with(&tc) {
        return true;
    }
    if ac.chars().count() >= 5 && tc.starts_with(&ac) {
        return true;
    }
    tokens_match_alias(&title_tokens, &alias_tokens)
}

/// Build/internal exe names such as "anubis Shipping Steam x64" may use the
/// game folder name as their title.
pub fn is_build_name(title: &str) -> bool {
    let normalized = normalize(title);
    normalized
        .split(' ')
        .any(|word| matches!(word, "shipping" | "steam" | "debug" | "release"))
}

fn bigrams(s: &str) -> HashMap<(char, char), usize> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = HashMap::new();
    for pair in chars.windows(2) {
        *out.entry((pair[0], pair[1])).or_insert(0) += 1;
    }
    out
}

/// Dice coefficient on character bigrams of two strings (spaces removed).
/// Multiset based, so "portal" vs "portal2" keeps most of the overlap.
fn bigram_dice(a: &str, b: &str) -> f64 {
    let a: String = a.chars().filter(|c| !c.is_whitespace()).collect();
    let b: String = b.chars().filter(|c| !c.is_whitespace()).collect();
    let ba = bigrams(&a);
    let bb = bigrams(&b);
    let total: usize = ba.values().sum::<usize>() + bb.values().sum::<usize>();
    if total == 0 {
        return 0.0;
    }
    let mut shared = 0usize;
    for (pair, count) in &ba {
        if let Some(other) = bb.get(pair) {
            shared += (*count).min(*other);
        }
    }
    2.0 * shared as f64 / total as f64
}

/// Score a candidate title against the wanted title, 0.0 to 1.0.
///
/// Equal normalized titles score 1.0. Titles equal once spaces are removed
/// ("XCom2" vs "XCOM 2") score 0.95. Otherwise word overlap and character
/// bigrams are blended. A title that adds words to the other ("Control" vs
/// "Control Ultimate Edition") keeps a modest base score. Different numbers
/// ("Portal" vs "Portal 2") are not treated as equal.
pub fn score(wanted: &str, candidate: &str) -> f64 {
    let a = normalize(wanted);
    let b = normalize(candidate);
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let compact_a: String = a.chars().filter(|c| !c.is_whitespace()).collect();
    let compact_b: String = b.chars().filter(|c| !c.is_whitespace()).collect();
    if compact_a == compact_b {
        return 0.95;
    }
    let tokens_a: Vec<&str> = a.split(' ').collect();
    let tokens_b: Vec<&str> = b.split(' ').collect();
    let set_a: HashSet<&str> = tokens_a.iter().copied().collect();
    let set_b: HashSet<&str> = tokens_b.iter().copied().collect();
    let shared = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();
    let jaccard = shared as f64 / union as f64;
    let dice = bigram_dice(&a, &b);
    let mut s = 0.5 * jaccard + 0.5 * dice;

    // The title words are the trailing part of the candidate title. Extra
    // leading words are a franchise prefix ("Vice City" in "Grand Theft
    // Auto: Vice City", "mercenaries" in "MechWarrior 4: Mercenaries",
    // "blackknight" in "MechWarrior 4: Black Knight").
    let n = tokens_a.len();
    let trailing_eq = !tokens_a.is_empty()
        && n < tokens_b.len()
        && tokens_b[tokens_b.len() - n..] == *tokens_a;
    let trailing_glued = n == 1
        && tokens_b.len() >= 2
        && (1..tokens_b.len()).any(|k| tokens_b[k..].concat() == compact_a);
    if trailing_eq || trailing_glued {
        s = s.max(if trailing_eq { 0.75 + 0.1 * jaccard } else { 0.8 });
    } else if has_conflicting_number(&set_a, &set_b) {
        // "Portal" vs "Portal 2": a different sequel number lowers the score
        // so the plain title is not taken as the same game.
        s *= 0.7;
    } else if tokens_b.len() < tokens_a.len() && set_b.is_subset(&set_a) {
        // IGDB title is shorter than the game title ("Encased" for "Encased:
        // A Sci-Fi Post-Apocalyptic RPG"). Allow it only when it is the prefix
        // of the title words.
        if tokens_a.starts_with(&tokens_b) {
            s = s.max(0.55 + 0.2 * jaccard);
        }
    } else if tokens_a.len() < tokens_b.len() && set_a.is_subset(&set_b) {
        // IGDB title adds words. Allow only edition/collection suffixes
        // ("Control" vs "Control Ultimate Edition"); reject unrelated extra
        // words ("Pool of Radiance" vs "Pool of Radiance: Ruins of Myth
        // Drannor", "Vice City" vs "Vice City Race").
        let extras: Vec<&str> = tokens_b
            .iter()
            .copied()
            .filter(|token| !set_a.contains(token))
            .collect();
        let edition_words = [
            "edition",
            "ultimate",
            "complete",
            "deluxe",
            "definitive",
            "enhanced",
            "remaster",
            "remastered",
            "classic",
            "anthology",
            "collection",
            "goty",
            "game",
            "of",
            "year",
            "final",
            "cut",
            "gold",
            "special",
            "director",
            "directors",
            "bundle",
            "pack",
            "premium",
            "exclusive",
        ];
        if extras.iter().all(|token| edition_words.contains(token)) {
            s = s.max(0.55 + 0.2 * jaccard);
        } else {
            // The title is the trailing part of the candidate title; the
            // extra leading words are a franchise prefix ("Vice City" in
            // "Grand Theft Auto: Vice City", "Pool of Radiance" in
            // "Advanced Dungeons & Dragons: Pool of Radiance").
            let tail = &tokens_b[tokens_b.len() - tokens_a.len()..];
            if tail == tokens_a.as_slice() {
                s = s.max(0.75 + 0.1 * jaccard);
            } else {
                return s.min(0.45);
            }
        }
    }
    // Same word count with a small spelling/abbreviation difference per word
    // ("trespass" vs "Trespasser"), or an abbreviation that covers split
    // words ("MW 4 Mercs" vs "MechWarrior 4: Mercs", split to "Mech
    // Warrior 4 Mercs").
    let same_len_related = tokens_a.len() == tokens_b.len()
        && tokens_a
            .iter()
            .zip(tokens_b.iter())
            .all(|(x, y)| token_related(x, y));
    let abbrev_words = tokens_a.len() >= 2
        && tokens_a.len() < tokens_b.len()
        && tokens_match_alias(&tokens_a, &tokens_b);
    if !has_conflicting_number(&set_a, &set_b)
        && !trailing_eq
        && !trailing_glued
        && (same_len_related || abbrev_words)
    {
        s = s.max(0.85);
    }
    s.clamp(0.0, 0.999)
}

/// Word-level relation for equal-length title comparison.
fn token_related(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (short, long) = if a.chars().count() <= b.chars().count() {
        (a, b)
    } else {
        (b, a)
    };
    if short.chars().count() >= 4 && long.starts_with(short) {
        return true;
    }
    consonant_abbrev(short, long)
}

/// True when the two token sets have different numbers ("portal" vs
/// "portal 2", "left 4 dead" vs "left 4 dead 2").
fn has_conflicting_number(a: &HashSet<&str>, b: &HashSet<&str>) -> bool {
    let is_number = |t: &&str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
    let na: HashSet<&str> = a.iter().copied().filter(is_number).collect();
    let nb: HashSet<&str> = b.iter().copied().filter(is_number).collect();
    na != nb
}

/// Pick the best-scoring candidate for `wanted`. Ties keep the first one.
pub fn best_match<'a, T>(
    wanted: &str,
    candidates: &'a [T],
    name_of: impl Fn(&T) -> &str,
) -> Option<(&'a T, f64)> {
    let mut best: Option<(&T, f64)> = None;
    for candidate in candidates {
        let s = score(wanted, name_of(candidate));
        if best.map(|(_, b)| s > b).unwrap_or(true) {
            best = Some((candidate, s));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_folds_case_punctuation_and_articles() {
        assert_eq!(normalize("The Witcher 3: Wild Hunt"), "witcher 3 wild hunt");
        assert_eq!(normalize("HALF-LIFE 2"), "half life 2");
        assert_eq!(normalize("Ori & the Blind Forest"), "ori and blind forest");
        assert_eq!(normalize("  A   Game!  "), "game");
        assert_eq!(normalize("ELDEN RING™"), "elden ring");
    }

    #[test]
    fn normalize_handles_glued_words_contractions_and_roman_numerals() {
        assert_eq!(normalize("TheForest"), "forest");
        assert_eq!(normalize("XCom2"), "x com 2");
        assert_eq!(normalize("60Parsecs"), "60 parsecs");
        assert_eq!(normalize("SlimeRancher2"), "slime rancher 2");
        assert_eq!(normalize("DeeperStill"), "deeper still");
        assert_eq!(
            normalize("NoImNotAHuman"),
            normalize("No, I'm Not A Human")
        );
        assert_eq!(normalize("Assassin's Creed IV"), "assassins creed 4");
        assert_eq!(
            normalize("Deus Ex GOTY"),
            normalize("Deus Ex: Game of the Year Edition")
        );
        assert_eq!(normalize("GTAIV"), "gta 4");
        assert_eq!(normalize("Morker"), normalize("Mörker"));
    }

    #[test]
    fn exact_titles_score_one() {
        assert_eq!(score("ELDEN RING", "ELDEN RING"), 1.0);
        assert_eq!(score("Half-Life 2", "half life 2"), 1.0);
        assert_eq!(score("Ori & the Blind Forest", "Ori and the Blind Forest"), 1.0);
        assert_eq!(score("TheForest", "The Forest"), 1.0);
        assert_eq!(score("60Parsecs", "60 Parsecs!"), 1.0);
        assert_eq!(score("NoImNotAHuman", "No, I'm Not A Human"), 1.0);
        assert_eq!(
            score("Deus Ex GOTY", "Deus Ex: Game of the Year Edition"),
            1.0
        );
    }

    #[test]
    fn glued_words_still_match_when_split_differently() {
        assert!(score("XCom2", "XCOM 2") >= 0.9);
        assert!(score("SlimeRancher2", "Slime Rancher 2") >= 0.99);
        assert!(score("DeeperStill", "Deeper Still") >= 0.99);
        assert!(score("TheForest", "The Forest") > score("TheForest", "Sons of the Forest"));
        assert!(
            score(
                "assassins's creed 4 - black flag",
                "Assassin's Creed IV Black Flag"
            ) >= 0.75
        );
        let subtitle = score("Dark Sun 2: Wake of the Ravager", "Dark Sun: Wake of the Ravager");
        let wrong = score("Dark Sun 2: Wake of the Ravager", "Dark Old Sun II: Unspace");
        assert!(subtitle >= MATCH_THRESHOLD, "subtitle match: {subtitle}");
        assert!(subtitle > wrong, "subtitle {subtitle} must beat wrong candidate {wrong}");
    }

    #[test]
    fn sequels_score_lower_than_exact() {
        let exact = score("Portal 2", "Portal 2");
        let base = score("Portal 2", "Portal");
        let other = score("Portal 2", "Portal 2: The Complete Edition");
        assert_eq!(exact, 1.0);
        assert!(base < exact, "Portal vs Portal 2: {base}");
        assert!(other < exact, "edition must not beat exact: {other}");
        assert!(score("Portal 2", "Portal").lt(&0.6), "number conflict caps the score");
        assert!(score("Left 4 Dead 2", "Left 4 Dead 2") > score("Left 4 Dead 2", "Left 4 Dead"));
        assert!(score("DOOM", "DOOM") > score("DOOM", "DOOM Eternal"));
    }

    #[test]
    fn edition_suffixes_stay_above_threshold() {
        assert!(score("Control", "Control Ultimate Edition") >= MATCH_THRESHOLD);
        assert!(
            score("The Witcher 3: Wild Hunt", "The Witcher 3: Wild Hunt - Complete Edition")
                >= MATCH_THRESHOLD
        );
        assert!(score("Encased: A Sci-Fi Post-Apocalyptic RPG", "Encased") >= MATCH_THRESHOLD);
        assert!(score("Daggerfall Unity - GOG Cut", "Daggerfall Unity") >= MATCH_THRESHOLD);
        assert!(score("DyingLightGame", "Dying Light") >= MATCH_THRESHOLD);
        assert!(score("Disgaea5", "Disgaea 5 Complete") >= MATCH_THRESHOLD);
    }

    #[test]
    fn different_games_stay_below_threshold() {
        assert!(score("Control", "Portal 2") < MATCH_THRESHOLD);
        assert!(score("ELDEN RING", "Dark Souls III") < MATCH_THRESHOLD);
        assert!(score("Portal 2", "Portal 2") > score("Portal 2", "Portal Stories: Mel"));
        assert!(score("", "Portal") < MATCH_THRESHOLD);
        // Short and generic titles must not match longer unrelated titles.
        assert!(score("DARK", "Dark Ties") < MATCH_THRESHOLD);
        assert!(score("DARK", "Dark Souls II") < MATCH_THRESHOLD);
        assert!(score("Telegram", "First Telegram War") < MATCH_THRESHOLD);
        assert!(score("Telegram", "Telegram") >= 0.99);
        assert!(score("elementviewer", "Half-Life 2") < MATCH_THRESHOLD);
        assert!(score("halo", "Halo Infinite") < MATCH_THRESHOLD);
        assert!(score("Game", "Black Souls") < MATCH_THRESHOLD);
        // Extra words that are not edition words mean a different game.
        assert!(score("Pool of Radiance", "Pool of Radiance: Ruins of Myth Drannor") < MATCH_THRESHOLD);
        assert!(score("Vice City", "Vice City Race") < MATCH_THRESHOLD);
        assert!(score("Hollow Knight", "Hollow Knight: Silksong") < MATCH_THRESHOLD);
        assert!(score("ELDEN RING", "ELDEN RING NIGHTREIGN") < MATCH_THRESHOLD);
    }

    #[test]
    fn franchise_prefixes_abbreviations_and_platform_suffixes_match() {
        assert!(score("Vice City", "Grand Theft Auto: Vice City") >= 0.75);
        assert!(score("Pool of Radiance", "Advanced Dungeons & Dragons: Pool of Radiance") >= 0.75);
        assert!(score("blackknight", "MechWarrior 4: Black Knight") >= 0.75);
        assert!(score("mercenaries", "MechWarrior 4: Mercenaries") >= 0.75);
        assert!(score("trespass", "Trespasser") >= 0.8);
        assert!(score("MW 4 Mercs", "MechWarrior 4: Mercs") >= 0.8);
        assert_eq!(score("CivilizationVI DX12", "Civilization VI"), 1.0);
        assert_eq!(score("QZ Sim", "QZSim"), 1.0);
        assert!(score("Trespasser", "Jurassic Park: Trespasser") >= 0.75);
        assert_eq!(clean_title("CivilizationVI DX12"), "CivilizationVI");
        assert_eq!(clean_alt_name("QZSim.exe"), "QZSim");
        assert!(is_generic_title("Game"));
        assert!(!is_generic_title("Black Souls"));
    }

    #[test]
    fn folder_aliases_need_a_relation_to_the_exe_title() {
        assert!(alias_is_plausible("SWZeroCompany", "star wars zero company"));
        assert!(alias_is_plausible("AC4BFSP", "assassins's creed 4 - black flag"));
        assert!(alias_is_plausible("AvP", "aliens vs. predator"));
        assert!(alias_is_plausible("BTD", "better than dead"));
        assert!(alias_is_plausible("CRUMB", "crumb circuit simulator"));
        assert!(alias_is_plausible("Mech3", "MechWarrior 3"));
        assert!(alias_is_plausible("GTAIV", "grand theft auto iv"));
        assert!(alias_is_plausible("graw2", "tom clancys ghost recon - advanced warfighter 2"));
        assert!(alias_is_plausible("blackmesa publish", "black mesa"));
        assert!(alias_is_plausible("D2R", "diablo ii resurrected"));
        assert!(alias_is_plausible("MW2", "mechwarrior 2"));
        assert!(alias_is_plausible("MW4", "mechwarrior 4"));
        assert!(alias_is_plausible("STGame", "starship troopers"));
        assert!(alias_is_plausible("hr", "hard reset redux"));
        assert!(alias_is_plausible(
            "Riddick",
            "the chronicles of riddick - escape from butcher bay"
        ));
        assert!(alias_is_plausible("DARK", "1 dark forces"));

        assert!(!alias_is_plausible("elementviewer", "Half-Life 2"));
        assert!(!alias_is_plausible("DOS4GW", "NetMech"));
        assert!(!alias_is_plausible("DOS4GW", "mechwarrior 2"));
        assert!(!alias_is_plausible("DARK", "jedi knight"));
        assert!(!alias_is_plausible("Game", "Black Souls"));
        assert!(!alias_is_plausible("engine", "they're alive"));
        assert!(!alias_is_plausible("Telegram", "First Telegram War"));
        assert!(is_build_name("anubis Shipping Steam x64"));
        assert!(!is_build_name("elementviewer"));
    }

    #[test]
    fn best_match_picks_highest_and_handles_ties() {
        let names = ["Control 2", "Control", "Portal 2"];
        let best = best_match("Control", &names, |s| s).unwrap();
        assert_eq!(*best.0, "Control");
        assert_eq!(best.1, 1.0);

        let tie = ["Portal 2", "portal 2"];
        let first = best_match("Portal 2", &tie, |s| s).unwrap();
        assert_eq!(*first.0, "Portal 2");

        let empty: [&str; 0] = [];
        assert!(best_match("Anything", &empty, |s| s).is_none());
    }

    #[test]
    fn queries_cover_glued_titles_editions_and_folder_aliases() {
        let q = search_queries("TheForest", &[]);
        assert_eq!(q[0], "TheForest");
        assert!(q.contains(&"The Forest".to_string()));

        let q = search_queries("XCom2", &[]);
        assert!(q.contains(&"XCom 2".to_string()));

        let q = search_queries("NoImNotAHuman", &[]);
        assert!(q.contains(&"No I'm Not A Human".to_string()));

        let q = search_queries("Deus Ex GOTY", &[]);
        assert!(q.contains(&"Deus Ex Game of the Year Edition".to_string()));

        let q = search_queries("Daggerfall Unity - GOG Cut", &[]);
        assert!(q.contains(&"Daggerfall Unity".to_string()));

        let q = search_queries("Encased: A Sci-Fi Post-Apocalyptic RPG", &[]);
        assert!(q.contains(&"Encased".to_string()));

        let q = search_queries("Dark Sun 2: Wake of the Ravager", &[]);
        assert!(q.contains(&"Dark Sun Wake of the Ravager".to_string()));

        let q = search_queries("CivilizationVI DX12", &[]);
        assert_eq!(q[0], "CivilizationVI");
        assert!(q.contains(&"Civilization VI".to_string()));
    }

    #[test]
    fn match_aliases_reads_clean_folder_names() {
        let aliases = match_aliases(
            r"d:\games\star wars zero company\star wars zero company\swzerocmpany\binaries\win64",
        );
        assert!(aliases.iter().any(|a| a == "star wars zero company"), "{aliases:?}");
        assert!(!aliases.iter().any(|a| a == "win64"), "{aliases:?}");

        let aliases = match_aliases(r"d:\games\the.forest.v2025.10.03\the forest");
        assert!(aliases.iter().any(|a| a.eq_ignore_ascii_case("the forest")), "{aliases:?}");
        assert!(!aliases.iter().any(|a| a.contains("2025")), "{aliases:?}");

        let aliases = match_aliases(r"d:\games\sid\base\binaries\win64eos");
        assert!(aliases.iter().all(|a| a != "win64eos"), "{aliases:?}");

        let aliases = match_aliases(r"d:\games\diablo ii resurrected launcher");
        assert_eq!(aliases, vec!["diablo ii resurrected".to_string()]);

        assert!(match_aliases(r"d:\games\foo\public_tools\atlasgen").is_empty());
        assert!(match_aliases("").is_empty());
    }
}
