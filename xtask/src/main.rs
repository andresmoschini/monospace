//! Repository automation for Monospace.
//!
//! This is the single entry point for the quality gate. The pre-commit hook and CI both invoke
//! `cargo xtask check` and nothing else, so there is exactly one definition of what "green" means
//! and no way for the two to drift apart.
//!
//! It deliberately has no dependencies. Orchestrating a list of subprocesses and propagating their
//! exit codes is what the standard library is for, and a tool whose job is to guard the project's
//! dependency policy should not be the first thing to bend it.
//!
//! # Design notes
//!
//! **`git rebase` and `git cherry-pick` do not fire the hook.** A history rewrite therefore owes a
//! run of the gate to *every* rewritten commit, not only to the tip: a commit that was green before
//! the rewrite can have been green by accident, and the tip being green says nothing about the ones
//! under it. This is why `CONTRIBUTING.md` fixes a commit by where its correction belongs rather
//! than by amending, and why `--force-with-lease` is the only way to push a rewrite.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod change;
mod eol;
mod hooks;
mod mermaid;
mod numbering;
mod pr;
mod process;
mod render;
mod spec;

/// The npm executable.
///
/// On Windows it has to be named with its extension: npm ships as a shell script plus `.cmd` and
/// `.ps1` shims, and `Command::new` does not apply `PATHEXT` the way a shell does, so a bare `npm`
/// is simply not found.
#[cfg(windows)]
const NPM: &str = "npm.cmd";
/// The npm executable.
#[cfg(not(windows))]
const NPM: &str = "npm";

/// One step of the quality gate: a label to report it by, whether it requires the pinned Node
/// tooling, and what implements it.
struct Step {
    /// Short name shown in the output and in the failure summary.
    name: &'static str,
    /// Whether this step depends on packages installed under `node_modules/`.
    needs_node_tooling: bool,
    /// What running this step does.
    action: Action,
}

/// What a step does when it runs.
///
/// Every step was a subprocess until `render` arrived, and that one needs this repository's own
/// Markdown parsed — code already linked into this binary. Spawning `cargo xtask` from inside
/// `cargo xtask` to reach it would buy nothing but a second process and a nested build.
///
/// The two variants report identically: each prints what it found and answers whether it passed,
/// so `run_gate` and `run_fix` do not care which one they were given.
enum Action {
    /// An external program and its arguments, run from the workspace root.
    Spawn {
        /// Executable to run, resolved through `PATH`.
        program: &'static str,
        /// Arguments passed to `program`.
        args: &'static [&'static str],
    },
    /// A function of this crate's own, given the workspace root.
    Here(fn(&Path) -> bool),
}

/// Every step of the quality gate, in the order they run.
///
/// Steps are added here as the gate grows. Order is presentation only: all of them run when the
/// gate runs, so that one pass reports every problem rather than only the first.
///
/// A partial run (`cargo xtask check [step...]`) is a development loop only; the gate is `cargo
/// xtask check` with no arguments, which is what the `pre-commit` hook and CI run.
///
/// A step passes or fails on its exit code alone. This is a deliberate limit rather than an
/// oversight, and it has known holes: `rustfmt` reports `can't set group_imports, unstable features
/// are only available in nightly channel` and still exits 0, and Cargo reports a missing
/// `workspace.resolver` the same way. In both cases the tool knows something is wrong, says so, and
/// the gate does not notice. Closing that would mean matching on the text the tools print, which is
/// brittle in a different and less obvious way.
const GATE: &[Step] = &[
    Step {
        name: "fmt",
        needs_node_tooling: false,
        action: Action::Spawn {
            program: "cargo",
            args: &["fmt", "--all", "--check"],
        },
    },
    Step {
        name: "prettier",
        needs_node_tooling: true,
        // Invoked from node_modules/.bin rather than through npx, which costs about a second per
        // call for nothing. Formatting and line width for Markdown and JSON are decided here;
        // .editorconfig supplies indentation and line endings, so the editor and this step read the
        // same source.
        action: Action::Spawn {
            program: "node_modules/.bin/prettier",
            // --ignore-unknown makes prettier skip file types it has no parser for instead of failing
            // on them. Given a directory it already only picks up what it understands, so this changes
            // nothing today; it matters the moment anyone passes explicit paths, where prettier
            // otherwise exits 2 with "No parser could be inferred" for a file like .nvmrc. Those files
            // are not unchecked: the editorconfig step reads them.
            args: &["--check", "--ignore-unknown", "."],
        },
    },
    Step {
        name: "markdownlint",
        needs_node_tooling: true,
        // Globs and ignores live in .markdownlint-cli2.jsonc, so this takes no arguments and the
        // configuration has one home. It checks structure only; prettier owns formatting.
        action: Action::Spawn {
            program: "node_modules/.bin/markdownlint-cli2",
            args: &[],
        },
    },
    Step {
        name: "mermaid",
        needs_node_tooling: true,
        // Parses every `mermaid` fenced code block in tracked Markdown through one `node` process
        // backed by `mermaid` and `jsdom`, so syntax errors and unclosed fences fail the gate
        // instead of rendering broken diagrams on GitHub.
        action: Action::Here(|root| crate::report_failure(mermaid::check(root))),
    },
    Step {
        name: "editorconfig",
        needs_node_tooling: true,
        // With no file arguments it checks everything git tracks, so it needs no globs and no
        // ignore list of its own. It is the only step that looks at LICENSE, the TOML files and the
        // dotfiles: prettier cannot even infer a parser for those, and rustfmt does not see them.
        //
        // Its indent-size check is turned off in .editorconfig-checker.json, for the reason
        // recorded there.
        action: Action::Spawn {
            program: "node_modules/.bin/editorconfig-checker",
            args: &[],
        },
    },
    Step {
        name: "hooks",
        needs_node_tooling: false,
        // Asks Git's index directly so a hook added on Windows as 100644, or a hook that lost its
        // `#!/bin/sh` line, fails the gate instead of being silently skipped at commit time.
        action: Action::Here(hooks::check),
    },
    Step {
        name: "numbering",
        needs_node_tooling: false,
        // It sits beside `editorconfig` rather than with the steps that compile: it reads the
        // tracked tree the way that step does, and costs one `git ls-files` over two directories.
        action: Action::Here(numbering::check),
    },
    Step {
        name: "specs",
        needs_node_tooling: false,
        // It sits beside `numbering` rather than with the steps that compile: both read the tracked
        // tree the way `editorconfig` does, and this one is about the shape of a document rather
        // than about Rust. Renaming one of a spec's nine sections is what it catches, and there is
        // no way to lose one without the file ceasing to be the thing the flow reads.
        action: Action::Here(|root| crate::report_failure(spec::check(root))),
    },
    Step {
        name: "cspell",
        needs_node_tooling: true,
        action: Action::Spawn {
            program: "node_modules/.bin/cspell",
            // Everything tracked, not just Markdown and source. Restricting the glob was measured to
            // save nothing, and a narrower scope would have missed the placeholder left in LICENSE, as
            // well as the shell and YAML files added later.
            //
            // --cache takes this step from about 1500 ms to about 850 ms, which is the largest single
            // saving available in the gate. It was checked for the failure that would matter: editing
            // project-words.txt or cspell.jsonc invalidates the cache and every file is re-examined, so
            // it cannot report success from a stale result after the rules change.
            args: &["--no-progress", "--gitignore", "--cache", "**"],
        },
    },
    Step {
        name: "clippy",
        needs_node_tooling: false,
        action: Action::Spawn {
            program: "cargo",
            // The lints themselves live in [workspace.lints]; `-D warnings` is what turns the warnings
            // they produce into a failure here without making the editor shout while code is half
            // written.
            args: &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        },
    },
    Step {
        name: "build",
        needs_node_tooling: false,
        action: Action::Spawn {
            program: "cargo",
            args: &["build", "--workspace", "--all-targets"],
        },
    },
    Step {
        name: "wasm",
        needs_node_tooling: false,
        action: Action::Spawn {
            program: "cargo",
            // The core is asked to stay free of terminal and command-line assumptions so it can back
            // a WebAssembly build later, and this is what turns that from a claim in a document into
            // something the compiler refuses to let through. The target installs itself via
            // rust-toolchain.toml, so this needs no setup.
            args: &[
                "check",
                "-p",
                "monospace-core",
                "-p",
                "monospace-description",
                "-p",
                "monospace-diagram",
                "-p",
                "monospace-editing",
                "-p",
                "monospace-glyph-sets",
                "-p",
                "monospace-wasm",
                "--target",
                "wasm32-unknown-unknown",
            ],
        },
    },
    Step {
        name: "types",
        needs_node_tooling: true,
        action: Action::Spawn {
            program: "node_modules/.bin/tsc",
            // The wasm slice's example typechecked against its hand-written facade, so the
            // `typescript` devDependency is exercised by the gate rather than landing unused:
            // a facade edit the example no longer compiles against fails here, in the open,
            // instead of in a consumer's build. Executing the example against the built
            // module is #455's smoke test, not this step's claim.
            args: &["-p", "crates/monospace-wasm/tsconfig.json"],
        },
    },
    Step {
        name: "test",
        needs_node_tooling: false,
        action: Action::Spawn {
            program: "cargo",
            // This also runs the doctests, so there is no separate step for them.
            args: &["test", "--workspace"],
        },
    },
    Step {
        name: "doc",
        needs_node_tooling: false,
        action: Action::Spawn {
            program: "cargo",
            // The rustdoc lints are set to "deny" in [workspace.lints.rustdoc], so a broken intra-doc
            // link fails here on its own; unlike clippy, this step needs no -D flag.
            args: &["doc", "--workspace", "--no-deps"],
        },
    },
    Step {
        name: "render",
        needs_node_tooling: false,
        // This is what stops a picture in a document from lying: it re-renders every description a
        // tracked Markdown file carries and fails where the picture beside it has moved. It sits
        // last because it builds and runs the workspace's own binary, so it belongs with the steps
        // that compile rather than with the ones that read text.
        action: Action::Here(render::check),
    },
];

/// The steps of the gate that can fix what they find, in the order they must run.
///
/// Unlike `GATE`, order here is not presentation: these steps mutate the same files, so a later
/// step can undo or redo what an earlier one wrote. Content formatters run first, `editorconfig`
/// after them because it owns files none of the others touch (`LICENSE`, the TOML files, the
/// dotfiles) and otherwise only confirms what the earlier steps already left clean, `eol` after
/// every file-writing formatter because the ending of a line is the last thing a byte should be
/// decided on, and `hooks` last because it updates the Git index mode once hook bytes are settled.
///
/// `clippy` and `cspell` have no entry: `cspell` cannot fix a spelling at all, and `clippy --fix`
/// can rewrite code in ways that need a human to read the diff, which does not fit a command meant
/// to run unattended. `cargo clippy --fix` covers that case instead; see CONTRIBUTING.md.
const FIX: &[Step] = &[
    Step {
        name: "fmt",
        needs_node_tooling: false,
        action: Action::Spawn {
            program: "cargo",
            args: &["fmt", "--all"],
        },
    },
    Step {
        name: "render",
        needs_node_tooling: false,
        // Ahead of the Markdown formatters, so that whatever it writes into a fence is theirs to
        // normalize rather than the other way round. It qualifies as a fixer by one test: a picture's one
        // right answer is what its description renders.
        action: Action::Here(render::fix),
    },
    Step {
        name: "prettier",
        needs_node_tooling: true,
        action: Action::Spawn {
            program: "node_modules/.bin/prettier",
            args: &["--write", "--ignore-unknown", "."],
        },
    },
    Step {
        name: "markdownlint",
        needs_node_tooling: true,
        action: Action::Spawn {
            program: "node_modules/.bin/markdownlint-cli2",
            args: &["--fix"],
        },
    },
    Step {
        name: "editorconfig",
        needs_node_tooling: true,
        action: Action::Spawn {
            program: "node_modules/.bin/editorconfig-checker",
            args: &["-fix"],
        },
    },
    Step {
        name: "eol",
        needs_node_tooling: false,
        // It sits beside `editorconfig` rather than inside it, after every file-writing formatter
        // and ahead of `hooks`. `editorconfig-checker` reads the same rule, so this is
        // belt-and-braces rather than the only reach, and it is asked which files Git would stage
        // in CRLF and which of those are text at all; every step above this one writes file bytes,
        // so the ending of a line is settled before `hooks` updates index modes.
        action: Action::Here(eol::fix),
    },
    Step {
        name: "hooks",
        needs_node_tooling: false,
        // Runs last because it repairs the Git index mode after every file-writing fixer (including
        // `eol`) has settled the hook bytes on disk.
        action: Action::Here(hooks::fix),
    },
];

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);

    match args.next().as_deref() {
        Some("check") => run_gate(args),
        Some("fix") => run_fix(args),
        Some("verify") => run_verify(args),
        Some("setup") => run_setup(args),
        Some("render") => render::run(args),
        Some("change") => change::run(args),
        Some("pr") => pr::run(args),
        None | Some("help" | "--help" | "-h") => {
            print_usage();
            ExitCode::SUCCESS
        }
        Some(unknown) => {
            eprintln!("xtask: unknown command `{unknown}`\n");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

/// Runs the selected steps of the gate (or every step when none are named) and reports which ones
/// failed.
///
/// All selected steps run even after one fails. A gate that stops at the first problem turns one
/// broken commit into several round trips, and the steps here are cheap enough that finishing is
/// free.
fn run_gate(args: impl Iterator<Item = String>) -> ExitCode {
    let names: Vec<String> = args.collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let selected = match select_steps(&name_refs) {
        Ok(steps) => steps,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };

    let root = workspace_root();

    if needs_node_tooling(&selected)
        && let Err(problem) = node_tooling_state(&root)
    {
        report_stale_tooling(
            &problem,
            "Nothing was checked. Running only the Rust steps would print a passing summary for \
             half a gate, which is worse than refusing to start.",
        );
        return ExitCode::FAILURE;
    }

    if run_gate_steps(&root, &selected) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Runs the selected gate steps and prints their summary, returning whether all passed.
fn run_gate_steps(root: &Path, selected: &[&Step]) -> bool {
    if selected.len() < GATE.len() {
        println!("{}", partial_opening(selected));
    }

    let mut failed = Vec::new();

    for step in selected {
        println!("\n--- {} ---", step.name);
        if !run(root, step) {
            failed.push(step.name);
        }
    }

    match gate_summary(selected, &failed) {
        Ok(summary) => {
            println!("\n{summary}");
            true
        }
        Err(summary) => {
            eprintln!("\n{summary}");
            false
        }
    }
}

/// Runs every step in `FIX`, in order, and reports which ones still have something left to fix by
/// hand.
///
/// Steps run in sequence and each is given the chance to run even if an earlier one still has
/// unfixed issues: a step's exit code reports what it could not fix automatically, not a broken
/// intermediate state, so there is nothing later steps need protecting from. Run `cargo xtask
/// check` afterward to see the full picture, including `clippy` and `cspell`, which this command
/// does not touch.
fn run_fix(args: impl Iterator<Item = String>) -> ExitCode {
    let names: Vec<String> = args.collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    if let Err(problem) = validate_fix_args(&name_refs) {
        eprintln!("{problem}");
        return ExitCode::FAILURE;
    }

    let root = workspace_root();

    if let Err(problem) = node_tooling_state(&root) {
        report_stale_tooling(
            &problem,
            "Nothing was fixed. Running only the Rust steps would leave the Node-owned files \
             untouched without saying so.",
        );
        return ExitCode::FAILURE;
    }

    if run_fix_steps(&root) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Runs every fixer in `FIX` and prints the summary, returning whether every fixer ran clean.
fn run_fix_steps(root: &Path) -> bool {
    let mut remaining = Vec::new();

    for step in FIX {
        println!("\n--- {} ---", step.name);
        if !run(root, step) {
            remaining.push(step.name);
        }
    }

    if remaining.is_empty() {
        println!("\nall {} fixers ran clean", FIX.len());
        return true;
    }

    eprintln!(
        "\n{} of {} fixers still have something to fix by hand: {}",
        remaining.len(),
        FIX.len(),
        remaining.join(", ")
    );
    false
}

/// Runs `fix` followed by the full `check` gate, checking Node tooling state once upfront.
///
/// Only missing or stale Node tooling short-circuits `verify` so the setup notice is not printed
/// twice. If a fixer leaves errors it cannot repair automatically, `check` still runs afterward so
/// every remaining failure is surfaced in one pass, and `verify` exits non-zero if either phase
/// failed.
fn run_verify(args: impl Iterator<Item = String>) -> ExitCode {
    let names: Vec<String> = args.collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    if let Err(problem) = validate_verify_args(&name_refs) {
        eprintln!("{problem}");
        return ExitCode::FAILURE;
    }

    let root = workspace_root();
    let all_steps: Vec<&Step> = GATE.iter().collect();

    if verify_with(
        node_tooling_state(&root),
        || run_fix_steps(&root),
        || run_gate_steps(&root, &all_steps),
    ) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Coordinates the `verify` phases around a single Node tooling freshness check.
fn verify_with(
    tooling: Result<(), String>,
    run_fix: impl FnOnce() -> bool,
    run_check: impl FnOnce() -> bool,
) -> bool {
    if let Err(problem) = tooling {
        report_stale_tooling(
            &problem,
            "Nothing was fixed or checked. Install the pinned Node tooling before running verify.",
        );
        return false;
    }

    let fix_ok = run_fix();
    let check_ok = run_check();
    fix_ok && check_ok
}

/// Prints the standard refusal when `node_modules` is missing or out of date.
fn report_stale_tooling(problem: &str, consequence: &str) {
    eprintln!("{problem}");
    eprintln!();
    eprintln!("    Run `cargo xtask setup` and try again.");
    eprintln!();
    eprintln!("{consequence}");
}

/// Runs one step from the workspace root, returning whether it succeeded.
fn run(root: &Path, step: &Step) -> bool {
    match step.action {
        Action::Spawn { program, args } => {
            let program = program_path(root, program);

            match Command::new(&program).args(args).current_dir(root).status() {
                Ok(status) => status.success(),
                Err(error) => {
                    eprintln!("xtask: could not run `{}`: {error}", program.display());
                    false
                }
            }
        }
        Action::Here(function) => function(root),
    }
}

/// Prints what went wrong, the way a subprocess step would, and answers whether it passed.
///
/// An `Action::Here` step owns its own failure message and has no exit code to hand back, so this is
/// where its `Result` becomes the boolean `run` asks for. It lives beside `run` because that is the
/// contract being adapted to, and it is shared because `render`, `eol`, `numbering` and `spec` all
/// need it and none should grow a copy. `Ok` carries whatever the step wants to report and nothing
/// is done with it: the answer is the boolean.
pub(crate) fn report_failure<T>(outcome: Result<T, String>) -> bool {
    match outcome {
        Ok(_) => true,
        Err(message) => {
            eprintln!("{message}");
            false
        }
    }
}

/// The other adapter between a `Result` and what `main` hands back: a command's answer rather than a
/// step's.
///
/// It is here rather than in either command's module because there are three of them and a verb that
/// failed has said what was wrong already — the message is the whole report.
pub(crate) fn to_exit_code<T>(outcome: Result<T, String>) -> ExitCode {
    match outcome {
        Ok(_) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// Resolves a step's executable, following the rule a shell already uses: a bare name is looked up
/// on `PATH`, and anything containing a separator is a path relative to the workspace root.
///
/// The relative form is how the npm-installed tools under `node_modules/.bin` are reached. On
/// Windows npm ships those as a shell script alongside `.cmd` and `.ps1` shims, and `Command::new`
/// does not apply `PATHEXT` to an explicit path the way it would to a bare name, so the `.cmd` has
/// to be spelled out.
fn program_path(root: &Path, program: &str) -> PathBuf {
    if !program.contains('/') {
        return PathBuf::from(program);
    }

    let path = root.join(program);
    if cfg!(windows) {
        path.with_extension("cmd")
    } else {
        path
    }
}

/// Installs the Node tooling exactly as `package-lock.json` describes it.
fn run_setup(args: impl Iterator<Item = String>) -> ExitCode {
    let names: Vec<String> = args.collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    if let Err(problem) = validate_setup_args(&name_refs) {
        eprintln!("{problem}");
        return ExitCode::FAILURE;
    }

    let root = workspace_root();
    let step = Step {
        name: "setup",
        needs_node_tooling: false,
        action: Action::Spawn {
            program: NPM,
            // `npm ci` installs strictly from the lockfile and deletes anything that does not belong,
            // so two machines end up with the same tree. `npm install` would quietly rewrite the
            // lockfile instead, which is the opposite of what a pinned setup wants.
            args: &["ci"],
        },
    };

    println!("--- {} ---", step.name);
    if !run(&root, &step) {
        eprintln!(
            "\nxtask: `{NPM} ci` failed. If it was not found at all, install Node first; the \
             version this project expects is in .nvmrc."
        );
        return ExitCode::FAILURE;
    }

    // Record which lockfile this tree was installed from. `cargo xtask check` compares against this
    // copy rather than against timestamps, so the answer survives a checkout or a rebase.
    if let Err(error) = fs::copy(root.join("package-lock.json"), installed_lockfile(&root)) {
        eprintln!(
            "\nxtask: the tooling installed, but recording the lockfile failed: {error}\n\
             The gate will keep asking for setup until this succeeds."
        );
        return ExitCode::FAILURE;
    }

    println!("\nNode tooling installed");
    ExitCode::SUCCESS
}

/// Where `setup` records the lockfile it installed from.
///
/// It lives inside `node_modules` so that it shares that directory's lifetime: `npm ci` deletes the
/// tree before reinstalling, and this record goes with it.
fn installed_lockfile(root: &Path) -> PathBuf {
    root.join("node_modules")
        .join(".monospace-installed-lockfile.json")
}

/// Checks that the Node tooling is installed and matches `package-lock.json`.
///
/// The comparison is by content, not by timestamp. Git rewrites `package-lock.json` on checkout even
/// when its content is identical, so comparing modification times reported a stale tree after every
/// branch switch and every step of a rebase — a false alarm that costs a reinstall to clear and
/// teaches people to ignore the message. Content answers the question actually being asked, and
/// reading two files of about 128 KB costs nothing measurable next to the checks that follow.
fn node_tooling_state(root: &Path) -> Result<(), String> {
    let lockfile = root.join("package-lock.json");
    let installed = installed_lockfile(root);

    if !installed.exists() {
        return Err(format!(
            "xtask: the Node tooling is not installed.\n\n    {} does not exist.",
            installed.display()
        ));
    }

    if read_file(&lockfile)? != read_file(&installed)? {
        return Err(format!(
            "xtask: the installed Node tooling does not match the lockfile.\n\n    {} has changed since it was installed.",
            lockfile.display()
        ));
    }

    Ok(())
}

/// Contents of `path`, or a message naming the file that could not be read.
fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("xtask: could not read {}: {error}", path.display()))
}

/// The repository root, derived from this crate's own location rather than from the current
/// directory, so that every step runs against the same paths no matter where it was invoked from.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the xtask crate always sits one level below the workspace root")
        .to_path_buf()
}

/// Rejects any argument passed to `cargo xtask fix`.
fn validate_fix_args(args: &[&str]) -> Result<(), String> {
    if args.is_empty() {
        return Ok(());
    }
    Err(format!(
        "xtask: `fix` takes no arguments. It runs all {} fixers in order.",
        FIX.len()
    ))
}

/// Rejects any argument passed to `cargo xtask verify`.
fn validate_verify_args(args: &[&str]) -> Result<(), String> {
    if args.is_empty() {
        return Ok(());
    }
    Err("xtask: `verify` takes no arguments. It runs `fix`, then `check`.".to_string())
}

/// Rejects any argument passed to `cargo xtask setup`.
fn validate_setup_args(args: &[&str]) -> Result<(), String> {
    if args.is_empty() {
        return Ok(());
    }
    Err("xtask: `setup` takes no arguments.".to_string())
}

/// Command overview printed by `cargo xtask help` and on unknown commands.
fn usage_text() -> String {
    format!(
        "Repository automation for Monospace.\n\
         \n\
         Usage: cargo xtask <command>\n\
         \n\
         Commands:\n  \
         check [step...]  Run the quality gate, or only the named steps\n                   \
         steps: {}\n  \
         fix              Run every step of the gate that can fix what it finds\n  \
         verify           Run `fix`, then the full `check` gate\n  \
         setup            Install the Node tooling the gate needs, from package-lock.json\n  \
         render           Regenerate the pictures tracked Markdown files carry\n  \
         change           Open, switch to, or report on a change's branch; `cargo xtask change help` lists its verbs\n  \
         pr               Prepare and open a pull request; `cargo xtask pr help` lists its verbs\n  \
         help             Show this message\n",
        gate_step_names()
    )
}

fn print_usage() {
    print!("{}", usage_text());
}

/// All gate step names in `GATE` order, separated by commas.
fn gate_step_names() -> String {
    GATE.iter()
        .map(|step| step.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Validates and orders a gate step selection.
///
/// An empty list selects all of `GATE`. Otherwise every name must belong to `GATE`; unknown names
/// fail before any step runs, with a dedicated message when the name belongs to `FIX`. The
/// returned slice follows `GATE` order and runs each selected step once.
fn select_steps(names: &[&str]) -> Result<Vec<&'static Step>, String> {
    if names.is_empty() {
        return Ok(GATE.iter().collect());
    }

    for &name in names {
        if !GATE.iter().any(|step| step.name == name) {
            if FIX.iter().any(|step| step.name == name) {
                return Err(format!(
                    "xtask: `{name}` is a fixer, not a step of the gate. `cargo xtask fix` runs \
                     it."
                ));
            }
            return Err(format!(
                "xtask: `{name}` is not a step of the gate.\nThe steps are: {}.",
                gate_step_names()
            ));
        }
    }

    Ok(GATE
        .iter()
        .filter(|step| names.contains(&step.name))
        .collect())
}

/// Whether any step in `steps` requires the pinned Node tooling under `node_modules/`.
fn needs_node_tooling(steps: &[&Step]) -> bool {
    steps.iter().any(|step| step.needs_node_tooling)
}

/// Opening line printed before the first step of a partial gate run.
fn partial_opening(selected: &[&Step]) -> String {
    let names: Vec<_> = selected.iter().map(|step| step.name).collect();
    format!(
        "running {} of {} steps: {}",
        selected.len(),
        GATE.len(),
        names.join(", ")
    )
}

/// Closing report for a gate run: `Ok` when every selected step passed, `Err` when any failed.
fn gate_summary(selected: &[&Step], failed: &[&str]) -> Result<String, String> {
    let partial = selected.len() < GATE.len();
    if failed.is_empty() {
        if !partial {
            return Ok(format!("all {} checks passed", GATE.len()));
        }
        let not_run: Vec<_> = GATE
            .iter()
            .filter(|step| !selected.iter().any(|chosen| chosen.name == step.name))
            .map(|step| step.name)
            .collect();
        return Ok(format!(
            "{} of {} checks passed; {} not run: {}\n\
             This was not the gate. Run `cargo xtask check` with no arguments before committing.",
            selected.len(),
            GATE.len(),
            not_run.len(),
            not_run.join(", ")
        ));
    }

    if partial {
        Err(format!(
            "{} of {} selected checks failed: {}",
            failed.len(),
            selected.len(),
            failed.join(", ")
        ))
    } else {
        Err(format!(
            "{} of {} checks failed: {}",
            failed.len(),
            GATE.len(),
            failed.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_names_select_every_step() {
        let selected = select_steps(&[]).expect("empty selection should succeed");
        let names: Vec<_> = selected.iter().map(|step| step.name).collect();
        let expected: Vec<_> = GATE.iter().map(|step| step.name).collect();
        assert_eq!(names, expected);
    }

    #[test]
    fn names_run_in_gate_order_whatever_the_order_typed() {
        let selected = select_steps(&["specs", "prettier"]).expect("valid step names");
        let names: Vec<_> = selected.iter().map(|step| step.name).collect();
        assert_eq!(names, vec!["prettier", "specs"]);
    }

    #[test]
    fn a_name_typed_twice_runs_once() {
        let selected = select_steps(&["specs", "specs"]).expect("duplicate valid step name");
        let names: Vec<_> = selected.iter().map(|step| step.name).collect();
        assert_eq!(names, vec!["specs"]);
    }

    #[test]
    fn an_unknown_name_is_refused_with_the_steps() {
        let error = select_steps(&["spec"])
            .map(|_| ())
            .expect_err("unknown step name should fail");
        assert_eq!(
            error,
            format!(
                "xtask: `spec` is not a step of the gate.\nThe steps are: {}.",
                gate_step_names()
            )
        );
    }

    #[test]
    fn a_fixer_name_points_at_fix() {
        let error = select_steps(&["eol"])
            .map(|_| ())
            .expect_err("fixer-only name should fail");
        assert_eq!(
            error,
            "xtask: `eol` is a fixer, not a step of the gate. `cargo xtask fix` runs it."
        );
    }

    #[test]
    fn only_node_backed_steps_need_the_node_tooling() {
        let rust_and_here = select_steps(&["clippy", "build", "test", "specs"]).unwrap();
        assert!(!needs_node_tooling(&rust_and_here));

        for node_step in [
            "prettier",
            "markdownlint",
            "mermaid",
            "editorconfig",
            "cspell",
            "types",
        ] {
            let single = select_steps(&[node_step]).unwrap();
            assert!(
                needs_node_tooling(&single),
                "{node_step} needs Node tooling"
            );
        }

        let mixed = select_steps(&["clippy", "prettier"]).unwrap();
        assert!(needs_node_tooling(&mixed));
    }

    #[test]
    fn a_partial_run_says_what_it_did_not_run() {
        let selected = select_steps(&["specs", "prettier", "markdownlint", "cspell"]).unwrap();
        assert_eq!(
            partial_opening(&selected),
            format!(
                "running 4 of {} steps: prettier, markdownlint, specs, cspell",
                GATE.len()
            )
        );
        assert_eq!(
            gate_summary(&selected, &[]).unwrap(),
            format!(
                "4 of {} checks passed; {} not run: fmt, mermaid, editorconfig, hooks, numbering, \
                 clippy, build, wasm, types, test, doc, render\n\
                 This was not the gate. Run `cargo xtask check` with no arguments before \
                 committing.",
                GATE.len(),
                GATE.len() - 4
            )
        );

        let two = select_steps(&["specs", "cspell"]).unwrap();
        assert_eq!(
            gate_summary(&two, &["cspell"]).unwrap_err(),
            "1 of 2 selected checks failed: cspell"
        );

        let all = select_steps(&[]).unwrap();
        assert_eq!(
            gate_summary(&all, &[]).unwrap(),
            format!("all {} checks passed", GATE.len())
        );
        assert_eq!(
            gate_summary(&all, &["fmt"]).unwrap_err(),
            format!("1 of {} checks failed: fmt", GATE.len())
        );
    }

    #[test]
    fn the_usage_lists_the_steps_the_gate_has() {
        let usage = usage_text();
        assert!(
            usage.contains("  check [step...]  Run the quality gate, or only the named steps\n"),
            "{usage}"
        );
        assert!(
            usage.contains(&format!(
                "                   steps: {}\n",
                gate_step_names()
            )),
            "{usage}"
        );
        assert!(
            usage.contains("  verify           Run `fix`, then the full `check` gate\n"),
            "{usage}"
        );
    }

    #[test]
    fn fix_verify_and_setup_take_no_arguments() {
        assert!(validate_fix_args(&[]).is_ok());
        assert_eq!(
            validate_fix_args(&["eol"]).unwrap_err(),
            format!(
                "xtask: `fix` takes no arguments. It runs all {} fixers in order.",
                FIX.len()
            )
        );

        assert!(validate_verify_args(&[]).is_ok());
        assert_eq!(
            validate_verify_args(&["prettier"]).unwrap_err(),
            "xtask: `verify` takes no arguments. It runs `fix`, then `check`."
        );

        assert!(validate_setup_args(&[]).is_ok());
        assert_eq!(
            validate_setup_args(&["extra"]).unwrap_err(),
            "xtask: `setup` takes no arguments."
        );
    }

    #[test]
    fn verify_short_circuits_only_when_node_tooling_is_stale() {
        let mut ran_fix = false;
        let mut ran_check = false;

        let ok = verify_with(
            Err("stale".to_string()),
            || {
                ran_fix = true;
                true
            },
            || {
                ran_check = true;
                true
            },
        );

        assert!(!ok);
        assert!(!ran_fix);
        assert!(!ran_check);
    }

    #[test]
    fn verify_runs_check_even_when_fix_leaves_unfixable_errors() {
        let mut ran_fix = false;
        let mut ran_check = false;

        let ok = verify_with(
            Ok(()),
            || {
                ran_fix = true;
                false
            },
            || {
                ran_check = true;
                true
            },
        );

        assert!(!ok, "verify must fail when fix failed");
        assert!(ran_fix);
        assert!(ran_check, "check must still run after a fix failure");
    }

    #[test]
    fn verify_reports_check_failure_and_full_success() {
        assert!(!verify_with(Ok(()), || true, || false));
        assert!(verify_with(Ok(()), || true, || true));
    }

    #[test]
    fn gate_and_fix_step_names_are_unique() {
        let gate_names: Vec<&str> = GATE.iter().map(|step| step.name).collect();
        let mut unique_gate = gate_names.clone();
        unique_gate.sort_unstable();
        unique_gate.dedup();
        assert_eq!(gate_names.len(), unique_gate.len());

        let fix_names: Vec<&str> = FIX.iter().map(|step| step.name).collect();
        let mut unique_fix = fix_names.clone();
        unique_fix.sort_unstable();
        unique_fix.dedup();
        assert_eq!(fix_names.len(), unique_fix.len());
    }

    #[test]
    fn every_fixer_except_eol_is_a_gate_step() {
        for step in FIX {
            if step.name == "eol" {
                continue;
            }
            assert!(
                GATE.iter().any(|gate_step| gate_step.name == step.name),
                "fixer `{}` has no matching step in GATE",
                step.name
            );
        }
    }
}
