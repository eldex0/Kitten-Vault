//! Offline hint list of domains known for public data breaches.
//! This is informational only and never contacts the network.

const BREACH_SITES: &str = include_str!("../assets/breach-sites.txt");

fn matches_domain(haystack: &str, domain: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(found) = haystack[start..].find(domain) {
        let index = start + found;
        let before_ok = index == 0 || !is_domain_char(bytes[index - 1]);
        let after = index + domain.len();
        let after_ok = after >= bytes.len() || !is_domain_char(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = index + 1;
    }
    false
}

fn is_domain_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// Returns the matching domain from the offline list, if any.
pub fn known_breach(site: &str, url: &str) -> Option<&'static str> {
    let haystack = format!("{} {}", site.to_lowercase(), url.to_lowercase());
    BREACH_SITES
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .find(|domain| matches_domain(&haystack, domain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_known_domains_on_token_boundaries() {
        assert_eq!(
            known_breach("LinkedIn", "https://www.linkedin.com/in/x"),
            Some("linkedin.com")
        );
        assert_eq!(known_breach("Dropbox", "dropbox.com"), Some("dropbox.com"));
        // "x.com" must not match inside another domain such as "box.com".
        assert_eq!(known_breach("Box", "https://box.com"), None);
        assert_eq!(known_breach("Exemple", "https://exemple.fr"), None);
    }
}
