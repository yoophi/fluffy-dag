//! A document file that carries its own history: the document stays readable text, and one entry at its end
//! holds the earlier versions as base64 of brotli-compressed JSON. The format is in `docs/file-history.md`.
//!
//! shortcut: a copy per app, like `history.rs`; both move to a shared package together.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
};

/// In YAML the entry is a comment, in JSON a last key.
const COMMENT: &str = "\n# fluffy-history 1 ";
const KEY: &str = "\"fluffyHistory\"";
const VERSION: &str = "1 ";

/// The versions put into one file, before compression.
pub const MAX_PACKED: u64 = 32 * 1024 * 1024;
/// How much a file may grow past its document's own limit.
pub const MAX_ENTRY: u64 = 48 * 1024 * 1024;

/// Only the apps' own formats carry a history, so saving as `.yaml`, `.json` or `.html` leaves it out.
pub fn carries(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["fluffydag", "fluffymind", "fluffycanvas"]
                .iter()
                .any(|own| extension.eq_ignore_ascii_case(own))
        })
}

pub fn pack(versions: &impl Serialize) -> Result<String, String> {
    let json = serde_json::to_vec(versions).map_err(|error| error.to_string())?;
    let mut packed = Vec::new();
    // level 9 with the largest window finds an image again that every version repeats; level 5 stores it each time
    let mut writer = brotli::CompressorWriter::new(&mut packed, 64 * 1024, 9, 24);
    writer.write_all(&json).map_err(|error| error.to_string())?;
    drop(writer);
    Ok(STANDARD.encode(packed))
}

pub fn unpack<T: DeserializeOwned>(packed: &str) -> Result<T, String> {
    let bytes = STANDARD.decode(packed).map_err(|error| error.to_string())?;
    let mut json = Vec::new();
    // a small entry can expand without end
    brotli::Decompressor::new(bytes.as_slice(), 64 * 1024)
        .take(2 * MAX_PACKED)
        .read_to_end(&mut json)
        .map_err(|error| error.to_string())?;
    serde_json::from_slice(&json).map_err(|error| error.to_string())
}

pub fn attach(document: &str, packed: &str) -> String {
    let document = document.trim_end_matches(['\n', '\r']);
    match document
        .strip_suffix('}')
        .filter(|_| document.starts_with('{'))
    {
        Some(open) => format!("{open},{KEY}:\"{VERSION}{packed}\"}}"),
        None => format!("{document}{COMMENT}{packed}\n"),
    }
}

/// The document without its history, and the history. Cut out as text: numbers must come back as they were written.
pub fn split(text: String) -> (String, Option<String>) {
    let parts = if text.trim_start().starts_with('{') {
        split_json(&text)
    } else {
        split_yaml(&text)
    };
    match parts {
        Some((document, packed)) => (document, Some(packed)),
        None => (text, None),
    }
}

fn split_yaml(text: &str) -> Option<(String, String)> {
    let (before, rest) = text.rsplit_once(COMMENT)?;
    let (packed, after) = rest.split_once('\n').unwrap_or((rest, ""));
    Some((format!("{before}\n{after}"), packed.trim_end().to_owned()))
}

fn split_json(text: &str) -> Option<(String, String)> {
    // a quote inside a JSON string is escaped, so text a user typed never matches the key and its colon
    let (before, rest) = text.rsplit_once(KEY)?;
    let value = rest.trim_start().strip_prefix(':')?.trim_start();
    let (packed, after) = value.strip_prefix('"')?.split_once('"')?;
    let before = before.trim_end();
    let document = match before.strip_suffix(',') {
        Some(before) => format!("{before}{after}"),
        // another tool sorted the keys and ours came first
        None => {
            let after = after.trim_start();
            format!("{before}{}", after.strip_prefix(',').unwrap_or(after))
        }
    };
    Some((document, packed.strip_prefix(VERSION)?.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn a_history_comes_back_and_leaves_the_document_as_it_was() {
        let packed = pack(&json!(["한글", 0.1])).unwrap();
        for document in [
            "map:\n  title: a\n",
            "text: |-\n  # fluffy-history 1 abc\n  \"fluffyHistory\":\"1 x\"\n",
            r#"{"title":"\"fluffyHistory\":\"1 x\"","x":0.30000000000000004}"#,
            "{\n  \"x\": 1e-7\n}",
        ] {
            let text = attach(document, &packed);
            let (back, found) = split(text);
            assert_eq!(back.trim_end(), document.trim_end());
            assert_eq!(
                unpack::<Value>(&found.unwrap()).unwrap(),
                json!(["한글", 0.1])
            );
            assert_eq!(split(document.into()), (document.into(), None));
        }
    }

    #[test]
    fn a_file_another_tool_rewrote_still_has_its_history() {
        let sorted = "{\n  \"fluffyHistory\": \"1 abc\",\n  \"title\": \"a\"\n}";
        let (document, packed) = split(sorted.into());
        assert_eq!(
            serde_json::from_str::<Value>(&document).unwrap(),
            json!({"title": "a"})
        );
        assert_eq!(packed.unwrap(), "abc");
        // text added after the comment belongs to the document
        let (document, packed) = split("a: 1\n# fluffy-history 1 abc\nb: 2\n".into());
        assert_eq!(
            (document.as_str(), packed.as_deref()),
            ("a: 1\nb: 2\n", Some("abc"))
        );
    }

    #[test]
    fn a_damaged_history_is_an_error_and_no_panic() {
        assert!(unpack::<Value>("!").is_err());
        assert!(unpack::<Value>("AAAA").is_err());
    }

    #[test]
    fn only_the_apps_own_formats_carry_a_history() {
        assert!(carries(Path::new("a.FluffyDag")));
        for name in ["a.yaml", "a.json", "a.fluffycanvas.html", "a"] {
            assert!(!carries(Path::new(name)), "{name}");
        }
    }
}
