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
    let (Some(mode), Some(object)) = (parts.next(), parts.next()) else {
        return Err(format!(
            "xtask: `git ls-files --stage` printed an incomplete record: {record}"
        ));
    };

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
    use std::path::PathBuf;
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
}
