use std::{borrow::Cow, collections::HashSet, sync::LazyLock};

use ring::digest::{SHA256, digest};
use zeroize::Zeroizing;

use crate::{VaultError, crypto};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wordlist {
    English,
    French,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WordCase {
    Lower,
    Upper,
    Capitalize,
    Mixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassphraseOptions {
    pub words: usize,
    pub language: Wordlist,
    pub separator: String,
    pub case: WordCase,
    pub exclude_ambiguous: bool,
}

impl Default for PassphraseOptions {
    fn default() -> Self {
        Self {
            words: 6,
            language: Wordlist::French,
            separator: "-".into(),
            case: WordCase::Lower,
            exclude_ambiguous: false,
        }
    }
}

/// Characters easily confused when read or typed by hand.
pub const AMBIGUOUS: &str = "Il1|O0o";

fn apply_case(word: &str, case: WordCase) -> String {
    match case {
        WordCase::Lower => word.to_lowercase(),
        WordCase::Upper => word.to_uppercase(),
        WordCase::Capitalize => {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
        WordCase::Mixed => match crypto::uniform_below(2) {
            Ok(0) => word.to_uppercase(),
            _ => word.to_lowercase(),
        },
    }
}

/// Generates a passphrase with configurable separator, letter case and
/// optional removal of visually ambiguous words.
pub fn generate_passphrase_with(options: &PassphraseOptions) -> Result<String, VaultError> {
    if !(3..=12).contains(&options.words) {
        return Err(VaultError::InvalidGenerator);
    }
    if options.separator.chars().count() > 3
        || options
            .separator
            .chars()
            .any(|c| c.is_control() || c.is_alphanumeric())
    {
        return Err(VaultError::InvalidGenerator);
    }
    let list = match options.language {
        Wordlist::English => &*ENGLISH,
        Wordlist::French => &*FRENCH,
    };
    let list = list.as_ref().ok_or(VaultError::InvalidGenerator)?;
    let pool: Vec<&str> = list
        .iter()
        .copied()
        .filter(|word| {
            !options.exclude_ambiguous
                || !word
                    .chars()
                    .any(|c| AMBIGUOUS.contains(c) || c.is_ascii_digit())
        })
        .collect();
    if pool.len() < 2 {
        return Err(VaultError::InvalidGenerator);
    }
    let mut password = Zeroizing::new(String::new());
    for index in 0..options.words {
        let word = apply_case(
            pool[crypto::uniform_below(pool.len() as u32)? as usize],
            options.case,
        );
        if index != 0 {
            password.push_str(&options.separator);
        }
        password.push_str(&word);
    }
    Ok(std::mem::take(&mut *password))
}

/// Builds an easy-to-pronounce password alternating consonants and vowels.
pub fn generate_pronounceable(length: usize) -> Result<String, VaultError> {
    if !(8..=128).contains(&length) {
        return Err(VaultError::InvalidGenerator);
    }
    const CONSONANTS: &[u8] = b"bcdfghjkmnpqrstvwxz";
    const VOWELS: &[u8] = b"aeiouy";
    let mut password = Zeroizing::new(String::new());
    for index in 0..length {
        let pool = if index % 2 == 0 { CONSONANTS } else { VOWELS };
        let byte = pool[crypto::uniform_below(pool.len() as u32)? as usize];
        if index % 4 == 0 && index > 0 && crypto::uniform_below(4)? == 0 {
            password.push('-');
        }
        password.push(byte as char);
    }
    Ok(std::mem::take(&mut *password))
}

/// Generates a password from an arbitrary user charset (deduplicated).
pub fn generate_from_charset(length: usize, charset: &str) -> Result<String, VaultError> {
    if !(4..=256).contains(&length) {
        return Err(VaultError::InvalidGenerator);
    }
    let mut seen = HashSet::new();
    let pool: Vec<char> = charset
        .chars()
        .filter(|c| !c.is_control() && seen.insert(*c))
        .collect();
    if pool.len() < 2 || pool.len() > 512 {
        return Err(VaultError::InvalidGenerator);
    }
    let mut password = Zeroizing::new(String::new());
    for _ in 0..length {
        password.push(pool[crypto::uniform_below(pool.len() as u32)? as usize]);
    }
    Ok(std::mem::take(&mut *password))
}

static ENGLISH: LazyLock<Option<Vec<&'static str>>> = LazyLock::new(|| {
    load(
        include_str!("../assets/eff_large_wordlist.txt"),
        "addd35536511597a02fa0a9ff1e5284677b8883b83e986e43f15a3db996b903e",
        Wordlist::English,
    )
});
static FRENCH: LazyLock<Option<Vec<&'static str>>> = LazyLock::new(|| {
    load(
        include_str!("../assets/diceware-fr-5-jets.txt"),
        "49ef76a9379fed2781db30d08c1bd2ed3ccec9b13d372f183c42b2e97a95bd8b",
        Wordlist::French,
    )
});

fn load(raw: &'static str, sha: &str, language: Wordlist) -> Option<Vec<&'static str>> {
    let normalized = if raw.contains("\r\n") {
        Cow::Owned(raw.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(raw)
    };
    if hex::encode(digest(&SHA256, normalized.as_bytes()).as_ref()) != sha {
        return None;
    }
    let mut seen = HashSet::new();
    let words: Vec<_> = raw
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            fields.next()?;
            let word = fields.next()?;
            if language == Wordlist::French
                && (fields.next().is_some()
                    || !word.chars().all(char::is_alphabetic)
                    || word.chars().count() < 3)
            {
                return None;
            }
            seen.insert(word).then_some(word)
        })
        .collect();
    (words.len()
        == if language == Wordlist::English {
            7776
        } else {
            6734
        })
    .then_some(words)
}

pub(crate) fn wordlist_words(language: Wordlist) -> Option<&'static [&'static str]> {
    let list = match language {
        Wordlist::English => &*ENGLISH,
        Wordlist::French => &*FRENCH,
    };
    list.as_deref()
}

pub fn generate_passphrase(word_count: usize, language: Wordlist) -> Result<String, VaultError> {
    if !(3..=12).contains(&word_count) {
        return Err(VaultError::InvalidGenerator);
    }
    let list = match language {
        Wordlist::English => &*ENGLISH,
        Wordlist::French => &*FRENCH,
    };
    let list = list.as_ref().ok_or(VaultError::InvalidGenerator)?;
    let mut password = Zeroizing::new(String::new());
    for index in 0..word_count {
        let word = list[crypto::uniform_below(list.len() as u32)? as usize];
        if index != 0 {
            password.push('-');
        }
        password.push_str(word);
    }
    Ok(std::mem::take(&mut *password))
}

/// Estimated entropy of a passphrase in bits (one word = log2(list size)).
pub fn passphrase_entropy(word_count: usize, language: Wordlist) -> f64 {
    let size = match language {
        Wordlist::English => 7776.0_f64,
        Wordlist::French => 6734.0_f64,
    };
    word_count as f64 * size.log2()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passphrase_length_is_bounded_between_three_and_twelve_words() {
        for count in [3, 12] {
            let phrase = generate_passphrase(count, Wordlist::French).unwrap();
            assert_eq!(phrase.split('-').count(), count);
        }
        for bad in [0, 2, 13, 20] {
            assert!(matches!(
                generate_passphrase(bad, Wordlist::English),
                Err(VaultError::InvalidGenerator)
            ));
        }
    }
}
