//! Standalone tool that keeps the Chinese baseline translation in sync with source code.
//!
//! It scans Rust sources for `tr("...")`, `trf("...")` and `tr_args("...")` calls, collects the
//! English source strings as keys, and writes a merged TOML catalog: existing translations are
//! preserved, new keys are marked `TODO`, and keys no longer present in the source are removed.
//!
//! Usage:
//!
//! ```text
//! cargo run -p island-core --bin sync-i18n -- \
//!   --source crates/rustyisland/src \
//!   --baseline crates/island-core/i18n/zh-CN.toml \
//!   [--user path/to/user-override.toml] \
//!   [--output path/to/write.toml] \
//!   [--check]
//! ```
//!
//! `--check` never writes: it exits with an error when the catalog is out of date, for CI use.

use std::path::{Path, PathBuf};

use island_core::i18n::{Catalog, I18nError};
use thiserror::Error;

/// Failures produced by the sync tool.
#[derive(Debug, Error)]
enum SyncError {
    /// A filesystem operation failed.
    #[error("cannot read source directory: {0}")]
    ReadDir(#[from] std::io::Error),

    /// The baseline TOML could not be parsed.
    #[error("invalid baseline TOML: {0}")]
    Baseline(#[from] I18nError),

    /// The generated catalog differs from the file on disk in `--check` mode.
    #[error("translation catalog is out of date; run sync-i18n without --check")]
    OutOfDate,
}

/// Parsed command-line options.
struct Options {
    source: PathBuf,
    baseline: PathBuf,
    user: Option<PathBuf>,
    output: PathBuf,
    check: bool,
}

fn main() -> Result<(), SyncError> {
    let options = parse_args(std::env::args().skip(1).collect());
    let mut files = Vec::new();
    collect_rs_files(&options.source, &mut files)?;

    let mut keys = Vec::new();
    for path in &files {
        let text = std::fs::read_to_string(path)?;
        keys.extend(extract_keys(&text));
    }
    keys.sort();
    keys.dedup();

    let baseline = read_catalog(&options.baseline)?;
    // Read the user override once. Parsing failures must be reported rather than silently
    // discarded: otherwise a malformed override looks identical to "no override supplied".
    let user = match options.user.as_deref() {
        Some(path) => Some(read_catalog(path)?),
        None => None,
    };
    let mut merged = Catalog::default();
    for key in &keys {
        let value = user
            .as_ref()
            .and_then(|user| user.get(key).map(str::to_owned))
            .or_else(|| baseline.get(key).map(str::to_owned))
            .unwrap_or_else(|| "TODO".to_owned());
        merged.insert_if_absent(key, value);
    }

    let current = std::fs::read_to_string(&options.output).unwrap_or_default();
    let generated = format!("{}{}", leading_header(&current), merged.to_toml());
    if generated == current {
        println!("translation catalog is up to date ({} keys)", keys.len());
        return Ok(());
    }
    if options.check {
        return Err(SyncError::OutOfDate);
    }
    std::fs::write(&options.output, generated)?;
    println!("wrote {} keys to {}", keys.len(), options.output.display());
    Ok(())
}

/// Extracts the leading comment block (and one trailing blank line) from an existing catalog,
/// so regeneration keeps the file's human-authored header notes.
fn leading_header(text: &str) -> String {
    let mut header = String::new();
    for line in text.lines() {
        if line.starts_with('#') {
            header.push_str(line);
            header.push('\n');
        } else if line.trim().is_empty() && !header.is_empty() {
            header.push('\n');
        } else {
            break;
        }
    }
    header
}

/// Reads and parses a catalog file, returning an empty catalog when the file is absent.
fn read_catalog(path: &Path) -> Result<Catalog, SyncError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Catalog::from_toml(&text)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Catalog::default()),
        Err(error) => Err(SyncError::ReadDir(error)),
    }
}

/// Parses arguments with sensible defaults rooted at the current directory.
fn parse_args(args: Vec<String>) -> Options {
    let mut source = PathBuf::from("crates/rustyisland/src");
    let mut baseline = PathBuf::from("crates/island-core/i18n/zh-CN.toml");
    let mut user = None;
    let mut output = baseline.clone();
    // Tracks whether --output was explicitly set, so a later --baseline does not silently
    // re-point output via a fragile path comparison.
    let mut output_explicit = false;
    let mut check = false;
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--source" => {
                if let Some(value) = args.get(index + 1) {
                    source = PathBuf::from(value);
                    index += 1;
                }
            }
            "--baseline" => {
                if let Some(value) = args.get(index + 1) {
                    baseline = PathBuf::from(value);
                    if !output_explicit {
                        output = baseline.clone();
                    }
                    index += 1;
                }
            }
            "--user" => {
                if let Some(value) = args.get(index + 1) {
                    user = Some(PathBuf::from(value));
                    index += 1;
                }
            }
            "--output" => {
                if let Some(value) = args.get(index + 1) {
                    output = PathBuf::from(value);
                    output_explicit = true;
                    index += 1;
                }
            }
            "--check" => check = true,
            _ => {}
        }
        index += 1;
    }

    Options {
        source,
        baseline,
        user,
        output,
        check,
    }
}

/// Recursively collects `.rs` files under `dir`.
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), SyncError> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            collect_rs_files(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// Extracts the first string argument of every `tr("...")` / `trf("...")` / `tr_args("...")` call.
fn extract_keys(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut keys = Vec::new();
    let mut index = 0;

    while index < bytes.len() {
        let call = if call_at(bytes, index, "tr_args(") {
            "tr_args("
        } else if call_at(bytes, index, "trf(") {
            "trf("
        } else if call_at(bytes, index, "tr(") {
            "tr("
        } else {
            index += 1;
            continue;
        };
        let mut cursor = index + call.len();
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor < bytes.len()
            && bytes[cursor] == b'"'
            && let Some((key, end)) = parse_string(bytes, source, cursor)
        {
            keys.push(key);
            index = end;
            continue;
        }
        index += 1;
    }
    keys
}

/// Decodes a single hexadecimal digit used by `\xNN` and `\u{...}` escapes.
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Checks whether `pattern` starts at `index` with an identifier boundary before it.
fn call_at(bytes: &[u8], index: usize, pattern: &str) -> bool {
    let pattern_bytes = pattern.as_bytes();
    if !bytes[index..].starts_with(pattern_bytes) {
        return false;
    }
    index == 0 || !bytes[index - 1].is_ascii_alphanumeric() && bytes[index - 1] != b'_'
}

/// Parses a double-quoted Rust string literal starting at `start`.
fn parse_string(bytes: &[u8], source: &str, start: usize) -> Option<(String, usize)> {
    let mut cursor = start + 1;
    let mut out = String::new();
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'"' => return Some((out, cursor + 1)),
            b'\\' => {
                let escaped = *bytes.get(cursor + 1)?;
                match escaped {
                    // Rust line continuation: a backslash followed by a newline and any leading
                    // whitespace on the next line; none of it is part of the string value.
                    b'\n' => {
                        cursor += 2;
                        while cursor < bytes.len()
                            && (bytes[cursor] == b' ' || bytes[cursor] == b'\t')
                        {
                            cursor += 1;
                        }
                    }
                    b'\r' if bytes.get(cursor + 2) == Some(&b'\n') => {
                        cursor += 3;
                        while cursor < bytes.len()
                            && (bytes[cursor] == b' ' || bytes[cursor] == b'\t')
                        {
                            cursor += 1;
                        }
                    }
                    b'x' => {
                        let hi = hex_value(*bytes.get(cursor + 2)?)?;
                        let lo = hex_value(*bytes.get(cursor + 3)?)?;
                        out.push(char::from(hi * 16 + lo));
                        cursor += 4;
                    }
                    b'u' => {
                        if bytes.get(cursor + 2) != Some(&b'{') {
                            return None;
                        }
                        let mut value = 0u32;
                        let mut digits = 0;
                        let mut pos = cursor + 3;
                        while pos < bytes.len() && bytes[pos] != b'}' {
                            value = value
                                .checked_mul(16)?
                                .checked_add(hex_value(bytes[pos])? as u32)?;
                            digits += 1;
                            pos += 1;
                        }
                        if digits == 0 || bytes.get(pos) != Some(&b'}') {
                            return None;
                        }
                        out.push(char::from_u32(value)?);
                        cursor = pos + 1;
                    }
                    _ => {
                        let ch = match escaped {
                            b'n' => '\n',
                            b't' => '\t',
                            b'r' => '\r',
                            b'0' => '\0',
                            b'"' => '"',
                            b'\\' => '\\',
                            b'\'' => '\'',
                            _ => return None,
                        };
                        out.push(ch);
                        cursor += 2;
                    }
                }
            }
            _ => {
                let ch = source.get(cursor..)?.chars().next()?;
                out.push(ch);
                cursor += ch.len_utf8();
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_single_and_argument_calls() {
        let source =
            r#"let a = self.tr("Ready"); let b = tr_args("Image {}×{}", &[Arg::Pos("1")]);"#;
        assert_eq!(extract_keys(source), vec!["Ready", "Image {}×{}"]);
    }

    #[test]
    fn extracts_trf_calls() {
        let source = r#"self.trf("Players: only {}", &[Arg::Pos("3")]);"#;
        assert_eq!(extract_keys(source), vec!["Players: only {}"]);
    }

    #[test]
    fn ignores_lookalike_identifiers() {
        assert!(extract_keys("let x = str(\"nope\"); let y = entry(\"no\");").is_empty());
    }

    #[test]
    fn handles_escaped_quotes() {
        assert_eq!(extract_keys(r#"tr("say \"hi\"")"#), vec!["say \"hi\""]);
    }

    #[test]
    fn decodes_hex_and_unicode_escapes() {
        let source = r#"tr("A\x42\u{43}")"#;
        assert_eq!(extract_keys(source), vec!["ABC"]);
    }

    #[test]
    fn decodes_line_continuation() {
        let source = "tr(\"ab\\\n    cd\")";
        assert_eq!(extract_keys(source), vec!["abcd"]);
    }

    #[test]
    fn rejects_invalid_unicode_escape() {
        assert_eq!(parse_string(b"\"\\u{110000}\"", "\\u{110000}", 0), None);
    }

    #[test]
    fn parse_args_explicit_output_survives_later_baseline() {
        let opts = parse_args(
            vec![
                "--output".into(),
                "custom.toml".into(),
                "--baseline".into(),
                "other.toml".into(),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(opts.output, PathBuf::from("custom.toml"));
        assert_eq!(opts.baseline, PathBuf::from("other.toml"));
    }

    #[test]
    fn parse_args_baseline_follows_output_when_unset() {
        let opts = parse_args(
            vec!["--baseline".into(), "other.toml".into()]
                .into_iter()
                .collect(),
        );
        assert_eq!(opts.output, opts.baseline);
    }

    #[test]
    fn parse_string_handles_unterminated_input() {
        assert_eq!(parse_string(b"\"abc", "abc", 0), None);
    }

    #[test]
    fn call_at_respects_identifier_boundary() {
        assert!(!call_at(b"str(\"x\")", 1, "tr("));
        assert!(call_at(b"x.tr(\"y\")", 2, "tr("));
    }

    #[test]
    fn leading_header_keeps_comments_and_stops_at_first_entry() {
        let text = "# note\n\n\"a\" = \"甲\"\n# later comment\n";
        assert_eq!(leading_header(text), "# note\n\n");
    }
}
