//! Fenced Markdown formatting, RFC 4648 Base64 encoding, OSC-52 output, and the clipboard sink.
//!
//! **Pure `std` implementation.** Formatting a rendered diagram as a fenced Markdown code block,
//! encoding UTF-8 payloads as Base64, and writing OSC-52 terminal clipboard sequences require no
//! external crates.
//!
//! **Backtick-fence parity with Monospace Studio.** Fenced Markdown requires an enclosing fence
//! longer than any backtick run inside the payload, so a diagram containing `k >= 3` consecutive
//! backticks is wrapped in `k + 1` backticks with the `text` info string.
//!
//! **Injectable sink.** Production writes to both `rat_widget::text::clipboard::global_clipboard()`
//! and terminal standard output via OSC-52 through [`SystemClipboardSink`]; tests inject
//! `RecordingClipboardSink` into `AppGlobal` so unit tests never mutate the process-wide
//! clipboard or write escape sequences to real `stdout`.

use std::io::Write;

use crate::vocabulary::AppError;

/// Standard RFC 4648 Base64 alphabet.
const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Destination for application-level clipboard writes.
pub(crate) trait ClipboardSink: Send + Sync {
    /// Copies `text` to the clipboard destination, returning any failure to report to the user.
    fn copy(&self, text: &str) -> Result<(), AppError>;
}

/// Production [`ClipboardSink`] that updates `rat_widget`'s global clipboard and emits an OSC-52
/// terminal sequence to standard output.
pub(crate) struct SystemClipboardSink;

impl ClipboardSink for SystemClipboardSink {
    fn copy(&self, text: &str) -> Result<(), AppError> {
        rat_widget::text::clipboard::global_clipboard()
            .set_string(text)
            .map_err(|error| format!("Clipboard error: {error}"))?;
        copy_osc52_to_stdout(text).map_err(|error| format!("OSC-52 clipboard error: {error}"))?;
        Ok(())
    }
}

/// Returns the length of the longest consecutive run of ASCII backticks in `text`.
fn longest_backtick_run(text: &str) -> usize {
    let mut max_run = 0;
    let mut current_run = 0;
    for byte in text.bytes() {
        if byte == b'`' {
            current_run += 1;
            max_run = max_run.max(current_run);
        } else {
            current_run = 0;
        }
    }
    max_run
}

/// Wraps rendered diagram `text` in a fenced Markdown `text` code block.
///
/// Normalizes `\r\n` line endings to `\n`, strips one trailing `\n` so the closing fence does not
/// introduce a blank line, and chooses a fence length of at least 3 backticks (or one more than
/// the longest backtick run inside `text`).
#[must_use]
pub(crate) fn format_markdown_fence(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n");
    let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
    let fence = "`".repeat((longest_backtick_run(body) + 1).max(3));
    format!("{fence}text\n{body}\n{fence}")
}

/// Encodes `input` using RFC 4648 standard Base64 with `=` padding.
#[must_use]
pub(crate) fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let packed = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);

        out.push(BASE64_ALPHABET[((packed >> 18) & 0x3f) as usize] as char);
        out.push(BASE64_ALPHABET[((packed >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            BASE64_ALPHABET[((packed >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            BASE64_ALPHABET[(packed & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Writes an OSC-52 clipboard sequence (`\x1b]52;c;<base64>\x07`) for `text` to `writer` and
/// flushes it.
pub(crate) fn write_osc52(writer: &mut impl Write, text: &str) -> std::io::Result<()> {
    let encoded = encode_base64(text.as_bytes());
    write!(writer, "\x1b]52;c;{encoded}\x07")?;
    writer.flush()
}

/// Writes an OSC-52 clipboard sequence for `text` directly to standard output and flushes it.
fn copy_osc52_to_stdout(text: &str) -> std::io::Result<()> {
    let stdout = std::io::stdout();
    let mut handle = stdout.lock();
    write_osc52(&mut handle, text)
}

/// In-memory recording [`ClipboardSink`] for tests, with optional error injection.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct RecordingClipboardSink {
    state: std::sync::Mutex<RecordingState>,
}

#[cfg(test)]
#[derive(Default)]
struct RecordingState {
    copied: Vec<String>,
    osc52: Vec<Vec<u8>>,
    error: Option<String>,
}

#[cfg(test)]
impl RecordingClipboardSink {
    /// Builds a recording sink that succeeds and captures every copied string and OSC-52 sequence.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Builds a recording sink that returns `message` as an error without recording.
    pub(crate) fn failing(message: impl Into<String>) -> Self {
        Self {
            state: std::sync::Mutex::new(RecordingState {
                copied: Vec::new(),
                osc52: Vec::new(),
                error: Some(message.into()),
            }),
        }
    }

    /// Returns every payload copied into this sink, in order.
    pub(crate) fn copied(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .copied
            .clone()
    }

    /// Returns every OSC-52 byte sequence generated for successful copies, in order.
    pub(crate) fn osc52(&self) -> Vec<Vec<u8>> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .osc52
            .clone()
    }
}

#[cfg(test)]
impl ClipboardSink for RecordingClipboardSink {
    fn copy(&self, text: &str) -> Result<(), AppError> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(message) = &guard.error {
            return Err(message.clone().into());
        }
        let mut osc52 = Vec::new();
        write_osc52(&mut osc52, text)?;
        guard.copied.push(text.to_owned());
        guard.osc52.push(osc52);
        Ok(())
    }
}

#[cfg(test)]
impl ClipboardSink for std::sync::Arc<RecordingClipboardSink> {
    fn copy(&self, text: &str) -> Result<(), AppError> {
        (**self).copy(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "broken pipe",
            ))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn formats_empty_and_normal_diagram_text_with_triple_backticks() {
        assert_eq!(format_markdown_fence(""), "```text\n\n```");
        assert_eq!(
            format_markdown_fence("┌──┐\n│hi│\n└──┘\n"),
            "```text\n┌──┐\n│hi│\n└──┘\n```"
        );
        assert_eq!(format_markdown_fence("a\r\nb\r\n"), "```text\na\nb\n```");
        // One or two backticks still fit inside a triple-backtick fence.
        assert_eq!(
            format_markdown_fence("`code` ``two``\n"),
            "```text\n`code` ``two``\n```"
        );
    }

    #[test]
    fn formats_diagram_containing_backtick_runs_with_longer_fence() {
        assert_eq!(
            format_markdown_fence("```\nhello\n```\n"),
            "````text\n```\nhello\n```\n````"
        );
        assert_eq!(
            format_markdown_fence("`` ```` ```\n"),
            "`````text\n`` ```` ```\n`````"
        );
    }

    #[test]
    fn encodes_base64_per_rfc_4648() {
        // cspell:ignore foob fooba -- RFC 4648 test vectors
        let vectors = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, expected) in vectors {
            assert_eq!(encode_base64(plain.as_bytes()), expected);
        }

        // UTF-8 multi-byte box-drawing glyph (`┌` is E2 94 8C).
        assert_eq!(encode_base64("┌".as_bytes()), "4pSM");
    }

    #[test]
    fn writes_osc52_sequence_with_bel_terminator() {
        let mut out = Vec::new();
        write_osc52(&mut out, "foo").expect("writing to Vec<u8> succeeds");
        assert_eq!(out, b"\x1b]52;c;Zm9v\x07");

        let mut empty = Vec::new();
        write_osc52(&mut empty, "").expect("writing empty payload succeeds");
        assert_eq!(empty, b"\x1b]52;c;\x07");

        let markdown = format_markdown_fence("┌──┐\n└──┘\n");
        let mut box_out = Vec::new();
        write_osc52(&mut box_out, &markdown).expect("writing markdown payload succeeds");
        let expected = format!("\x1b]52;c;{}\x07", encode_base64(markdown.as_bytes()));
        assert_eq!(box_out, expected.as_bytes());
    }

    #[test]
    fn write_osc52_propagates_io_errors() {
        let mut writer = FailingWriter;
        let err = write_osc52(&mut writer, "hello").expect_err("broken pipe must fail");
        assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn recording_sink_captures_copies_and_supports_error_injection() {
        let sink = RecordingClipboardSink::new();
        sink.copy("```text\nhi\n```")
            .expect("recording sink succeeds");
        assert_eq!(sink.copied(), vec!["```text\nhi\n```".to_owned()]);
        let expected_osc52 = format!(
            "\x1b]52;c;{}\x07",
            encode_base64("```text\nhi\n```".as_bytes())
        );
        assert_eq!(sink.osc52(), vec![expected_osc52.into_bytes()]);

        let failing = RecordingClipboardSink::failing("OSC-52 clipboard error: broken pipe");
        let err = failing
            .copy("```text\nhi\n```")
            .expect_err("failing sink must propagate error");
        assert_eq!(err.to_string(), "OSC-52 clipboard error: broken pipe");
        assert_eq!(failing.copied(), Vec::<String>::new());
        assert_eq!(failing.osc52(), Vec::<Vec<u8>>::new());
    }
}
