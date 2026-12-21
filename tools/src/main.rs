//! The developer tools of the CursorPie repository, run as `cargo tools <command>`.
//!
//! This is a separate crate of the workspace (not an `example`, not a `bin` of the app) so that
//! nothing here is ever shipped with, or built into, CursorPie, and so that `cargo test` of the app
//! does not run it by accident. `cargo tools` is an alias from `.cargo/config.toml` for
//! `cargo run --quiet --package cursorpie-tools --`.
//!
//! | Command | Module | What it does |
//! |---|---|---|
//! | `ci` | `ci.rs` | runs every check the CI workflow runs |
//! | `check` | `bump.rs` | `Cargo.toml`, `Cargo.lock` and `CHANGELOG.md` agree |
//! | `bump` | `bump.rs` | raises the version and prepares the changelog |
//! | `release` | `release.rs` | releases to GitHub and crates.io in one command, `status`, `resume` |
//! | `hooks` | `hooks.rs` | turns the Git hooks of `.githooks/` on or off |
//! | `commit-msg` | `commit_msg.rs` | checks a commit message |
//! | `diag` | `diag.rs` | reads a debug log of the app (`CURSORPIE_DEBUG=1`) and says where the chain broke |
//! | `log` | `logview.rs` | other views of a debug log: `summary`, `timeline`, `grep`, `slow`, `diff`, `follow`, `report` |
//! | `diag-lint` | `lint.rs` | checks the log lines in `src/` against the rules and against what the analyzer reads |
//! | `clean-logs` | `clean.rs` | deletes old debug logs |
//! | `zip` | `zip.rs` | packs the project into a `.zip`, excluding `target/`, `.git/`, files larger than 10 MiB, video formats and `.gif` files |
//! | `info` | `info.rs` | prints the facts a bug report needs (OS, session, tool versions) |
//! | `install` | `install.rs` | Linux, any distribution: installs the libraries, builds and installs CursorPie |
//! | `user` | `user.rs` | starts the release build with an empty home folder (what a person who has just installed CursorPie sees), and keeps named test users like a Unix system: `add`, `del`, `list`, `run`, `reset`, `rename`, `path`, `info` |
//! | `kanban` | `kanban.rs` | the work board kept in Git: Backlog, In Progress, Done, In Evaluation |
//!
//! The tools use only the standard library, so they build in seconds and work on every OS the
//! project supports. Each one keeps its decisions in pure functions with unit tests; this file
//! only reads the command line and hands over. The rules the tools enforce are written in
//! `CONTRIBUTING.md`.

mod bump;
mod ci;
mod clean;
mod commit_msg;
mod diag;
mod diagseal;
mod git;
mod hooks;
mod info;
mod install;
mod kanban;
mod lint;
mod logview;
mod release;
mod sha256;
mod stamp;
mod user;
mod zip;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The usage text.
const USAGE: &str = r#"CursorPie developer tools. Run them as `cargo tools <command>`.

Commands:
  ci [--quick] [--force]       run the checks CI runs (format, clippy, tests, docs, Windows backend,
                               version files, browser extension tests on jsdom); --quick runs only
                               the ones that take seconds. A step that already passed on exactly
                               these files (SHA-256 of their content) is not run again; --force
                               runs every step anyway
  check [--tag vX.Y.Z]         verify that Cargo.toml, Cargo.lock and CHANGELOG.md agree
                               (with --tag: and that the tag is the release they describe)
  bump <patch|minor|major> [--dry-run] [--commit] [--any-branch] [--since REV]
                               raise the version and prepare the changelog

      patch   fixes only                                0.3.0 -> 0.3.1
      minor   new or changed behavior                   0.3.1 -> 0.4.0
      major   breaking change, or the first stable      0.4.0 -> 1.0.0

      --dry-run      show what would change and change nothing
      --commit       commit as "Release X.Y.Z" and tag vX.Y.Z (needs a clean working tree and the
                     main branch; never pushes)
      --any-branch   allow --commit on a branch other than main
      --since REV    take the changelog from the commits after REV (default: the last v* tag)

  release <patch|minor|major> [-m MESSAGE] [--dry-run]
                               commit (with -m), run ci, publish diag/ when new, bump and tag, push
                               to GitHub, publish to crates.io, check both. Cannot be undone
  release status               do GitHub and crates.io have this version? exit code 1 if not
  release resume [--dry-run]   finish a release that stopped: push the tag, publish what is missing
  diag-seal                    after `cargo publish -p cursorpie-diag`: record what was published, so
                               `check` notices a change to diag/ that still has the published version
  hooks <install|uninstall>    turn the Git hooks of .githooks/ on or off for this clone
  commit-msg <FILE>            check a commit message file (the commit-msg hook calls this)
  diag [FILE]                  read a debug log of the app (start it with CURSORPIE_DEBUG=1) and say
                               where positions stop agreeing; default: the newest log
  log <view> [...]             other ways to read a debug log (default: the newest log)
      summary [FILE]             lines, threads and how often each event was written; names a flood
      timeline [FILE]            one row per press: hold timer, UI lag, window asked and seen
      grep PATTERN [FILE]        the lines of `cat`, `cat:event` or `:event` as readable text
                                 [--field NAME=VALUE] [--after S] [--before S] [--limit N] [--raw]
      slow [--ms N] [FILE]       the timed steps that took N ms or more (default 50), slowest first
      diff BEFORE AFTER          what a change did: findings gone, findings new, events that changed
      follow [FILE]              print the lines of a run that is still going (Ctrl-C to stop)
      report [FILE]              facts and verdict as text to paste into a bug report
  diag-lint                    check the log lines in src/ against the rules of docs/DEBUGGING.md and
                               against what the analyzer reads (part of `ci --quick`)
  clean-logs [--keep N] [--older-than DAYS] [--all] [--dir PATH] [--dry-run]
                               delete old debug logs of the app (default: keep the newest 3)
  zip [-o FILE] [--list] [--no-git]
                               pack the project into a .zip without target/, .git/, files larger
                               than 10 MiB, common video formats or .gif files; --list uses the same
                               filters (default file: NAME-VERSION.zip next to the project folder)
  info                         print the facts a bug report needs: OS, session, tool versions
  install [options]            Linux: install the libraries the build needs with the package manager of
                               your distribution, build CursorPie and install it (default under ~/.local)
      --user | --system | --prefix DIR   where the files go: ~/.local, /usr/local or DIR
      --pm NAME                  package manager (apt, dnf, pacman, zypper, apk, xbps, emerge) for a
                                 distribution the tool does not know; the distribution is read from
                                 /etc/os-release, also through ID_LIKE
      --no-deps | --deps-only    skip the packages | only install the packages
      --no-build                 install the target/release/cursorpie that is already built
      --udev | --no-udev         install the udev rule of Wayland sessions (default: on Wayland)
      -y, --yes                  do not ask before each command
      --dry-run                  print every step and do none of them
  user [options] [-- APP ARGS]
                               start CursorPie the way a person who has just installed it meets it:
                               the release build, with a new empty home folder (target/user/home),
                               so there is no config, no profiles and the welcome guide opens. Your own
                               home folder and settings are not touched; `cargo run` is the program as
                               you know it, this is the program as a new user does
      --keep                     do not empty the new user's folder first: the same user, a day later
      --clean                    remove the new user's folder and stop
      --debug                    build and start the debug build (compiles faster, runs slower)
      --no-build                 start the program that is already built
      --dir PATH                 another folder for the new user (only ever emptied when this tool made it)
      --ignore-running           start even if a copy of CursorPie is running (it will hand over and exit)
      --dry-run                  print what would be done and do none of it
      -- ARGS                    everything after -- goes to CursorPie itself
  user COMMAND NAME            named test users, like a Unix system: people who are not new (a month of
                               use, a big configuration, a copy of your own data). Each lives in
                               target/accounts/NAME and keeps its data between runs
      add NAME [--from USER | --from-me | --config FILE] [--note TEXT]
                                 make a user: empty, or with a copy of another user's data, of your own
                                 data folder, or with FILE as its config.json (aliases: useradd)
      del NAME... | --all        remove users and their data (aliases: rm, userdel)
      list                       who there is: made, last run, runs, data (alias: ls)
      run NAME [--fresh]         start the program as that user; --fresh empties its data first;
                                 takes --debug, --no-build, --ignore-running, -- ARGS (alias: su)
      reset NAME                 empty the user's data and keep the user
      rename OLD NEW             give a user another name (alias: mv)
      path NAME [--support]      print the home folder, or the data folder, for scripts
      info NAME                  what is known about the user and what its data holds (aliases: id, show)
      --accounts DIR             another folder for the users
      --dry-run                  print what would be done and do none of it (every command takes it)
  kanban [command]             the work board of the project, kept in Git (kanban/): columns Backlog,
                               In Progress, Done and In Evaluation. No command prints the board
      list [STATUS]              print the board, or one column of it
      show ID                    print one card with its notes
      add TITLE [--status S] [--owner NAME] [--note TEXT]
                                 add a card (default status: backlog, default owner: git user.name)
      move ID STATUS             move a card to another column; the move is written in its notes
      note ID TEXT               append a dated note to a card
      rm ID                      delete a card
      board                      write kanban/BOARD.md (four tables) again from the cards
      check                      the cards can be read and BOARD.md is up to date (part of
                                 `ci --quick`)
      STATUS is backlog, in-progress, done or in-evaluation. add, move, note and rm take --commit:
      commit the change to kanban/ and nothing else
  help                         show this text

Rules and workflow: CONTRIBUTING.md, sections "Development workflow" and "Releasing"."#;

/// What the user asked for.
#[derive(Debug, PartialEq, Eq)]
enum Task {
    /// Print the usage.
    Help,
    /// Run the CI checks, or only the quick ones; `force` runs the steps that already passed too.
    Ci { quick: bool, force: bool },
    /// Verify that the version files agree, and optionally that a tag matches them.
    Check { tag: Option<String> },
    /// Raise the version.
    Bump(bump::Level, bump::Options),
    /// Release to GitHub and crates.io.
    Release(release::Action),
    /// Record the published state of `diag/`.
    DiagSeal,
    /// Turn the Git hooks on or off.
    Hooks(hooks::Action),
    /// Check the commit message in a file.
    CommitMsg(PathBuf),
    /// Read a debug log of the app: the file, or the newest one.
    Diag(Option<PathBuf>),
    /// Another view of a debug log (summary, timeline, grep, ...).
    Log(logview::Options),
    /// Check the log lines in `src/`.
    DiagLint,
    /// Delete old debug logs.
    CleanLogs(clean::Options),
    /// Pack the project into a zip file.
    Zip(zip::Options),
    /// Print the facts a bug report needs.
    Info,
    /// Install the libraries, build and install CursorPie (Linux).
    Install(install::Options),
    /// Start the program as a new user.
    User(user::Options),
    /// Work with the kanban board.
    Kanban(kanban::Command),
}

/// Reads the arguments after the program name. `-h` or `--help` anywhere asks for the usage.
fn parse_command<I: IntoIterator<Item = String>>(args: I) -> Result<Task, String> {
    let args: Vec<String> = args.into_iter().collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(Task::Help);
    }
    let Some((name, rest)) = args.split_first() else {
        return Ok(Task::Help);
    };
    match name.as_str() {
        "help" => Ok(Task::Help),
        "ci" => parse_ci(rest),
        "check" => parse_check(rest),
        "diag-seal" if rest.is_empty() => Ok(Task::DiagSeal),
        "bump" => bump::parse_args(rest.iter().cloned())
            .map(|(level, options)| Task::Bump(level, options)),
        "release" => release::parse_args(rest).map(Task::Release),
        "hooks" => hooks::parse_args(rest).map(Task::Hooks),
        "commit-msg" => match rest {
            [file] => Ok(Task::CommitMsg(PathBuf::from(file))),
            _ => Err("commit-msg needs one argument: the file with the message".into()),
        },
        "diag" => match rest {
            [] => Ok(Task::Diag(None)),
            [file] => Ok(Task::Diag(Some(PathBuf::from(file)))),
            _ => Err("diag takes at most one argument: the log file".into()),
        },
        "log" => logview::parse_args(rest).map(Task::Log),
        "diag-lint" if rest.is_empty() => Ok(Task::DiagLint),
        "diag-lint" => Err("diag-lint takes no arguments".into()),
        "clean-logs" => clean::parse_args(rest).map(Task::CleanLogs),
        "zip" => zip::parse_args(rest).map(Task::Zip),
        "info" if rest.is_empty() => Ok(Task::Info),
        "info" => Err("info takes no arguments".into()),
        "install" => install::parse_args(rest).map(Task::Install),
        "user" => user::parse_args(rest).map(Task::User),
        "kanban" => kanban::parse_args(rest).map(Task::Kanban),
        other => Err(format!("unknown command '{other}'")),
    }
}

/// The arguments of `ci`.
fn parse_ci(args: &[String]) -> Result<Task, String> {
    let mut quick = false;
    let mut force = false;
    for arg in args {
        match arg.as_str() {
            "--quick" => quick = true,
            "--force" => force = true,
            other => return Err(format!("unknown option '{other}' for ci")),
        }
    }
    Ok(Task::Ci { quick, force })
}

/// The arguments of `check`.
fn parse_check(args: &[String]) -> Result<Task, String> {
    let mut tag = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tag" => {
                tag = Some(
                    args.next()
                        .ok_or("--tag needs a tag, such as v0.4.0")?
                        .clone(),
                )
            }
            other => return Err(format!("unknown option '{other}' for check")),
        }
    }
    Ok(Task::Check { tag })
}

/// The repository root. `at_run_time` is the manifest folder cargo reports while it runs the
/// tools (the `tools/` folder), so a target folder shared between two checkouts never sends the
/// tool to the wrong one. The folder the tools were built in is only the fallback for starting
/// the compiled file by hand. The root is the folder above the manifest folder.
fn repo_root(at_run_time: Option<OsString>, built_in: &str) -> PathBuf {
    let manifest: PathBuf = at_run_time.map_or_else(|| built_in.into(), Into::into);
    manifest
        .parent()
        .map_or_else(|| manifest.clone(), Path::to_path_buf)
}

fn main() -> ExitCode {
    let root = repo_root(
        std::env::var_os("CARGO_MANIFEST_DIR"),
        env!("CARGO_MANIFEST_DIR"),
    );
    let task = match parse_command(std::env::args().skip(1)) {
        Ok(task) => task,
        Err(e) => {
            eprintln!("error: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&root, task) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Executes a parsed command.
fn run(root: &Path, task: Task) -> Result<ExitCode, String> {
    match task {
        Task::Help => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Task::Ci { quick, force } => Ok(ci::run(root, quick, force)),
        Task::Check { tag } => bump::run_check(root, tag.as_deref()),
        Task::Bump(level, options) => bump::run(root, level, options),
        Task::Release(action) => release::run(root, &action),
        Task::DiagSeal => diagseal::seal(root).map(|()| ExitCode::SUCCESS),
        Task::Hooks(action) => hooks::run(root, action),
        Task::CommitMsg(file) => commit_msg::run(&file),
        Task::Diag(file) => diag::run(file.as_deref()),
        Task::Log(options) => logview::run(root, &options),
        Task::DiagLint => lint::run(root),
        Task::CleanLogs(options) => clean::run(&options),
        Task::Zip(options) => zip::run(root, &options),
        Task::Info => Ok(info::run(root)),
        Task::Install(options) => install::run(root, &options),
        Task::User(options) => user::run(root, &options),
        Task::Kanban(command) => kanban::run(root, &command),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Task, String> {
        parse_command(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn the_root_is_the_folder_above_the_tools_folder() {
        assert_eq!(
            repo_root(Some("/work/b/tools".into()), "/work/a/tools"),
            Path::new("/work/b"),
            "the run-time folder wins over the build folder"
        );
        assert_eq!(repo_root(None, "/work/a/tools"), Path::new("/work/a"));
    }

    #[test]
    fn commands_are_told_apart() {
        assert_eq!(parse(&[]), Ok(Task::Help));
        assert_eq!(parse(&["help"]), Ok(Task::Help));
        assert_eq!(
            parse(&["bump", "--help"]),
            Ok(Task::Help),
            "help works anywhere"
        );
        assert_eq!(
            parse(&["ci"]),
            Ok(Task::Ci {
                quick: false,
                force: false
            })
        );
        assert_eq!(
            parse(&["ci", "--quick"]),
            Ok(Task::Ci {
                quick: true,
                force: false
            })
        );
        assert_eq!(
            parse(&["ci", "--force", "--quick"]),
            Ok(Task::Ci {
                quick: true,
                force: true
            })
        );
        assert_eq!(parse(&["check"]), Ok(Task::Check { tag: None }));
        assert_eq!(
            parse(&["check", "--tag", "v0.4.0"]),
            Ok(Task::Check {
                tag: Some("v0.4.0".into())
            })
        );
        assert_eq!(
            parse(&["bump", "minor", "--dry-run"]),
            Ok(Task::Bump(
                bump::Level::Minor,
                bump::Options {
                    dry_run: true,
                    ..bump::Options::default()
                }
            ))
        );
        assert_eq!(
            parse(&["commit-msg", ".git/COMMIT_EDITMSG"]),
            Ok(Task::CommitMsg(".git/COMMIT_EDITMSG".into()))
        );
        assert_eq!(parse(&["info"]), Ok(Task::Info));
        assert_eq!(
            parse(&["install"]),
            Ok(Task::Install(install::Options::default()))
        );
        assert!(matches!(
            parse(&["install", "--dry-run", "--pm", "dnf"]),
            Ok(Task::Install(o)) if o.dry_run && o.pm == Some(install::Manager::Dnf)
        ));
        assert!(parse(&["install", "--pm", "nix"]).is_err());
        assert_eq!(
            parse(&["kanban"]),
            Ok(Task::Kanban(kanban::Command::List { status: None }))
        );
        assert_eq!(
            parse(&["kanban", "move", "3", "done"]),
            Ok(Task::Kanban(kanban::Command::Move {
                id: 3,
                status: kanban::Status::Done,
                commit: false
            }))
        );
        assert_eq!(parse(&["user"]), Ok(Task::User(user::Options::default())));
        assert!(matches!(
            parse(&["user", "--keep", "--", "--selftest"]),
            Ok(Task::User(o)) if o.keep && o.app_args == ["--selftest"]
        ));
        assert!(matches!(
            parse(&["user", "add", "ann", "--from-me"]),
            Ok(Task::User(o)) if matches!(o.cmd, user::Cmd::Add { seed: user::Seed::Me, .. })
        ));
        assert!(matches!(
            parse(&["user", "run", "ann", "--fresh", "--", "--selftest"]),
            Ok(Task::User(o)) if o.app_args == ["--selftest"]
                && matches!(o.cmd, user::Cmd::Run { fresh: true, .. })
        ));
        assert!(matches!(parse(&["zip", "--list"]), Ok(Task::Zip(o)) if o.list));
        assert!(matches!(parse(&["clean-logs", "--all"]), Ok(Task::CleanLogs(o)) if o.keep == 0));
        assert_eq!(parse(&["diag"]), Ok(Task::Diag(None)));
        assert_eq!(parse(&["diag-lint"]), Ok(Task::DiagLint));
        assert!(matches!(
            parse(&["log", "timeline"]),
            Ok(Task::Log(o)) if o.view == logview::View::Timeline && o.file.is_none()
        ));
        assert_eq!(
            parse(&["diag", "a.jsonl"]),
            Ok(Task::Diag(Some("a.jsonl".into())))
        );
    }

    #[test]
    fn wrong_arguments_are_errors() {
        assert!(parse(&["deploy"]).is_err());
        assert!(parse(&["ci", "--slow"]).is_err());
        assert!(parse(&["diag-seal", "now"]).is_err());
        assert!(parse(&["check", "--tag"]).is_err());
        assert!(parse(&["check", "v0.4.0"]).is_err());
        assert!(parse(&["bump"]).is_err(), "a level is needed");
        assert!(parse(&["commit-msg"]).is_err());
        assert!(parse(&["commit-msg", "a", "b"]).is_err());
        assert!(parse(&["hooks"]).is_err());
        assert!(parse(&["hooks", "enable"]).is_err());
        assert!(parse(&["diag", "a", "b"]).is_err());
        assert!(parse(&["diag-lint", "x"]).is_err());
        assert!(parse(&["log"]).is_err(), "a view is needed");
        assert!(parse(&["log", "watch"]).is_err());
        assert!(parse(&["info", "x"]).is_err());
        assert!(parse(&["zip", "--fast"]).is_err());
        assert!(parse(&["clean-logs", "--keep"]).is_err());
        assert!(parse(&["user", "--fast"]).is_err());
        assert!(parse(&["user", "--clean", "--keep"]).is_err());
        assert!(parse(&["user", "add"]).is_err(), "a name is needed");
        assert!(
            parse(&["user", "add", "Ann"]).is_err(),
            "a name is lowercase"
        );
        assert!(parse(&["user", "del"]).is_err());
        assert!(parse(&["user", "fly", "ann"]).is_err());
        assert!(parse(&["kanban", "plan"]).is_err());
        assert!(parse(&["kanban", "move", "3"]).is_err());
    }
}
