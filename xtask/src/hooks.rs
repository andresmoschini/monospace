//! Whether the git hooks this repository tracks are ones Git will actually run.
//!
//! Git runs a hook only when two things are true of it: the file carries the executable bit
//! (`100755`) in the index, and its first line names an interpreter (`#!/bin/sh`). A hook missing
//! either is not an error to Git — it is skipped silently, and the commit succeeds with no gate.
//!
//! # Design notes
//!
//! **The list of hooks comes from Git, not from a constant here.** `git ls-files -z --stage`
//! answers which files under `.githooks/` this repository tracks, so a hook added later is checked
//! automatically.
//!
//! **The interpreter is read from the working-tree copy, not from `git show`.** The index says
//! whether Git will run the file; what the file starts with is a property of its bytes on disk,
//! matching the working-tree scope of `pre-commit`.
//!
//! **The repair uses `--cacheinfo` and disk permissions rather than `--chmod=+x`.** On Linux,
//! `git update-index --chmod=+x <path>` re-reads and stages the working-tree copy, which would
//! pull unstaged edits into the commit unasked; `--cacheinfo 100755,<object>,<path>` rewrites
//! only the index mode for the object already recorded, and updating disk permissions keeps a
//! subsequent `git add` from flipping the bit back on Unix filesystems.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::process::{capture_untrimmed, run_visible};

/// The tracked directory holding this repository's git hooks.
const HOOKS_DIRECTORY: &str = ".githooks";
/// The Git index mode required for a hook to be executed.
const EXECUTABLE_MODE: &str = "100755";
/// The POSIX shell shebang every tracked hook must start with.
const SHEBANG: &str = "#!/bin/sh";

/// One tracked file under `.githooks/` as reported by `git ls-files --stage`.
#[derive(Debug, PartialEq, Eq)]
struct HookEntry {
    /// Path relative to the workspace root, in Git's own spelling.
    relative: String,
    /// Octal mode recorded in the index (for example `100755` or `100644`).
    mode: String,
    /// Git blob object hash recorded in the index.
    object: String,
}

/// `cargo xtask check`'s step: reports every tracked hook Git would not run, without mutating
/// anything.
pub fn check(root: &Path) -> bool {
    crate::report_failure(verify(root))
}

/// `cargo xtask fix`'s step: sets the executable bit on every tracked hook missing `100755`, then
/// re-verifies every hook so a missing shebang still fails loudly.
pub fn fix(root: &Path) -> bool {
    crate::report_failure(repair(root))
}

/// Reads tracked hooks from Git and returns an error if any would be skipped.
fn verify(root: &Path) -> Result<(), String> {
    let found = ask_git(root)?;
    assert_there_are_hooks(&found)?;

    let broken: Vec<String> = found
        .iter()
        .filter_map(|hook| problem_with(hook, root))
        .collect();

    if broken.is_empty() {
        report_ok(found.len());
        return Ok(());
    }

    let list = format_problems(&broken);

    Err(format!(
        "xtask: {} hook(s) Git would not run:\n{list}\n\
         \x20   Git runs a hook only if the index says {EXECUTABLE_MODE} and the file starts with\n\
         \x20   `{SHEBANG}`. Windows has no executable bit, so `git add` records 100644 there\n\
         \x20   and the working-tree copy looking executable is not an answer to Git.\n\n\
         \x20   `cargo xtask fix` sets a missing bit. A missing `{SHEBANG}` is the file's own\n\
         \x20   doing: restore the line and run it again. See CONTRIBUTING.md, under The hooks.",
        broken.len()
    ))
}

/// Repairs missing executable bits in the index and on disk, then re-checks every tracked hook.
fn repair(root: &Path) -> Result<(), String> {
    let found = ask_git(root)?;
    assert_there_are_hooks(&found)?;

    let missing_bit: Vec<&HookEntry> = found
        .iter()
        .filter(|hook| hook.mode != EXECUTABLE_MODE)
        .collect();

    for hook in &missing_bit {
        let entry = format!("{EXECUTABLE_MODE},{},{}", hook.object, hook.relative);
        run_visible(root, "git", &["update-index", "--cacheinfo", &entry]).map_err(|_| {
            format!(
                "xtask: could not set the executable bit on {}.\n\
                 \x20   If the hook is not tracked, `git add --chmod=+x {}` tracks it and sets\n\
                 \x20   the bit together.",
                hook.relative, hook.relative
            )
        })?;

        set_executable_on_disk(&root.join(&hook.relative)).map_err(|error| {
            format!(
                "xtask: set the executable bit on {} in the index, but not on disk: {error}\n\
                 \x20   Git reads the mode back from the file on the next `git add`, so this\n\
                 \x20   repair will not hold until the file is executable too.",
                hook.relative
            )
        })?;
    }

    let after = ask_git(root)?;
    let still_broken: Vec<String> = after
        .iter()
        .filter_map(|hook| problem_with(hook, root))
        .collect();

    if !still_broken.is_empty() {
        let list = format_problems(&still_broken);
        return Err(format!(
            "xtask: {} hook(s) Git would still not run:\n{list}\n\
             \x20   Run `cargo xtask check hooks` and fix the remaining file issue(s).",
            still_broken.len()
        ));
    }

    if missing_bit.is_empty() {
        report_ok(found.len());
        return Ok(());
    }

    for hook in &missing_bit {
        println!("  {}: {} -> {EXECUTABLE_MODE}", hook.relative, hook.mode);
    }
    println!(
        "{} hook(s) marked executable in the index",
        missing_bit.len()
    );
    Ok(())
}

/// Sets mode `0o755` on Unix filesystems so a later `git add` keeps `100755`.
///
/// Windows has no POSIX executable bit; `git update-index --cacheinfo` is the whole repair there.
#[cfg(unix)]
fn set_executable_on_disk(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// No-op on non-Unix platforms where the filesystem carries no POSIX executable bit.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn set_executable_on_disk(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Refuses a repository with no tracked hooks at all.
fn assert_there_are_hooks(found: &[HookEntry]) -> Result<(), String> {
    if !found.is_empty() {
        return Ok(());
    }

    Err(format!(
        "xtask: no hook is tracked under {HOOKS_DIRECTORY}/.\n\n\
         \x20   A commit that finds no hook runs no gate, and says nothing. Restore them with\n\
         \x20   `git checkout {HOOKS_DIRECTORY}`, or see CONTRIBUTING.md, under The hooks."
    ))
}

/// Formats each problem as an indented bullet line.
fn format_problems(problems: &[String]) -> String {
    let mut output = String::new();
    for problem in problems {
        let _ = writeln!(output, "  - {problem}");
    }
    output
}

/// Prints the passing summary when every tracked hook is ready for Git to run.
fn report_ok(count: usize) {
    println!(
        "every hook Git tracks under {HOOKS_DIRECTORY}/ is one Git will run ({count} of them)"
    );
}

/// Lists tracked files under `.githooks/` with their index mode and object hash.
fn ask_git(root: &Path) -> Result<Vec<HookEntry>, String> {
    let records = capture_untrimmed(
        root,
        "git",
        &["ls-files", "-z", "--stage", "--", HOOKS_DIRECTORY],
    )?;
    parse_all(&records)
}

/// Parses every NUL-separated `git ls-files --stage` record and sorts by path.
fn parse_all(records: &str) -> Result<Vec<HookEntry>, String> {
    let mut entries = Vec::new();
    for record in records.split('\0').filter(|record| !record.is_empty()) {
        entries.push(parse(record)?);
    }
    entries.sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(entries)
}

/// Parses one `git ls-files --stage` record: `<mode> <object> <stage>\t<path>`.
fn parse(record: &str) -> Result<HookEntry, String> {
    let Some((meta, relative)) = record.split_once('\t') else {
        return Err(format!(
            "xtask: `git ls-files --stage` printed a record with no path in it: {record}\n\n\
             \x20   The mode, object name and stage are separated from the path by a tab, and this \
             one has none."
        ));
    };

    let mut parts = meta.split_whitespace();
    let (Some(mode), Some(object), Some(stage)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(format!(
            "xtask: `git ls-files --stage` printed an incomplete record: {record}"
        ));
    };

    if stage != "0" {
        return Err(format!(
            "xtask: {relative} has unmerged index stage {stage} (conflict in progress); resolve \
             the conflict before checking or fixing hooks."
        ));
    }

    Ok(HookEntry {
        relative: relative.to_string(),
        mode: mode.to_string(),
        object: object.to_string(),
    })
}

/// Returns the problem with `hook`, or `None` if Git will run it as POSIX `sh`.
fn problem_with(hook: &HookEntry, root: &Path) -> Option<String> {
    if hook.mode != EXECUTABLE_MODE {
        return Some(format!(
            "{} is {} in the index, so Git will not run it",
            hook.relative, hook.mode
        ));
    }

    let path = root.join(&hook.relative);
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) => {
            return Some(format!(
                "{} is tracked but could not be read ({error})",
                hook.relative
            ));
        }
    };

    let first_line = contents
        .split('\n')
        .next()
        .unwrap_or_default()
        .trim_end_matches('\r');

    if first_line != SHEBANG {
        return Some(format!(
            "{} starts with {first_line:?} rather than `{SHEBANG}`, so Git has no interpreter to \
             run it with",
            hook.relative
        ));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::command;
    use std::io::Write as _;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "monospace-hooks-scratch-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("the scratch directory can be created");
            run_git(&path, &["init", "--quiet"]);
            Self { path }
        }

        fn write_hook(&self, name: &str, contents: &str, executable: bool) {
            let relative = format!("{HOOKS_DIRECTORY}/{name}");
            let full = self.path.join(&relative);
            fs::create_dir_all(full.parent().expect("hook path has parent"))
                .expect("hooks directory can be created");
            fs::write(&full, contents).expect("hook file can be written");
            if executable {
                run_git(&self.path, &["add", "--chmod=+x", &relative]);
            } else {
                run_git(&self.path, &["add", "--chmod=-x", &relative]);
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            if fs::remove_dir_all(&self.path).is_err() {
                let _ = fs::remove_dir_all(&self.path);
            }
        }
    }

    fn run_git(root: &Path, args: &[&str]) {
        let output = command(root, "git")
            .args(args)
            .output()
            .expect("git can be spawned in scratch repo");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn parses_stage_records_in_sorted_order() {
        let records = "100755 abcdef01 0\t.githooks/pre-commit\0\
                       100644 12345678 0\t.githooks/commit-msg\0";
        let entries = parse_all(records).expect("valid stage records");
        assert_eq!(
            entries,
            vec![
                HookEntry {
                    relative: ".githooks/commit-msg".to_string(),
                    mode: "100644".to_string(),
                    object: "12345678".to_string(),
                },
                HookEntry {
                    relative: ".githooks/pre-commit".to_string(),
                    mode: "100755".to_string(),
                    object: "abcdef01".to_string(),
                },
            ]
        );
    }

    #[test]
    fn rejects_stage_record_without_tab() {
        let error = parse("100755 abcdef01 0 .githooks/pre-commit")
            .expect_err("record without tab must fail");
        assert!(error.contains("no path"), "{error}");
    }

    #[test]
    fn rejects_conflicted_index_stages() {
        for stage in ["1", "2", "3"] {
            let record = format!("100644 abcdef01 {stage}\t.githooks/pre-commit");
            let error = parse(&record).expect_err("conflicted stage record must fail");
            assert!(error.contains("unmerged index stage"), "{error}");
            assert!(error.contains(stage), "{error}");
        }
    }

    #[test]
    fn fails_when_no_hooks_are_tracked() {
        let repo = Scratch::new();
        let error = verify(&repo.path).expect_err("empty hooks directory must fail");
        assert!(error.contains("no hook is tracked"), "{error}");
    }

    #[test]
    fn passes_for_executable_posix_sh_hooks() {
        let repo = Scratch::new();
        repo.write_hook("pre-commit", "#!/bin/sh\nexit 0\n", true);
        assert!(verify(&repo.path).is_ok());
    }

    #[test]
    fn fails_on_100644_and_fix_repairs_it_to_100755() {
        let repo = Scratch::new();
        repo.write_hook("pre-commit", "#!/bin/sh\nexit 0\n", false);

        let error = verify(&repo.path).expect_err("100644 hook must fail check");
        assert!(error.contains("100644"), "{error}");

        repair(&repo.path).expect("fix should mark the hook 100755");
        assert!(verify(&repo.path).is_ok());

        let entries = ask_git(&repo.path).expect("git ls-files succeeds");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].mode, EXECUTABLE_MODE);
    }

    #[test]
    fn fails_when_shebang_is_missing_even_after_fix() {
        let repo = Scratch::new();
        repo.write_hook("pre-commit", "echo missing shebang\n", false);

        let error = verify(&repo.path).expect_err("non-executable hook must fail");
        assert!(error.contains("100644"), "{error}");

        let fix_error =
            repair(&repo.path).expect_err("fix sets the bit but must fail on missing shebang");
        assert!(fix_error.contains("#!/bin/sh"), "{fix_error}");

        let check_error = verify(&repo.path).expect_err("missing shebang must still fail check");
        assert!(check_error.contains("#!/bin/sh"), "{check_error}");
    }

    #[test]
    fn repair_preserves_unstaged_working_tree_edits() {
        let repo = Scratch::new();
        let staged_body = "#!/bin/sh\necho staged\n";
        let unstaged_body = "#!/bin/sh\necho unstaged\n";
        repo.write_hook("pre-commit", staged_body, false);

        let full = repo.path.join(".githooks/pre-commit");
        fs::write(&full, unstaged_body).expect("unstaged edit can be written");

        repair(&repo.path).expect("repair should mark hook 100755 without restaging");

        let index_blob = capture_untrimmed(
            &repo.path,
            "git",
            &["cat-file", "-p", ":.githooks/pre-commit"],
        )
        .expect("staged blob should be readable");
        assert_eq!(index_blob, staged_body);
        assert_eq!(
            fs::read_to_string(&full).expect("working tree file should be readable"),
            unstaged_body
        );
    }

    #[test]
    fn repaired_executable_bit_survives_subsequent_git_add() {
        let repo = Scratch::new();
        repo.write_hook("pre-commit", "#!/bin/sh\necho one\n", false);

        repair(&repo.path).expect("repair should set 100755");

        let full = repo.path.join(".githooks/pre-commit");
        fs::write(&full, "#!/bin/sh\necho two\n").expect("edited hook can be written");
        run_git(&repo.path, &["add", ".githooks/pre-commit"]);

        assert!(verify(&repo.path).is_ok());
        let entries = ask_git(&repo.path).expect("git ls-files succeeds");
        assert_eq!(entries[0].mode, EXECUTABLE_MODE);
    }

    #[test]
    fn accepts_crlf_shebang_line() {
        let repo = Scratch::new();
        repo.write_hook("pre-commit", "#!/bin/sh\r\nexit 0\r\n", true);
        assert!(verify(&repo.path).is_ok());
    }

    #[test]
    fn reports_tracked_hook_missing_from_working_tree() {
        let repo = Scratch::new();
        repo.write_hook("pre-commit", "#!/bin/sh\nexit 0\n", true);
        fs::remove_file(repo.path.join(".githooks/pre-commit")).expect("hook file can be removed");

        let error = verify(&repo.path).expect_err("missing worktree hook must fail");
        assert!(error.contains("could not be read"), "{error}");
    }

    #[derive(Debug, PartialEq)]
    enum JsonValue {
        Null,
        Bool(bool),
        Number,
        Str(String),
        Array(Vec<JsonValue>),
        Object(Vec<(String, JsonValue)>),
    }

    impl JsonValue {
        fn get(&self, key: &str) -> Option<&JsonValue> {
            match self {
                Self::Object(entries) => entries
                    .iter()
                    .find_map(|(name, value)| (name == key).then_some(value)),
                _ => None,
            }
        }

        fn as_array(&self) -> Option<&[JsonValue]> {
            match self {
                Self::Array(items) => Some(items),
                _ => None,
            }
        }

        fn as_str(&self) -> Option<&str> {
            match self {
                Self::Str(text) => Some(text),
                _ => None,
            }
        }
    }

    struct JsonParser<'a> {
        input: &'a str,
        bytes: &'a [u8],
        pos: usize,
    }

    impl<'a> JsonParser<'a> {
        fn parse(input: &'a str) -> Result<JsonValue, String> {
            let mut parser = Self {
                input,
                bytes: input.as_bytes(),
                pos: 0,
            };
            let value = parser.parse_value()?;
            parser.skip_ws();
            if parser.pos != parser.bytes.len() {
                return Err(format!("trailing JSON input at byte {}", parser.pos));
            }
            Ok(value)
        }

        fn skip_ws(&mut self) {
            while let Some(&byte) = self.bytes.get(self.pos) {
                if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }

        fn peek(&self) -> Option<u8> {
            self.bytes.get(self.pos).copied()
        }

        fn expect(&mut self, expected: u8) -> Result<(), String> {
            match self.peek() {
                Some(actual) if actual == expected => {
                    self.pos += 1;
                    Ok(())
                }
                other => Err(format!(
                    "expected `{}` at byte {}, got {other:?}",
                    expected as char, self.pos
                )),
            }
        }

        fn parse_value(&mut self) -> Result<JsonValue, String> {
            self.skip_ws();
            match self.peek() {
                Some(b'{') => self.parse_object(),
                Some(b'[') => self.parse_array(),
                Some(b'"') => self.parse_string().map(JsonValue::Str),
                Some(b't') => self.parse_literal(b"true", JsonValue::Bool(true)),
                Some(b'f') => self.parse_literal(b"false", JsonValue::Bool(false)),
                Some(b'n') => self.parse_literal(b"null", JsonValue::Null),
                Some(b'-' | b'0'..=b'9') => self.parse_number(),
                other => Err(format!("unexpected token {other:?} at byte {}", self.pos)),
            }
        }

        fn parse_literal(&mut self, literal: &[u8], value: JsonValue) -> Result<JsonValue, String> {
            if self.bytes[self.pos..].starts_with(literal) {
                self.pos += literal.len();
                Ok(value)
            } else {
                Err(format!("invalid literal at byte {}", self.pos))
            }
        }

        fn parse_number(&mut self) -> Result<JsonValue, String> {
            let start = self.pos;
            while let Some(byte) = self.peek() {
                if matches!(byte, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos == start {
                return Err(format!("empty number at byte {}", self.pos));
            }
            Ok(JsonValue::Number)
        }

        fn parse_string(&mut self) -> Result<String, String> {
            self.expect(b'"')?;
            let mut out = String::new();
            let mut chunk_start = self.pos;
            while let Some(&byte) = self.bytes.get(self.pos) {
                match byte {
                    b'"' => {
                        out.push_str(&self.input[chunk_start..self.pos]);
                        self.pos += 1;
                        return Ok(out);
                    }
                    b'\\' => {
                        out.push_str(&self.input[chunk_start..self.pos]);
                        self.pos += 1;
                        let escaped = self
                            .bytes
                            .get(self.pos)
                            .copied()
                            .ok_or_else(|| "unterminated escape in JSON string".to_string())?;
                        self.pos += 1;
                        match escaped {
                            b'"' => out.push('"'),
                            b'\\' => out.push('\\'),
                            b'/' => out.push('/'),
                            b'b' => out.push('\u{0008}'),
                            b'f' => out.push('\u{000C}'),
                            b'n' => out.push('\n'),
                            b'r' => out.push('\r'),
                            b't' => out.push('\t'),
                            other => {
                                return Err(format!(
                                    "unsupported JSON escape `\\{}`",
                                    other as char
                                ));
                            }
                        }
                        chunk_start = self.pos;
                    }
                    _ => {
                        self.pos += 1;
                    }
                }
            }
            Err("unterminated JSON string".to_string())
        }

        fn parse_array(&mut self) -> Result<JsonValue, String> {
            self.expect(b'[')?;
            let mut items = Vec::new();
            self.skip_ws();
            if self.peek() == Some(b']') {
                self.pos += 1;
                return Ok(JsonValue::Array(items));
            }
            loop {
                items.push(self.parse_value()?);
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b']') => {
                        self.pos += 1;
                        return Ok(JsonValue::Array(items));
                    }
                    other => {
                        return Err(format!(
                            "expected `,` or `]` at byte {}, got {other:?}",
                            self.pos
                        ));
                    }
                }
            }
        }

        fn parse_object(&mut self) -> Result<JsonValue, String> {
            self.expect(b'{')?;
            let mut entries = Vec::new();
            self.skip_ws();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                return Ok(JsonValue::Object(entries));
            }
            loop {
                self.skip_ws();
                let key = self.parse_string()?;
                self.skip_ws();
                self.expect(b':')?;
                let value = self.parse_value()?;
                entries.push((key, value));
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => {
                        self.pos += 1;
                        return Ok(JsonValue::Object(entries));
                    }
                    other => {
                        return Err(format!(
                            "expected `,` or `}}` at byte {}, got {other:?}",
                            self.pos
                        ));
                    }
                }
            }
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum JsToken {
        Ident(String),
        Str(String),
        Symbol(char),
    }

    fn tokenize_js(source: &str) -> Vec<JsToken> {
        let chars: Vec<char> = source.chars().collect();
        let mut tokens = Vec::new();
        let mut i = 0;

        while i < chars.len() {
            let ch = chars[i];
            if ch.is_whitespace() {
                i += 1;
                continue;
            }
            if ch == '/' && chars.get(i + 1) == Some(&'/') {
                i += 2;
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            if ch == '/' && chars.get(i + 1) == Some(&'*') {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
                continue;
            }
            if ch == '"' || ch == '\'' {
                let quote = ch;
                i += 1;
                let mut text = String::new();
                while i < chars.len() && chars[i] != quote {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    text.push(chars[i]);
                    i += 1;
                }
                i = (i + 1).min(chars.len());
                tokens.push(JsToken::Str(text));
                continue;
            }
            if ch == '`' {
                i += 1;
                while i < chars.len() && chars[i] != '`' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(chars.len());
                continue;
            }
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '$' {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$')
                {
                    i += 1;
                }
                tokens.push(JsToken::Ident(chars[start..i].iter().collect()));
                continue;
            }
            tokens.push(JsToken::Symbol(ch));
            i += 1;
        }

        tokens
    }

    fn contains_tokens(haystack: &[JsToken], needle: &[JsToken]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    fn opencode_source_installs_githooks(source: &str) -> bool {
        let tokens = tokenize_js(source);
        let has_const = contains_tokens(
            &tokens,
            &[
                JsToken::Ident("const".to_string()),
                JsToken::Ident("HOOKS_PATH".to_string()),
                JsToken::Symbol('='),
                JsToken::Str(HOOKS_DIRECTORY.to_string()),
                JsToken::Symbol(';'),
            ],
        );
        let spawn_prefix = [
            JsToken::Ident("Bun".to_string()),
            JsToken::Symbol('.'),
            JsToken::Ident("spawn".to_string()),
            JsToken::Symbol('('),
            JsToken::Symbol('['),
            JsToken::Str("git".to_string()),
            JsToken::Symbol(','),
            JsToken::Str("-C".to_string()),
            JsToken::Symbol(','),
            JsToken::Ident("directory".to_string()),
            JsToken::Symbol(','),
            JsToken::Str("config".to_string()),
            JsToken::Symbol(','),
            JsToken::Str("--local".to_string()),
            JsToken::Symbol(','),
            JsToken::Str("core.hooksPath".to_string()),
            JsToken::Symbol(','),
            JsToken::Ident("HOOKS_PATH".to_string()),
        ];
        let has_spawn = tokens.windows(spawn_prefix.len() + 1).any(|window| {
            window[..spawn_prefix.len()] == spawn_prefix
                && matches!(window[spawn_prefix.len()], JsToken::Symbol(']' | ','))
        });
        has_const && has_spawn
    }

    #[test]
    fn claude_code_installs_githooks_with_local_and_without_bash() {
        let raw = fs::read_to_string(crate::workspace_root().join(".claude/settings.json"))
            .expect(".claude/settings.json should be readable");
        let settings = JsonParser::parse(&raw).expect(".claude/settings.json should be valid JSON");

        let entries = settings
            .get("hooks")
            .and_then(|hooks| hooks.get("SessionStart"))
            .and_then(JsonValue::as_array)
            .expect(".claude/settings.json must define hooks.SessionStart");

        let hooks: Vec<&JsonValue> = entries
            .iter()
            .filter_map(|entry| entry.get("hooks").and_then(JsonValue::as_array))
            .flatten()
            .collect();

        assert!(
            !hooks.is_empty(),
            ".claude/settings.json must define a SessionStart hook"
        );
        assert!(
            hooks.iter().any(|hook| {
                hook.get("command")
                    .and_then(JsonValue::as_str)
                    .is_some_and(|command| {
                        command.contains("--local")
                            && command.contains("core.hooksPath")
                            && command.contains(HOOKS_DIRECTORY)
                    })
            }),
            ".claude/settings.json must run `git config --local core.hooksPath .githooks`"
        );
        assert!(
            hooks
                .iter()
                .all(|hook| hook.get("shell").and_then(JsonValue::as_str) != Some("bash")),
            ".claude/settings.json must not force `\"shell\": \"bash\"`"
        );
    }

    #[test]
    fn antigravity_installs_githooks_with_local() {
        let raw = fs::read_to_string(crate::workspace_root().join(".agents/hooks.json"))
            .expect(".agents/hooks.json should be readable");
        let config = JsonParser::parse(&raw).expect(".agents/hooks.json should be valid JSON");

        let hooks = config
            .get("git-hooks")
            .and_then(|hooks| hooks.get("SessionStart"))
            .and_then(JsonValue::as_array)
            .expect(".agents/hooks.json must define git-hooks.SessionStart");

        assert!(
            !hooks.is_empty(),
            ".agents/hooks.json must define a git-hooks SessionStart hook"
        );
        assert!(
            hooks.iter().any(|hook| {
                hook.get("command")
                    .and_then(JsonValue::as_str)
                    .is_some_and(|command| {
                        command.contains("--local")
                            && command.contains("core.hooksPath")
                            && command.contains(HOOKS_DIRECTORY)
                    })
            }),
            ".agents/hooks.json must run `git ... config --local core.hooksPath .githooks`"
        );
    }

    #[test]
    fn opencode_installs_githooks_via_hooks_path_and_bun_spawn_with_local() {
        let source = fs::read_to_string(
            crate::workspace_root().join(".opencode/plugins/install-git-hooks.js"),
        )
        .expect(".opencode/plugins/install-git-hooks.js should be readable");

        assert!(
            opencode_source_installs_githooks(&source),
            "install-git-hooks.js must define `const HOOKS_PATH = \".githooks\";` and pass \
             `--local core.hooksPath HOOKS_PATH` to Bun.spawn"
        );
    }

    #[test]
    fn json_parser_preserves_multi_byte_utf8_strings() {
        let parsed = JsonParser::parse(r#"{"statusMessage": "Installing hooks — wait… \"ok\""}"#)
            .expect("UTF-8 JSON string should parse cleanly");
        assert_eq!(
            parsed.get("statusMessage").and_then(JsonValue::as_str),
            Some("Installing hooks — wait… \"ok\"")
        );
    }

    #[test]
    fn opencode_parser_ignores_commented_out_code() {
        let commented = r#"
            // const HOOKS_PATH = ".githooks";
            /* Bun.spawn(["git", "-C", directory, "config", "--local", "core.hooksPath", HOOKS_PATH]); */
            const HOOKS_PATH = ".claude/git-hooks";
        "#;
        assert!(!opencode_source_installs_githooks(commented));
    }

    fn commitlint_output(message: &[u8]) -> (bool, String) {
        let root = crate::workspace_root();
        let program = crate::program_path(&root, "node_modules/.bin/commitlint");
        let mut child = Command::new(&program)
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("commitlint should spawn: {error}"));
        child
            .stdin
            .take()
            .expect("commitlint stdin should be piped")
            .write_all(message)
            .expect("commit message should be written to commitlint");
        let output = child.wait_with_output().expect("commitlint should finish");
        let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
        combined.push_str(&String::from_utf8_lossy(&output.stderr));
        (output.status.success(), combined)
    }

    #[test]
    fn commitlint_config_declares_no_control_chars_and_footer_leading_blank() {
        let config = fs::read_to_string(crate::workspace_root().join("commitlint.config.mjs"))
            .expect("commitlint.config.mjs should be readable");
        assert!(config.contains("\"no-control-chars\""));
        assert!(config.contains("\"footer-leading-blank\""));
    }

    #[test]
    fn commitlint_accepts_clean_messages_without_output() {
        let lf = "feat(commitlint): add `no-control-chars` rule\n\nFirst body line.\nNote: body \
                  lines may hold `backticks`.\n";
        let crlf = lf.replace('\n', "\r\n");
        for message in [lf.to_string(), crlf] {
            let (success, output) = commitlint_output(message.as_bytes());
            assert!(success, "clean message should pass: {message:?}\n{output}");
            assert!(
                output.is_empty(),
                "footer-leading-blank must stay silent: {output:?}"
            );
        }
    }

    #[test]
    fn commitlint_rejects_every_control_byte_in_subject() {
        for byte in [0x00_u8, 0x07, 0x08, 0x09, 0x0b, 0x0c, 0x1b, 0x7f] {
            let mut message = b"feat: bad ".to_vec();
            message.push(byte);
            message.extend_from_slice(b" subject\n");
            let (success, output) = commitlint_output(&message);
            let hex = format!("0x{byte:02x}");
            assert!(!success, "control byte {hex} should fail:\n{output}");
            assert!(
                output.contains("no-control-chars"),
                "{hex} should name the rule:\n{output}"
            );
            assert!(output.contains(&hex), "{hex} should be reported:\n{output}");
        }
    }

    #[test]
    fn commitlint_rejects_control_byte_in_body() {
        let (success, output) = commitlint_output(b"feat: clean subject\n\nBody with \ttab.\n");
        assert!(!success, "tab in body should fail:\n{output}");
        assert!(
            output.contains("no-control-chars"),
            "body byte should name the rule:\n{output}"
        );
        assert!(
            output.contains("0x09"),
            "body byte should be reported as 0x09:\n{output}"
        );
    }
}
