//! Local preview helpers for attachments.

const MAX_PREVIEW_CHARS: usize = 12_000;
const MAX_PREVIEW_BYTES: usize = 64 * 1024;

/// Returns a lower-case file extension (without the dot).
pub fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_image(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"
    )
}

/// Returns a text preview for plain-text attachment types, or `None` when the
/// file is binary, too unusual, or not valid UTF-8.
pub fn text_preview(name: &str, bytes: &[u8]) -> Option<String> {
    let ext = extension(name);
    let text_like = matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "markdown"
            | "csv"
            | "tsv"
            | "json"
            | "xml"
            | "log"
            | "ini"
            | "cfg"
            | "conf"
            | "yaml"
            | "yml"
            | "toml"
            | "rs"
            | "py"
            | "js"
            | "ts"
            | "html"
            | "htm"
            | "css"
            | "sql"
            | "sh"
            | "ps1"
            | "bat"
            | "tex"
            | "rst"
            | "env"
            | "properties"
    );
    if !text_like || bytes.is_empty() || bytes.len() > MAX_PREVIEW_BYTES * 32 {
        return None;
    }
    let slice = &bytes[..bytes.len().min(MAX_PREVIEW_BYTES)];
    // Do not preview truncated multi-byte sequences as replacement characters.
    let valid = match std::str::from_utf8(slice) {
        Ok(text) => Some(text),
        Err(error) if error.error_len().is_none() && bytes.len() > MAX_PREVIEW_BYTES => {
            std::str::from_utf8(&slice[..error.valid_up_to()]).ok()
        }
        Err(_) => None,
    }?;
    if valid.contains('\0') {
        return None;
    }
    let mut out: String = valid.chars().take(MAX_PREVIEW_CHARS).collect();
    if valid.chars().count() > MAX_PREVIEW_CHARS {
        out.push_str("\n…");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_previews_are_bounded_and_reject_binary() {
        assert_eq!(
            text_preview("a.txt", b"bonjour").as_deref(),
            Some("bonjour")
        );
        assert!(text_preview("a.txt", &[0xff, 0xfe]).is_none());
        assert!(text_preview("a.txt", b"a\0b").is_none());
        assert!(text_preview("a.png", b"text").is_none());
        assert!(is_image("photo.JPG"));
        assert!(!is_image("note.txt"));
        let long = "a".repeat(MAX_PREVIEW_CHARS + 20);
        assert!(
            text_preview("long.log", long.as_bytes())
                .unwrap()
                .ends_with('…')
        );
    }
}
