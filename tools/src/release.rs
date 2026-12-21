//! `cargo tools release`: a whole release in one command, to GitHub and to crates.io.
//!
//! ```sh
//! cargo tools release patch -m "Fix the thing"  # commit the work, then release it
//! cargo tools release minor --dry-run           # check and show the steps, change nothing
//! cargo tools release status                    # do GitHub and crates.io agree? exit 1 if not
//! cargo tools release resume                    # finish a release that stopped half way
//! ```
//!
//! A push and a publish cannot be taken back, so what can fail cheaply runs before them. The
//! version, the changelog and the tag stay the work of `bump`. What exists on crates.io is read
//! from its sparse index with `curl`, and what exists on GitHub with `git ls-remote`.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Duration;

use crate::bump::{self, Level};
use crate::diagseal;
use crate::git::git;

/// The Git remote releases are pushed to.
const REMOTE: &str = "origin";
/// The crate of the app.
const APP: &str = "cursorpie";
/// The crate of `diag/`.
const DIAG: &str = "cursorpie-diag";

/// What `release` was asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Make a new release.
    Run {
        /// How far the version moves.
        level: Level,
        /// Commit message for the work in the tree.
        message: Option<String>,
        /// Check and show the steps only.
        dry_run: bool,
    },
    /// Compare GitHub and crates.io.
    Status,
    /// Finish a release that stopped half way.
    Resume {
        /// Show the steps only.
        dry_run: bool,
    },
}

/// A `MAJOR.MINOR.PATCH` version, ordered by its numbers.
type Triple = (u32, u32, u32);

/// Reads the arguments that follow `release`.
///
/// # Errors
/// On an unknown option or word, or an option that does not fit the command.
pub fn parse_args(args: &[String]) -> Result<Action, String> {
    let mut words = Vec::new();
    let mut message = None;
    let mut dry_run = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "-m" | "--message" => {
                message = Some(args.next().ok_or("-m needs a commit message")?.clone());
            }
            other if other.starts_with('-') => return Err(format!("unknown option '{other}'")),
            other => words.push(other),
        }
    }
    let level = match words.as_slice() {
        ["status"] if message.is_none() && !dry_run => return Ok(Action::Status),
        ["resume"] if message.is_none() => return Ok(Action::Resume { dry_run }),
        ["patch"] => Level::Patch,
        ["minor"] => Level::Minor,
        ["major"] => Level::Major,
        _ => return Err("release takes patch, minor, major, status or resume".into()),
    };
    Ok(Action::Run {
        level,
        message,
        dry_run,
    })
}

/// Parses `1.2.3`; anything else is `None`.
fn triple(text: &str) -> Option<Triple> {
    let mut parts = text.split('.').map(|p| p.parse::<u32>().ok());
    let found = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(found)
}

/// The path of a crate in the sparse index, for names of four characters or more.
fn index_path(name: &str) -> String {
    format!("{}/{}/{name}", &name[..2], &name[2..4])
}

/// The versions listed in an index file: one JSON object per line. Yanked ones count, because
/// their numbers can never be published again.
fn index_versions(index: &str) -> Vec<Triple> {
    index
        .lines()
        .filter_map(|line| line.split_once(r#""vers":""#))
        .filter_map(|(_, rest)| triple(rest.split('"').next()?))
        .collect()
}

/// The `v*` tags in the output of `git ls-remote --tags`, each with the commit it points to.
fn parse_tags(listing: &str) -> BTreeMap<Triple, String> {
    let mut tags = BTreeMap::new();
    for line in listing.lines() {
        let Some((hash, name)) = line.split_once('\t') else {
            continue;
        };
        let Some(name) = name.strip_prefix("refs/tags/v") else {
            continue;
        };
        // an annotated tag is listed twice: the `^{}` line holds the commit
        match name.strip_suffix("^{}") {
            Some(name) => {
                if let Some(version) = triple(name) {
                    tags.insert(version, hash.to_string());
                }
            }
            None => {
                if let Some(version) = triple(name) {
                    tags.entry(version).or_insert_with(|| hash.to_string());
                }
            }
        }
    }
    tags
}

/// The versions of `name` on crates.io; empty when the crate was never published.
fn published(name: &str) -> Result<Vec<Triple>, String> {
    let url = format!("https://index.crates.io/{}", index_path(name));
    let out = Command::new("curl")
        .args(["-sS", "--max-time", "30", "-A", "cursorpie-tools"])
        .args(["-w", "\n%{http_code}", &url])
        .output()
        .map_err(|e| format!("could not run curl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    match text.rsplit_once('\n') {
        Some((body, "200")) if out.status.success() => Ok(index_versions(body)),
        Some((_, "404")) => Ok(Vec::new()),
        _ => Err(format!(
            "could not ask crates.io about {name}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

/// Whether `version` of `name` is on crates.io.
fn is_published(name: &str, version: &str) -> Result<bool, String> {
    let wanted = triple(version).ok_or_else(|| format!("'{version}' is not MAJOR.MINOR.PATCH"))?;
    // a failed request is an error, never "not published"
    Ok(published(name)?.contains(&wanted))
}

/// The release tags on the remote.
fn remote_tags(root: &Path) -> Result<BTreeMap<Triple, String>, String> {
    Ok(parse_tags(&git(root, &["ls-remote", "--tags", REMOTE])?))
}

/// The commit of the local tag, when it exists.
fn local_tag(root: &Path, tag: &str) -> Option<String> {
    let name = format!("refs/tags/{tag}^{{commit}}");
    git(root, &["rev-parse", "--verify", "--quiet", &name]).ok()
}

/// Refuses to go on when the remote `main` has commits this checkout does not have: the push at
/// the end would be rejected, after `cursorpie-diag` may already be published.
fn remote_is_behind(root: &Path) -> Result<(), String> {
    let branch = format!("refs/heads/{}", bump::RELEASE_BRANCH);
    let listing = git(root, &["ls-remote", REMOTE, &branch])?;
    let Some(hash) = listing.split_whitespace().next() else {
        return Ok(());
    };
    git(root, &["merge-base", "--is-ancestor", hash, "HEAD"])
        .map(drop)
        .map_err(|_| format!("{REMOTE} has commits that are not here: pull first"))
}

/// Refuses any branch but the release branch.
fn on_release_branch(root: &Path) -> Result<(), String> {
    let branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch == bump::RELEASE_BRANCH {
        return Ok(());
    }
    Err(format!(
        "releases are cut from '{}' but this is '{branch}'",
        bump::RELEASE_BRANCH
    ))
}

/// Uncommitted and untracked files, one per line.
fn dirty_files(root: &Path) -> Result<String, String> {
    git(root, &["status", "--porcelain"])
}

/// Runs a program with its output on the terminal.
fn stream(root: &Path, program: &OsStr, args: &[&str]) -> Result<(), String> {
    let shown = format!("{} {}", Path::new(program).display(), args.join(" "));
    println!("\n$ {shown}");
    let status = Command::new(program)
        .args(args)
        .current_dir(root)
        .status()
        .map_err(|e| format!("could not start '{shown}': {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("'{shown}' ended with {status}"))
    }
}

/// Runs `cargo` with the toolchain that runs the tools.
fn cargo(root: &Path, args: &[&str]) -> Result<(), String> {
    let program = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    stream(root, &program, args)
}

/// The steps of a new release, in the order they run.
fn steps(commit: bool, publish_diag: bool, seal_diag: bool, tag: &str) -> Vec<String> {
    let mut steps = Vec::new();
    if commit {
        steps.push("commit every change in the working tree".to_string());
    }
    steps.push("cargo tools ci".to_string());
    if publish_diag {
        steps.push(format!("cargo publish -p {DIAG}"));
    }
    if seal_diag {
        steps.push("seal diag/ and commit the seal".to_string());
    }
    steps.push(format!("bump: version, release commit and tag {tag}"));
    steps.push("cargo publish --dry-run".to_string());
    steps.push(format!(
        "git push --atomic {REMOTE} {} {tag}",
        bump::RELEASE_BRANCH
    ));
    steps.push("cargo publish".to_string());
    steps.push("check that GitHub and crates.io both have it".to_string());
    steps
}

/// Prints numbered steps.
fn print_steps(steps: &[String]) {
    for (i, step) in steps.iter().enumerate() {
        println!("  {}. {step}", i + 1);
    }
}

/// Whether the newest release of both places is the version of `Cargo.toml`.
fn aligned(local: Option<Triple>, github: Option<Triple>, crates: Option<Triple>) -> bool {
    local.is_some() && local == github && local == crates
}

/// `release status`.
fn status(root: &Path) -> Result<ExitCode, String> {
    let version = bump::current_version(root)?;
    let diag = diagseal::manifest_version(root)?;
    let tags = remote_tags(root)?;
    let local = triple(&version);
    let github = tags.keys().next_back().copied();
    let crates = published(APP)?.into_iter().max();
    let show = |v: Option<Triple>| v.map_or("none".to_string(), |(a, b, c)| format!("{a}.{b}.{c}"));
    let diag_there = is_published(DIAG, &diag)?;
    println!("Cargo.toml      {version}");
    println!("GitHub tag      {}", show(github));
    println!("crates.io       {}", show(crates));
    let state = if diag_there { "" } else { "NOT " };
    println!("{DIAG}  {diag} is {state}on crates.io");
    let moved = match (
        local_tag(root, &format!("v{version}")),
        local.and_then(|v| tags.get(&v)),
    ) {
        (Some(here), Some(there)) => here != *there,
        _ => false,
    };
    if moved {
        println!("The tag v{version} points to another commit on {REMOTE}.");
    }
    if aligned(local, github, crates) && diag_there && !moved {
        println!("In step.");
        return Ok(ExitCode::SUCCESS);
    }
    println!("NOT in step.");
    Ok(ExitCode::FAILURE)
}

/// Asks both places until they show the release, for at most about a minute.
fn verify(root: &Path, version: &str, tag: &str) -> Result<(), String> {
    let wanted = triple(version).ok_or("not a version")?;
    let here = local_tag(root, tag);
    for attempt in 0..6 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(10));
        }
        if remote_tags(root)?.get(&wanted) == here.as_ref() && is_published(APP, version)? {
            println!("\nReleased {version}: GitHub and crates.io both have it.");
            return Ok(());
        }
    }
    Err(format!(
        "{version} is not visible in both places yet: look with `cargo tools release status`"
    ))
}

/// The part that cannot be taken back, shared by a new release and `resume`. `source` is the
/// checkout that is published. The package is built once more before the push, so a broken one
/// never reaches GitHub.
fn ship(
    root: &Path,
    source: &Path,
    version: &str,
    refs: &[String],
    publish: bool,
) -> Result<(), String> {
    // one build folder for both runs, outside a temporary checkout that is removed afterwards
    let target = root.join("target").join("release-publish");
    let target = target.to_string_lossy();
    if publish {
        cargo(source, &["publish", "--dry-run", "--target-dir", &target])?;
    }
    if !refs.is_empty() {
        let mut args = vec!["push", "--atomic", REMOTE];
        args.extend(refs.iter().map(String::as_str));
        stream(root, OsStr::new("git"), &args)?;
    }
    if publish {
        cargo(source, &["publish", "--target-dir", &target])?;
    }
    verify(root, version, &format!("v{version}"))
}

/// `release patch|minor|major`.
fn release(root: &Path, level: Level, message: Option<&str>, dry_run: bool) -> Result<(), String> {
    on_release_branch(root)?;
    let dirty = dirty_files(root)?;
    if !dirty.is_empty() && message.is_none() {
        return Err(format!(
            "the working tree has changes: commit them, or pass -m \"...\"\n{dirty}"
        ));
    }
    let message = message.filter(|_| !dirty.is_empty());
    remote_is_behind(root)?;
    let new = bump::planned_version(root, level)?;
    let tag = format!("v{new}");
    let wanted = triple(&new).ok_or("not a version")?;
    let taken = remote_tags(root)?.contains_key(&wanted);
    if taken || local_tag(root, &tag).is_some() || is_published(APP, &new)? {
        return Err(format!("{new} is already tagged or published"));
    }
    let current = bump::current_version(root)?;
    if !is_published(APP, &current)? {
        println!("WARNING: {current} is not on crates.io, and this release moves past it.");
    }
    let diag = diagseal::manifest_version(root)?;
    let publish_diag = !is_published(DIAG, &diag)?;
    // only what this run publishes is sealed: an older publish may differ from these files
    let seal_diag = publish_diag;
    if !publish_diag && diagseal::sealed_version(root).as_deref() != Some(diag.as_str()) {
        println!(
            "WARNING: {DIAG} {diag} is published but not sealed: see `cargo tools diag-seal`."
        );
    }

    println!("Release {new}:");
    print_steps(&steps(message.is_some(), publish_diag, seal_diag, &tag));
    if !dirty.is_empty() {
        println!("Files to commit:\n{dirty}");
    }
    if dry_run {
        println!("Dry run: nothing was changed.");
        return Ok(());
    }

    if let Some(message) = message {
        git(root, &["add", "-A"])?;
        git(root, &["commit", "-m", message])?;
    }
    cargo(root, &["tools", "ci"])?;
    let left = dirty_files(root)?;
    if !left.is_empty() {
        return Err(format!(
            "the checks changed files: commit them and run again\n{left}"
        ));
    }
    if publish_diag {
        cargo(root, &["publish", "-p", DIAG])?;
    }
    if seal_diag {
        diagseal::seal(root)?;
        git(root, &["add", "diag/.published"])?;
        if !dirty_files(root)?.is_empty() {
            let subject = format!("Seal {DIAG} {diag} as published");
            git(root, &["commit", "-m", &subject])?;
        }
    }
    let options = bump::Options {
        commit: true,
        ..bump::Options::default()
    };
    // an exit code of success is all `bump::run` returns: a failure is the error
    let _ = bump::run(root, level, options)?;
    println!("The push listed above is done by this command.");
    let refs = [bump::RELEASE_BRANCH.to_string(), tag.clone()];
    ship(root, root, &new, &refs, true)
        .map_err(|e| format!("{e}\n{tag} exists here. Run `cargo tools release resume` to finish."))
}

/// What `resume` still has to push: nothing when the tag is there. `main` goes no further than
/// the tagged commit, so later commits are never pushed along, and not at all when the remote
/// `main` is already past it or elsewhere.
fn push_refs(commit: &str, tag: &str, tag_there: bool, main_can_move: bool) -> Vec<String> {
    let mut refs = Vec::new();
    if !tag_there {
        if main_can_move {
            refs.push(format!("{commit}:refs/heads/{}", bump::RELEASE_BRANCH));
        }
        refs.push(format!("refs/tags/{tag}"));
    }
    refs
}

/// `release resume`.
fn resume(root: &Path, dry_run: bool) -> Result<(), String> {
    let version = bump::current_version(root)?;
    let tag = format!("v{version}");
    let Some(commit) = local_tag(root, &tag) else {
        return Err(format!(
            "there is no tag {tag}: nothing was cut, run `cargo tools release <level>`"
        ));
    };
    let wanted = triple(&version).ok_or("not a version")?;
    let there = remote_tags(root)?.remove(&wanted);
    if there.as_ref().is_some_and(|hash| *hash != commit) {
        return Err(format!(
            "{tag} points to another commit on {REMOTE}: a pushed tag is never moved"
        ));
    }
    let branch = format!("refs/heads/{}", bump::RELEASE_BRANCH);
    let listing = git(root, &["ls-remote", REMOTE, &branch])?;
    let main_can_move = listing
        .split_whitespace()
        .next()
        .is_none_or(|hash| git(root, &["merge-base", "--is-ancestor", hash, &commit]).is_ok());
    let refs = push_refs(&commit, &tag, there.is_some(), main_can_move);
    let publish = !is_published(APP, &version)?;
    // the diag version of the tag, which may be older than the one in the working tree
    let manifest = git(root, &["show", &format!("{tag}:diag/Cargo.toml")])?;
    let diag = diagseal::version_of(&manifest).ok_or("diag/Cargo.toml has no version")?;
    let publish_diag = publish && !is_published(DIAG, diag)?;
    if refs.is_empty() && !publish {
        println!("Nothing to resume: {version} is on GitHub and crates.io.");
        return Ok(());
    }
    let mut todo = Vec::new();
    if publish_diag {
        todo.push(format!("cargo publish -p {DIAG}"));
    }
    if publish {
        todo.push(format!("cargo publish --dry-run (from {tag})"));
    }
    if !refs.is_empty() {
        todo.push(format!("git push --atomic {REMOTE} {}", refs.join(" ")));
    }
    if publish {
        todo.push(format!("cargo publish (from {tag})"));
    }
    println!("Resume {version}:");
    print_steps(&todo);
    if dry_run {
        println!("Dry run: nothing was changed.");
        return Ok(());
    }

    // publish exactly what the tag holds, whatever is checked out here
    let source = std::env::temp_dir().join(format!("cursorpie-resume-{version}"));
    let path = source.to_string_lossy().into_owned();
    git(root, &["worktree", "add", "--detach", &path, &tag])?;
    let diag_done = if publish_diag {
        cargo(&source, &["publish", "-p", DIAG])
    } else {
        Ok(())
    };
    let result = diag_done.and_then(|()| ship(root, &source, &version, &refs, publish));
    let removed = git(root, &["worktree", "remove", "--force", &path]);
    result?;
    removed?;
    if publish_diag {
        println!("{DIAG} {diag} was published: run `cargo tools diag-seal` and commit the seal.");
    }
    Ok(())
}

/// Runs `cargo tools release`.
///
/// # Errors
/// When a precondition fails or a step does not succeed.
pub fn run(root: &Path, action: &Action) -> Result<ExitCode, String> {
    match action {
        Action::Status => status(root),
        Action::Run {
            level,
            message,
            dry_run,
        } => release(root, *level, message.as_deref(), *dry_run).map(|()| ExitCode::SUCCESS),
        Action::Resume { dry_run } => resume(root, *dry_run).map(|()| ExitCode::SUCCESS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Result<Action, String> {
        let words: Vec<String> = words.iter().map(|s| s.to_string()).collect();
        parse_args(&words)
    }

    #[test]
    fn arguments_are_read() {
        assert_eq!(args(&["status"]), Ok(Action::Status));
        assert_eq!(
            args(&["resume", "--dry-run"]),
            Ok(Action::Resume { dry_run: true })
        );
        assert_eq!(
            args(&["patch", "-m", "Fix it"]),
            Ok(Action::Run {
                level: Level::Patch,
                message: Some("Fix it".into()),
                dry_run: false
            })
        );
        for bad in [
            &[][..],
            &["status", "--dry-run"],
            &["patch", "-m"],
            &["patch", "minor"],
            &["resume", "--force"],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_index_is_found_and_read() {
        assert_eq!(index_path(APP), "cu/rs/cursorpie");
        let index = concat!(
            r#"{"name":"x","vers":"0.9.9","deps":[]}"#,
            "\n",
            r#"{"name":"x","vers":"0.10.0","yanked":true}"#,
            "\n"
        );
        assert_eq!(index_versions(index), [(0, 9, 9), (0, 10, 0)]);
        assert_eq!(triple("1.2"), None);
        assert_eq!(triple("1.2.3.4"), None);
    }

    #[test]
    fn an_annotated_tag_gives_its_commit() {
        let listing = "aaa\trefs/tags/v0.9.0\nbbb\trefs/tags/v0.10.0\nccc\trefs/tags/v0.10.0^{}\nddd\trefs/tags/other";
        let tags = parse_tags(listing);
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[&(0, 10, 0)], "ccc");
        assert_eq!(tags.keys().next_back(), Some(&(0, 10, 0)));
    }

    #[test]
    fn in_step_means_all_three_agree() {
        let v = Some((0, 10, 4));
        assert!(aligned(v, v, v));
        assert!(!aligned(v, v, Some((0, 10, 3))));
        assert!(!aligned(v, None, v));
        assert!(!aligned(None, None, None));
    }

    #[test]
    fn resume_pushes_no_further_than_the_tag() {
        assert_eq!(
            push_refs("abc", "v1.0.0", false, true),
            ["abc:refs/heads/main", "refs/tags/v1.0.0"]
        );
        assert_eq!(
            push_refs("abc", "v1.0.0", false, false),
            ["refs/tags/v1.0.0"]
        );
        assert!(push_refs("abc", "v1.0.0", true, true).is_empty());
    }

    #[test]
    fn what_cannot_be_undone_comes_after_the_checks() {
        let all = steps(true, true, true, "v1.0.0");
        let at = |needle: &str| all.iter().position(|s| s.contains(needle)).unwrap();
        assert!(at("ci") < at("-p cursorpie-diag"));
        assert!(at("--dry-run") < at("git push"));
        assert!(at("git push") < at("GitHub and crates.io"));
        assert_eq!(steps(false, false, false, "v1.0.0").len(), 6);
    }
}
