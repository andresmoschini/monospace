//! Validating Mermaid fenced code blocks in tracked Markdown files.
//!
//! Every tracked `.md` file is scanned for `mermaid` fenced code blocks, and all extracted blocks
//! are parsed in one `node tools/mermaid_parse.mjs` process backed by `mermaid` and `jsdom`. Any
//! unclosed `mermaid` fence or parse failure fails the `mermaid` step of `cargo xtask check`.
//!
//! # Design notes
//!
//! **One Node process parses the whole repository.** Spawning `node` once with a JSON array on
//! `stdin` and reading a JSON array from `stdout` avoids paying V8 and `mermaid` module-load
//! startup per diagram, and avoids the headless browser dependency that `mmdc` would pull in.
//!
//! **JSON encoding and decoding stay in `std`.** `xtask` carries zero external Rust dependencies by
//! policy; implementing the small RFC 8259 subset needed for the worker wire protocol keeps that
//! invariant intact without fragile string splitting on Mermaid error messages (which regularly
//! contain quotes, backslashes, newlines, and braces).
//!
//! **`CommonMark` fence lengths are respected, and unclosed `mermaid` fences fail.** An outer fence
//! of `N >= 3` markers ignores inner fences shorter than `N` markers (or using a different marker
//! character), so documentation illustrating a `mermaid` block inside a four-backtick fence is not
//! parsed as a live diagram. Conversely, a `mermaid` fence left open until EOF is reported by file
//! and line rather than silently ignored.
//!
//! **What breaks if it changes.** The wire format (`[{path, line, code}]` in,
//! `[{path, line, ok, error?}]` out) is shared with `tools/mermaid_parse.mjs`; renaming a field
//! requires updating both files together. Dropping the child `stdin` handle before
//! `wait_with_output()` is load-bearing: `mermaid_parse.mjs` reads `stdin` to EOF before writing
//! results, so holding `stdin` open deadlocks the step.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::process::Stdio;

use crate::process::{capture, command};

/// Relative path to the Node helper that parses Mermaid blocks.
const PARSER_SCRIPT: &str = "tools/mermaid_parse.mjs";

/// One extracted Mermaid fenced code block.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    /// Repository-relative path to the Markdown file.
    path: String,
    /// One-based line number of the opening fence.
    line: usize,
    /// Raw Mermaid source inside the fence.
    code: String,
}

/// One parse verdict returned by `tools/mermaid_parse.mjs`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParseResult {
    /// Repository-relative path echoed back by the helper.
    path: String,
    /// One-based opening fence line echoed back by the helper.
    line: usize,
    /// Whether `mermaid.parse` accepted the block.
    ok: bool,
    /// First line of the parser error when `ok` is `false`.
    error: Option<String>,
}

/// Information about a `CommonMark` fence opening line.
struct FenceOpen<'a> {
    /// Fence character: `` ` `` or `~`.
    marker: char,
    /// Number of consecutive fence characters (always at least 3).
    width: usize,
    /// Trimmed info string following the fence characters.
    info: &'a str,
}

/// Tracks whether the scanner is currently inside a fenced code block.
enum OpenFence {
    /// An active `mermaid` fence whose body is being collected.
    Mermaid {
        /// Fence character used to open the block.
        marker: char,
        /// Number of markers that opened the block.
        width: usize,
        /// One-based line number of the opening fence.
        open_line: usize,
        /// Lines collected inside the fence so far.
        lines: Vec<String>,
    },
    /// Any non-Mermaid fenced code block, skipped until its matching closing fence.
    Other {
        /// Fence character used to open the block.
        marker: char,
        /// Number of markers that opened the block.
        width: usize,
    },
}

/// Validates every Mermaid fenced code block in tracked Markdown files.
///
/// # Errors
///
/// Returns an error if Git cannot list tracked Markdown files, any file cannot be read, a
/// `mermaid` code fence is unclosed, the Node helper fails or returns malformed JSON, or any
/// Mermaid diagram fails to parse.
pub fn check(root: &Path) -> Result<(), String> {
    let files = tracked_markdown(root)?;
    let mut blocks = Vec::new();
    let mut fence_errors = Vec::new();

    for relative in files {
        let path = root.join(&relative);
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("xtask: could not read {relative}: {error}"))?;
        match extract_blocks(&relative, &text) {
            Ok(mut found) => blocks.append(&mut found),
            Err(error) => fence_errors.push(error),
        }
    }

    if !fence_errors.is_empty() {
        return Err(fence_errors.join("\n"));
    }

    if blocks.is_empty() {
        println!("0 Mermaid diagram(s) valid");
        return Ok(());
    }

    let results = run_parser(root, &blocks)?;
    evaluate_results(&blocks, &results)?;
    println!("{} Mermaid diagram(s) valid", blocks.len());
    Ok(())
}

/// Lists every Markdown file tracked by Git, as workspace-relative paths.
fn tracked_markdown(root: &Path) -> Result<Vec<String>, String> {
    Ok(capture(root, "git", &["ls-files", "--", "*.md"])?
        .lines()
        .map(str::to_string)
        .filter(|path| !path.is_empty())
        .collect())
}

/// Extracts all `mermaid` fenced code blocks from `text`, respecting `CommonMark` fence lengths.
fn extract_blocks(path: &str, text: &str) -> Result<Vec<Block>, String> {
    let mut blocks = Vec::new();
    let mut state: Option<OpenFence> = None;

    for (index, line) in text.lines().enumerate() {
        match &mut state {
            None => {
                if let Some(open) = parse_fence_open(line) {
                    if is_mermaid_info(open.info) {
                        state = Some(OpenFence::Mermaid {
                            marker: open.marker,
                            width: open.width,
                            open_line: index + 1,
                            lines: Vec::new(),
                        });
                    } else {
                        state = Some(OpenFence::Other {
                            marker: open.marker,
                            width: open.width,
                        });
                    }
                }
            }
            Some(OpenFence::Other { marker, width }) => {
                if is_fence_close(line, *marker, *width) {
                    state = None;
                }
            }
            Some(OpenFence::Mermaid {
                marker,
                width,
                open_line,
                lines,
            }) => {
                if is_fence_close(line, *marker, *width) {
                    blocks.push(Block {
                        path: path.to_owned(),
                        line: *open_line,
                        code: lines.join("\n"),
                    });
                    state = None;
                } else {
                    lines.push(line.to_owned());
                }
            }
        }
    }

    if let Some(OpenFence::Mermaid { open_line, .. }) = state {
        return Err(format!("{path}:{open_line}: unclosed mermaid code fence"));
    }

    Ok(blocks)
}

/// Parses a `CommonMark` fenced code opening line (` ``` ` or `~~~`, width >= 3).
fn parse_fence_open(line: &str) -> Option<FenceOpen<'_>> {
    let trimmed = line.trim_start();
    let marker = trimmed.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let width = trimmed.chars().take_while(|&ch| ch == marker).count();
    if width < 3 {
        return None;
    }
    let rest = &trimmed[width..];
    // CommonMark forbids backticks in the info string of a backtick fence, which also stops inline
    // code spans like ```` ```mermaid``` ```` from opening a fenced block.
    if marker == '`' && rest.contains('`') {
        return None;
    }
    Some(FenceOpen {
        marker,
        width,
        info: rest.trim(),
    })
}

/// Returns whether `line` closes a fence opened with `marker` of length `min_width`.
fn is_fence_close(line: &str, marker: char, min_width: usize) -> bool {
    let trimmed = line.trim_start();
    let width = trimmed.chars().take_while(|&ch| ch == marker).count();
    width >= min_width && trimmed[width..].trim().is_empty()
}

/// Returns whether a fence's trimmed info string designates a Mermaid block.
fn is_mermaid_info(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|language| language.eq_ignore_ascii_case("mermaid"))
}

/// Spawns `node tools/mermaid_parse.mjs`, feeds `blocks` on `stdin`, and decodes `stdout`.
fn run_parser(root: &Path, blocks: &[Block]) -> Result<Vec<ParseResult>, String> {
    let payload = encode_blocks(blocks);
    let mut child = command(root, "node")
        .arg(PARSER_SCRIPT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("xtask: could not run `node {PARSER_SCRIPT}`: {error}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| format!("xtask: could not open stdin for `node {PARSER_SCRIPT}`"))?;
    let write_result = stdin.write_all(payload.as_bytes());
    drop(stdin);

    let output = child
        .wait_with_output()
        .map_err(|error| format!("xtask: waiting for `node {PARSER_SCRIPT}` failed: {error}"))?;

    finish_worker_status(
        write_result,
        output.status.success(),
        output.status,
        &output.stderr,
    )?;

    let stdout = String::from_utf8(output.stdout).map_err(|error| {
        format!("xtask: `node {PARSER_SCRIPT}` returned non-UTF-8 output: {error}")
    })?;
    decode_results(&stdout)
}

/// Surfaces a non-zero worker exit (with `stderr`) ahead of a `stdin` write failure such as
/// `BrokenPipe` when the worker exits early.
fn finish_worker_status(
    write_result: std::io::Result<()>,
    exited_ok: bool,
    status: impl std::fmt::Display,
    stderr: &[u8],
) -> Result<(), String> {
    if !exited_ok {
        let stderr = String::from_utf8_lossy(stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("xtask: `node {PARSER_SCRIPT}` exited with {status}")
        } else {
            format!("xtask: `node {PARSER_SCRIPT}` exited with {status}: {detail}")
        });
    }

    write_result
        .map_err(|error| format!("xtask: could not write to `node {PARSER_SCRIPT}`: {error}"))
}

/// Evaluates parser verdicts against the input block list and formats any failures.
fn evaluate_results(blocks: &[Block], results: &[ParseResult]) -> Result<(), String> {
    if results.len() != blocks.len() {
        return Err(format!(
            "xtask: `node {PARSER_SCRIPT}` returned {} result(s) for {} block(s)",
            results.len(),
            blocks.len()
        ));
    }

    let failures: Vec<String> = results
        .iter()
        .filter(|result| !result.ok)
        .map(|result| {
            let reason = result
                .error
                .as_deref()
                .filter(|message| !message.is_empty())
                .unwrap_or("unknown Mermaid parse error");
            format!("{}:{}: {reason}", result.path, result.line)
        })
        .collect();

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// Encodes `blocks` as an RFC 8259 JSON array for `tools/mermaid_parse.mjs`.
fn encode_blocks(blocks: &[Block]) -> String {
    let mut out = String::from("[");
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"path\":");
        push_json_string(&mut out, &block.path);
        out.push_str(",\"line\":");
        let _ = write!(out, "{}", block.line);
        out.push_str(",\"code\":");
        push_json_string(&mut out, &block.code);
        out.push('}');
    }
    out.push(']');
    out
}

/// Appends `value` as an RFC 8259 escaped JSON string literal.
fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Decodes the JSON result array emitted by `tools/mermaid_parse.mjs`.
fn decode_results(json: &str) -> Result<Vec<ParseResult>, String> {
    let root = parse_json(json)
        .map_err(|error| format!("xtask: invalid JSON from `node {PARSER_SCRIPT}`: {error}"))?;
    let JsonValue::Array(items) = root else {
        return Err(format!(
            "xtask: expected JSON array from `node {PARSER_SCRIPT}`"
        ));
    };

    items
        .into_iter()
        .enumerate()
        .map(|(index, item)| decode_result(index, item))
        .collect()
}

/// Decodes one object entry from the worker's JSON array.
fn decode_result(index: usize, item: JsonValue) -> Result<ParseResult, String> {
    let JsonValue::Object(mut fields) = item else {
        return Err(format!(
            "xtask: result entry {index} from `node {PARSER_SCRIPT}` is not an object"
        ));
    };

    let Some(JsonValue::String(path)) = fields.remove("path") else {
        return Err(format!(
            "xtask: result entry {index} is missing string field `path`"
        ));
    };

    let line = match fields.remove("line") {
        Some(JsonValue::Number(raw)) => raw.parse::<usize>().map_err(|_| {
            format!("xtask: result entry {index} has non-integer `line` value `{raw}`")
        })?,
        _ => {
            return Err(format!(
                "xtask: result entry {index} is missing numeric field `line`"
            ));
        }
    };

    let Some(JsonValue::Bool(ok)) = fields.remove("ok") else {
        return Err(format!(
            "xtask: result entry {index} is missing boolean field `ok`"
        ));
    };

    let error = match fields.remove("error") {
        None | Some(JsonValue::Null) => None,
        Some(JsonValue::String(value)) => Some(value),
        Some(_) => {
            return Err(format!(
                "xtask: result entry {index} has non-string field `error`"
            ));
        }
    };

    Ok(ParseResult {
        path,
        line,
        ok,
        error,
    })
}

/// Minimal RFC 8259 JSON value tree used to parse worker output without external crates.
#[derive(Debug, Clone, PartialEq, Eq)]
enum JsonValue {
    /// JSON `null`.
    Null,
    /// JSON `true` or `false`.
    Bool(bool),
    /// Raw validated JSON number lexeme.
    Number(String),
    /// Unescaped JSON string.
    String(String),
    /// JSON array.
    Array(Vec<JsonValue>),
    /// JSON object keyed by member name.
    Object(BTreeMap<String, JsonValue>),
}

/// Parses a complete RFC 8259 JSON document.
fn parse_json(input: &str) -> Result<JsonValue, String> {
    let mut parser = JsonParser { input, pos: 0 };
    parser.skip_ws();
    let value = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.input.len() {
        return Err(format!(
            "unexpected trailing content at byte {}",
            parser.pos
        ));
    }
    Ok(value)
}

/// Recursive-descent RFC 8259 JSON parser over a UTF-8 string slice.
struct JsonParser<'a> {
    /// Complete JSON input slice.
    input: &'a str,
    /// Current byte offset into `input` (always on a UTF-8 char boundary).
    pos: usize,
}

impl JsonParser<'_> {
    /// Returns the remaining unparsed input slice.
    fn rest(&self) -> &str {
        &self.input[self.pos..]
    }

    /// Peeks the next byte without advancing.
    fn peek_byte(&self) -> Option<u8> {
        self.input.as_bytes().get(self.pos).copied()
    }

    /// Advances past RFC 8259 insignificant whitespace.
    fn skip_ws(&mut self) {
        while let Some(byte) = self.peek_byte() {
            if matches!(byte, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    /// Parses any JSON value at the current offset.
    fn parse_value(&mut self) -> Result<JsonValue, String> {
        self.skip_ws();
        let Some(byte) = self.peek_byte() else {
            return Err("unexpected end of JSON input".to_string());
        };
        match byte {
            b'n' => {
                self.expect_literal("null")?;
                Ok(JsonValue::Null)
            }
            b't' => {
                self.expect_literal("true")?;
                Ok(JsonValue::Bool(true))
            }
            b'f' => {
                self.expect_literal("false")?;
                Ok(JsonValue::Bool(false))
            }
            b'"' => self.parse_string().map(JsonValue::String),
            b'[' => self.parse_array().map(JsonValue::Array),
            b'{' => self.parse_object().map(JsonValue::Object),
            b'-' | b'0'..=b'9' => self.parse_number().map(JsonValue::Number),
            _ => Err(format!(
                "unexpected byte `{}` at offset {}",
                byte as char, self.pos
            )),
        }
    }

    /// Consumes an exact ASCII keyword literal.
    fn expect_literal(&mut self, literal: &str) -> Result<(), String> {
        if self.rest().starts_with(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            Err(format!("expected `{literal}` at offset {}", self.pos))
        }
    }

    /// Parses an RFC 8259 JSON string, decoding all escape sequences including `UTF-16` surrogates.
    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek_byte() != Some(b'"') {
            return Err(format!("expected `\"` at offset {}", self.pos));
        }
        self.pos += 1;

        let mut out = String::new();
        while let Some(ch) = self.rest().chars().next() {
            self.pos += ch.len_utf8();
            match ch {
                '"' => return Ok(out),
                '\\' => out.push(self.parse_escape()?),
                c if u32::from(c) < 0x20 => {
                    return Err(format!(
                        "unescaped control character U+{:04X} in string",
                        u32::from(c)
                    ));
                }
                c => out.push(c),
            }
        }
        Err("unterminated JSON string".to_string())
    }

    /// Parses the character or `\uXXXX` escape sequence following a backslash.
    fn parse_escape(&mut self) -> Result<char, String> {
        let Some(escaped) = self.rest().chars().next() else {
            return Err("unterminated escape sequence in JSON string".to_string());
        };
        self.pos += escaped.len_utf8();
        match escaped {
            '"' => Ok('"'),
            '\\' => Ok('\\'),
            '/' => Ok('/'),
            'b' => Ok('\u{0008}'),
            'f' => Ok('\u{000C}'),
            'n' => Ok('\n'),
            'r' => Ok('\r'),
            't' => Ok('\t'),
            'u' => self.parse_unicode_escape(),
            other => Err(format!("invalid escape `\\{other}` in JSON string")),
        }
    }

    /// Parses `\uXXXX` (and a trailing low surrogate `\uYYYY` when `XXXX` is a high surrogate).
    fn parse_unicode_escape(&mut self) -> Result<char, String> {
        let first = self.parse_hex4()?;
        if (0xD800..=0xDBFF).contains(&first) {
            if !self.rest().starts_with("\\u") {
                return Err("unpaired high surrogate in JSON string".to_string());
            }
            self.pos += 2;
            let second = self.parse_hex4()?;
            if !(0xDC00..=0xDFFF).contains(&second) {
                return Err("invalid low surrogate in JSON string".to_string());
            }
            let scalar =
                0x1_0000 + ((u32::from(first) - 0xD800) << 10) + (u32::from(second) - 0xDC00);
            char::from_u32(scalar)
                .ok_or_else(|| "invalid Unicode scalar from surrogate pair".to_string())
        } else if (0xDC00..=0xDFFF).contains(&first) {
            Err("unpaired low surrogate in JSON string".to_string())
        } else {
            char::from_u32(u32::from(first))
                .ok_or_else(|| "invalid Unicode scalar in JSON string".to_string())
        }
    }

    /// Parses four hexadecimal digits into a `u16`.
    fn parse_hex4(&mut self) -> Result<u16, String> {
        let Some(slice) = self.input.as_bytes().get(self.pos..self.pos + 4) else {
            return Err("truncated `\\uXXXX` escape in JSON string".to_string());
        };
        let mut value = 0u16;
        for &byte in slice {
            let digit = match byte {
                b'0'..=b'9' => u16::from(byte - b'0'),
                b'a'..=b'f' => u16::from(byte - b'a') + 10,
                b'A'..=b'F' => u16::from(byte - b'A') + 10,
                _ => return Err("invalid hex escape in JSON string".to_string()),
            };
            value = (value << 4) | digit;
        }
        self.pos += 4;
        Ok(value)
    }

    /// Parses an RFC 8259 JSON number and returns its raw lexeme.
    fn parse_number(&mut self) -> Result<String, String> {
        let start = self.pos;
        if self.peek_byte() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek_byte() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("invalid number at offset {start}")),
        }
        if self.peek_byte() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err(format!("invalid fractional number at offset {start}"));
            }
        }
        if matches!(self.peek_byte(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek_byte(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(format!("invalid exponent in number at offset {start}"));
            }
        }
        Ok(self.input[start..self.pos].to_owned())
    }

    /// Parses a JSON array (`[...]`).
    fn parse_array(&mut self) -> Result<Vec<JsonValue>, String> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek_byte() == Some(b']') {
            self.pos += 1;
            return Ok(items);
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek_byte() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(items);
                }
                _ => return Err(format!("expected `,` or `]` at offset {}", self.pos)),
            }
        }
    }

    /// Parses a JSON object (`{...}`).
    fn parse_object(&mut self) -> Result<BTreeMap<String, JsonValue>, String> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut fields = BTreeMap::new();
        if self.peek_byte() == Some(b'}') {
            self.pos += 1;
            return Ok(fields);
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek_byte() != Some(b':') {
                return Err(format!("expected `:` at offset {}", self.pos));
            }
            self.pos += 1;
            let value = self.parse_value()?;
            fields.insert(key, value);
            self.skip_ws();
            match self.peek_byte() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(fields);
                }
                _ => return Err(format!("expected `,` or `}}` at offset {}", self.pos)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_mermaid_blocks_with_one_based_opening_lines() {
        let md = "\
# Example

```text
ignored
```

```mermaid
flowchart LR
    A --> B
```

~~~mermaid title=second
stateDiagram-v2
    [*] --> IDLE
~~~
";
        let blocks = extract_blocks("docs/example.md", md).expect("valid fences");
        assert_eq!(
            blocks,
            vec![
                Block {
                    path: "docs/example.md".to_owned(),
                    line: 7,
                    code: "flowchart LR\n    A --> B".to_owned(),
                },
                Block {
                    path: "docs/example.md".to_owned(),
                    line: 12,
                    code: "stateDiagram-v2\n    [*] --> IDLE".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn matches_mermaid_info_case_insensitively() {
        let md = "\
```Mermaid
flowchart LR
    A --> B
```

~~~MERMAID title=caps
stateDiagram-v2
    [*] --> IDLE
~~~

```mermaid-extra
not a mermaid block
```
";
        let blocks = extract_blocks("docs/caps.md", md).expect("case-insensitive fences");
        assert_eq!(
            blocks,
            vec![
                Block {
                    path: "docs/caps.md".to_owned(),
                    line: 1,
                    code: "flowchart LR\n    A --> B".to_owned(),
                },
                Block {
                    path: "docs/caps.md".to_owned(),
                    line: 6,
                    code: "stateDiagram-v2\n    [*] --> IDLE".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn outer_longer_fence_ignores_inner_mermaid_illustration() {
        let md = "\
````markdown
```mermaid
not a live diagram: >>> broken
```
````

```mermaid
flowchart TD
    A --> B
```
";
        let blocks = extract_blocks("docs/guide.md", md).expect("outer fence respected");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].line, 7);
        assert_eq!(blocks[0].code, "flowchart TD\n    A --> B");
    }

    #[test]
    fn inline_triple_backticks_do_not_open_a_fence() {
        let md = "\
Use ```mermaid``` inline in prose.

```mermaid
flowchart LR
    A --> B
```
";
        let blocks = extract_blocks("docs/inline.md", md).expect("inline code ignored");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].line, 3);
    }

    #[test]
    fn unclosed_mermaid_fence_returns_error_with_path_and_line() {
        let md = "\
# Broken

```mermaid
stateDiagram-v2
    [*] --> A
";
        let error = extract_blocks("docs/broken.md", md).expect_err("unclosed fence must fail");
        assert_eq!(error, "docs/broken.md:3: unclosed mermaid code fence");
    }

    #[test]
    fn encodes_blocks_with_json_escapes_and_round_trips() {
        let blocks = vec![Block {
            path: "docs/a\"b\\c.md".to_owned(),
            line: 42,
            code: "A[\"hi\\there\"]\nB\tC\r\x07".to_owned(),
        }];

        let encoded = encode_blocks(&blocks);
        let parsed = parse_json(&encoded).expect("encoded JSON must parse");
        let JsonValue::Array(items) = parsed else {
            panic!("expected array");
        };
        assert_eq!(items.len(), 1);
        let JsonValue::Object(map) = &items[0] else {
            panic!("expected object");
        };
        assert_eq!(
            map.get("path"),
            Some(&JsonValue::String("docs/a\"b\\c.md".to_owned()))
        );
        assert_eq!(map.get("line"), Some(&JsonValue::Number("42".to_owned())));
        assert_eq!(
            map.get("code"),
            Some(&JsonValue::String(
                "A[\"hi\\there\"]\nB\tC\r\x07".to_owned()
            ))
        );
    }

    #[test]
    fn decodes_worker_json_with_escapes_braces_and_surrogates() {
        let raw = r#"[
            {"path":"docs/ok.md","line":10,"ok":true,"diagramType":"stateDiagram"},
            {"path":"docs/bad.md","line":25,"ok":false,"error":"Parse error on line 2: unexpected \"{\" \\ \n \u003c\uD83D\uDE00\u003e"}
        ]"#;
        let results = decode_results(raw).expect("valid worker payload");
        assert_eq!(
            results,
            vec![
                ParseResult {
                    path: "docs/ok.md".to_owned(),
                    line: 10,
                    ok: true,
                    error: None,
                },
                ParseResult {
                    path: "docs/bad.md".to_owned(),
                    line: 25,
                    ok: false,
                    error: Some(
                        "Parse error on line 2: unexpected \"{\" \\ \n <\u{1F600}>".to_owned()
                    ),
                },
            ]
        );
    }

    #[test]
    fn rejects_malformed_json_and_unpaired_surrogates() {
        assert!(parse_json("[] trailing").is_err());
        assert!(parse_json(r#""\uD800""#).is_err());
        assert!(parse_json(r#""\uDC00""#).is_err());
        assert!(parse_json("\"raw\nnewline\"").is_err());
        assert!(parse_json("{\"a\": 01}").is_err());
    }

    #[test]
    fn evaluates_results_and_formats_all_failures() {
        let blocks = vec![
            Block {
                path: "docs/a.md".to_owned(),
                line: 10,
                code: String::new(),
            },
            Block {
                path: "docs/b.md".to_owned(),
                line: 20,
                code: String::new(),
            },
            Block {
                path: "docs/c.md".to_owned(),
                line: 30,
                code: String::new(),
            },
        ];
        let results = vec![
            ParseResult {
                path: "docs/a.md".to_owned(),
                line: 10,
                ok: true,
                error: None,
            },
            ParseResult {
                path: "docs/b.md".to_owned(),
                line: 20,
                ok: false,
                error: Some("Lexical error on line 2".to_owned()),
            },
            ParseResult {
                path: "docs/c.md".to_owned(),
                line: 30,
                ok: false,
                error: None,
            },
        ];

        let error = evaluate_results(&blocks, &results).expect_err("failures must return Err");
        assert_eq!(
            error,
            "docs/b.md:20: Lexical error on line 2\ndocs/c.md:30: unknown Mermaid parse error"
        );
    }

    #[test]
    fn rejects_result_count_mismatch() {
        let blocks = vec![Block {
            path: "docs/a.md".to_owned(),
            line: 1,
            code: String::new(),
        }];
        let error = evaluate_results(&blocks, &[]).expect_err("mismatch must fail");
        assert!(
            error.contains("returned 0 result(s) for 1 block(s)"),
            "{error}"
        );
    }

    #[test]
    fn worker_exit_stderr_takes_precedence_over_stdin_write_error() {
        let broken_pipe = std::io::Error::new(std::io::ErrorKind::BrokenPipe, "broken pipe");
        let error = finish_worker_status(
            Err(broken_pipe),
            false,
            "exit status: 1",
            b"Error: Cannot find module 'mermaid'\n",
        )
        .expect_err("non-zero worker exit must fail");
        assert_eq!(
            error,
            "xtask: `node tools/mermaid_parse.mjs` exited with exit status: 1: Error: Cannot find module 'mermaid'"
        );

        let broken_pipe = std::io::Error::new(std::io::ErrorKind::BrokenPipe, "broken pipe");
        let write_error = finish_worker_status(Err(broken_pipe), true, "exit status: 0", b"")
            .expect_err("write error must still fail on zero exit");
        assert!(
            write_error.starts_with("xtask: could not write to `node tools/mermaid_parse.mjs`: "),
            "{write_error}"
        );

        let empty_stderr = finish_worker_status(Ok(()), false, "exit status: 2", b"  \n")
            .expect_err("non-zero exit with empty stderr must fail");
        assert_eq!(
            empty_stderr,
            "xtask: `node tools/mermaid_parse.mjs` exited with exit status: 2"
        );

        assert_eq!(
            finish_worker_status(Ok(()), true, "exit status: 0", b""),
            Ok(())
        );
    }
}
