use std::{borrow::Cow, collections::HashSet, sync::LazyLock};

use ring::digest::{SHA256, digest};
use zeroize::Zeroizing;

use crate::{VaultError, crypto};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wordlist {
    English,
    French,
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
    if !(3..=20).contains(&word_count) {
        return Err(VaultError::InvalidGenerator);
    }
    let list = match language {
        Wordlist::English => &*ENGLISH,
        Wordlist::French => &*FRENCH,
    };
    let list = list.as_ref().ok_or(VaultError::InvalidGenerator)?;
    let count = list.len() as u32;
    let threshold = count.wrapping_neg() % count;
    let mut password = Zeroizing::new(String::new());
    for index in 0..word_count {
        let word = loop {
            let value = u32::from_ne_bytes(crypto::random()?);
            if value >= threshold {
                break list[(value % count) as usize];
            }
        };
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
