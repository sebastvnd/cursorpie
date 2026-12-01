//! `cargo tools user`: starts CursorPie the way a person who has just installed it meets it.
//!
//! `cargo run` starts the program with the developer's own home folder: their `config.json`, their
//! profiles, the welcome window long since dismissed, an autostart entry, browsers already wired up.
//! That is the program as its author knows it. This command starts the **release build** of the
//! program with a brand-new, empty home folder instead, so what shows is what a new user gets:
//!
//! - no `config.json`, so the default pie, the default profiles and the default settings;
//! - no `welcome_shown` marker, so the welcome guide opens (see `src/config/first_run.rs`);
//! - no update state, no icons, no backups, no autostart entry, no browser bridge.
//!
//! The program finds its data from the environment (`HOME`, `XDG_CONFIG_HOME`, ... on Linux and
//! macOS; `USERPROFILE`, `APPDATA` on Windows, see `src/config/store.rs`), so nothing in the app is
//! changed for this: the tool only points those variables at a folder of its own,
//! `target/user/home`, and starts the program there. The real home folder is never touched.
//!
//! The folder is emptied at every start (the new user is new again). `--keep` leaves it as it is, to
//! see the second start, the third day, what a person who has used it for a while has. `--clean`
//! removes it and does nothing else. A folder is only ever emptied when this tool made it (it holds a
//! marker file), so `--dir` cannot point the wipe at somebody's documents.
//!
//! What this does not simulate, because it lives outside the home folder: the permission the
//! system gave (or did not give) to the program (macOS Accessibility, the `input` group and the udev
//! rule on Linux), the Windows registry (the start-at-login entry of Windows is the one real entry
//! a run can leave), the update check (a copy in `target/` is never replaced, so the person's
//! "Install update" cannot be tried here), and the browsers' own folders (the sandbox has none, so
//! no browser is found). The decisions are pure functions with unit tests; only [`run`] touches the
//! machine.
//!
//! # Several users, like on a Unix system
//!
//! The throw-away user above is one person who is new every time. A developer also needs people who
//! are *not* new: the one who has used version 0.9 for a month and now meets 0.10, the one with a
//! hundred slices, the one who never opened Settings. So `user` also keeps **named users**, with
//! the verbs of `useradd`, `userdel`, `su` and `ls`:
//!
//! | Command | Does | Unix cousin |
//! |---|---|---|
//! | `user add NAME` | makes a user with an empty home folder; `--from USER`, `--from-me` or `--config FILE` start it with data | `useradd -m` |
//! | `user del NAME...` / `del --all` | removes users and their data | `userdel -r` |
//! | `user list` | lists the users: when made, last run, how many runs, what data they hold | `ls`, `lastlog` |
//! | `user run NAME` | starts the program as that user; the data is kept between runs; `--fresh` starts over first | `su` |
//! | `user reset NAME` | empties the user's data and keeps the user | `passwd -d`, reinstall |
//! | `user rename OLD NEW` | renames a user | `usermod -l` |
//! | `user path NAME` | prints the home folder (`--support`: the data folder), for scripts | `getent passwd` |
//! | `user info NAME` | what is known about the user and what its data folder holds | `id`, `finger` |
//!
//! A user lives in `target/accounts/NAME/` (`--accounts DIR` moves it): `home/` is the home folder the
//! program is pointed at, `account.txt` says when it was made and run, and the same marker file as
//! above is what allows a folder to be removed, so nothing of yours can be deleted by a wrong path.
//! The throw-away user of plain `user` is untouched by all of this: it is the *guest*.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

/// Where the sandbox is, under the repository root, when `--dir` does not say.
const DEFAULT_DIR: &str = "target/user";

/// The file that says "this folder was made by `user`", so it is the only kind that is emptied.
const MARKER: &str = ".cursorpie-user";

/// The folder inside the sandbox that is the new user's home.
const HOME_DIR: &str = "home";

/// Where the named users are, under the repository root, when `--accounts` does not say.
const ACCOUNTS_DIR: &str = "target/accounts";

/// The file in a user's folder (next to `home/`, not inside it) that says when it was made and run.
const META_FILE: &str = "account.txt";

/// What the user asked for.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Build and start the debug build (compiles faster, runs slower than anyone's copy will).
    pub debug: bool,
    /// Start the program that is already built.
    pub no_build: bool,
    /// Do not empty the sandbox first: the same user, a day later.
    pub keep: bool,
    /// Remove the sandbox and stop.
    pub clean: bool,
    /// Print what would be done and do none of it.
    pub dry_run: bool,
    /// Start even when a copy of CursorPie is already running (it probably will not start).
    pub ignore_running: bool,
    /// The sandbox folder, instead of `target/user`.
    pub dir: Option<PathBuf>,
    /// What follows `--`: arguments for the program itself.
    pub app_args: Vec<String>,
    /// What to do: start the guest (plain `user`) or manage and start named users.
    pub cmd: Cmd,
    /// The folder of the named users, instead of `target/accounts`.
    pub accounts: Option<PathBuf>,
}

/// What `user` was asked to do.
#[derive(Debug, Default, PartialEq, Eq)]
pub enum Cmd {
    /// Plain `user`: the throw-away guest.
    #[default]
    Guest,
    /// `add`: makes a user.
    Add {
        name: String,
        seed: Seed,
        note: Option<String>,
    },
    /// `del`: removes users (all of them with `--all`).
    Del { names: Vec<String>, all: bool },
    /// `list`: lists the users.
    List,
    /// `run`: starts the program as a user.
    Run { name: String, fresh: bool },
    /// `reset`: empties a user's data.
    Reset { name: String },
    /// `rename`: gives a user another name.
    Rename { from: String, to: String },
    /// `path`: prints a folder of a user.
    Path { name: String, support: bool },
    /// `info`: says what is known about a user.
    Info { name: String },
}

/// What a new user starts with.
#[derive(Debug, Default, PartialEq, Eq)]
pub enum Seed {
    /// Nothing: a person who has just installed it.
    #[default]
    Empty,
    /// A copy of the data of another user (a snapshot, to try a change on and throw away).
    User(String),
    /// A copy of the developer's own data folder.
    Me,
    /// This file as the `config.json` (an old or odd configuration, to see how it is read).
    Config(PathBuf),
}

/// The words of the commands, and the command each one means.
const VERBS: &[(&str, &str)] = &[
    ("add", "add"),
    ("useradd", "add"),
    ("del", "del"),
    ("rm", "del"),
    ("userdel", "del"),
    ("list", "list"),
    ("ls", "list"),
    ("run", "run"),
    ("su", "run"),
    ("reset", "reset"),
    ("rename", "rename"),
    ("mv", "rename"),
    ("path", "path"),
    ("info", "info"),
    ("id", "info"),
    ("show", "info"),
];

/// Whether `name` can be a user: lowercase letters, digits, `_` and `-`, starting with a letter or
/// `_`, at most 32 characters (the rule of `useradd`, and safe as a folder name on every system).
pub fn valid_name(name: &str) -> Result<(), String> {
    let first = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_');
    let rest = name
        .chars()
        .skip(1)
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if first && rest && name.len() <= 32 {
        Ok(())
    } else {
        Err(format!(
            "'{name}' is not a user name: use lowercase letters, digits, '_' and '-', start with a letter or '_', at most 32 characters"
        ))
    }
}

/// A text on one line (a note), without the ends.
fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ").trim().to_string()
}

/// Reads the arguments after `user`: a command word (`add`, `del`, ...) or the options of the guest.
pub fn parse_args(args: &[String]) -> Result<Options, String> {
    match args.first() {
        Some(first) if !first.starts_with('-') => {
            let verb = VERBS
                .iter()
                .find(|(word, _)| *word == first.as_str())
                .map(|(_, verb)| *verb)
                .ok_or_else(|| {
                    format!(
                        "unknown user command '{first}' (add, del, list, run, reset, rename, path, info)"
                    )
                })?;
            parse_account(verb, &args[1..])
        }
        _ => parse_guest(args),
    }
}

/// Reads the arguments of one command on named users.
fn parse_account(verb: &'static str, args: &[String]) -> Result<Options, String> {
    let mut o = Options::default();
    let mut names: Vec<String> = Vec::new();
    let mut seeds: Vec<Seed> = Vec::new();
    let mut note = None;
    let (mut all, mut fresh, mut support) = (false, false, false);
    // the options that belong to one command only, in the order they were met
    let mut used: Vec<&'static str> = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--debug" => o.debug = true,
            "--no-build" => o.no_build = true,
            "--dry-run" => o.dry_run = true,
            "--ignore-running" => o.ignore_running = true,
            "--accounts" => {
                let dir = it.next().ok_or("--accounts needs a folder")?;
                o.accounts = Some(PathBuf::from(dir));
            }
            "--from" => {
                let name = it.next().ok_or("--from needs a user name")?;
                seeds.push(Seed::User(name.clone()));
                used.push("--from");
            }
            "--from-me" => {
                seeds.push(Seed::Me);
                used.push("--from-me");
            }
            "--config" => {
                let file = it.next().ok_or("--config needs a file")?;
                seeds.push(Seed::Config(PathBuf::from(file)));
                used.push("--config");
            }
            "--note" => {
                let text = it.next().ok_or("--note needs a text")?;
                note = Some(one_line(text));
                used.push("--note");
            }
            "--all" => {
                all = true;
                used.push("--all");
            }
            "--fresh" => {
                fresh = true;
                used.push("--fresh");
            }
            "--support" => {
                support = true;
                used.push("--support");
            }
            "--" => {
                o.app_args = it.by_ref().cloned().collect();
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option '{flag}' for user {verb}"));
            }
            name => names.push(name.to_string()),
        }
    }
    let allowed: &[&str] = match verb {
        "add" => &["--from", "--from-me", "--config", "--note"],
        "del" => &["--all"],
        "run" => &["--fresh"],
        "path" => &["--support"],
        _ => &[],
    };
    if let Some(bad) = used.iter().find(|flag| !allowed.contains(flag)) {
        return Err(format!("{bad} is not an option of user {verb}"));
    }
    if verb != "run" && (o.debug || o.no_build || o.ignore_running || !o.app_args.is_empty()) {
        return Err(format!(
            "--debug, --no-build, --ignore-running and -- ARGS belong to `user run`, not to `user {verb}`"
        ));
    }
    if seeds.len() > 1 {
        return Err("choose one of --from, --from-me and --config".into());
    }
    for name in &names {
        valid_name(name)?;
    }
    if let Some(Seed::User(name)) = seeds.first() {
        valid_name(name)?;
    }
    let single = |names: &[String]| -> Result<String, String> {
        match names {
            [one] => Ok(one.clone()),
            [] => Err(format!("user {verb} needs a user name")),
            _ => Err(format!("user {verb} takes one user name")),
        }
    };
    o.cmd = match verb {
        "add" => Cmd::Add {
            name: single(&names)?,
            seed: seeds.pop().unwrap_or_default(),
            note,
        },
        "del" => {
            if all && !names.is_empty() {
                return Err("--all removes every user: do not name any".into());
            }
            if !all && names.is_empty() {
                return Err("user del needs a user name (or --all)".into());
            }
            Cmd::Del { names, all }
        }
        "list" => {
            if !names.is_empty() {
                return Err("user list takes no names".into());
            }
            Cmd::List
        }
        "run" => Cmd::Run {
            name: single(&names)?,
            fresh,
        },
        "reset" => Cmd::Reset {
            name: single(&names)?,
        },
        "rename" => match names.as_slice() {
            [from, to] => Cmd::Rename {
                from: from.clone(),
                to: to.clone(),
            },
            _ => return Err("user rename needs the old name and the new one".into()),
        },
        "path" => Cmd::Path {
            name: single(&names)?,
            support,
        },
        _ => Cmd::Info {
            name: single(&names)?,
        },
    };
    Ok(o)
}

/// Reads the options of the guest (plain `user`).
fn parse_guest(args: &[String]) -> Result<Options, String> {
    let mut o = Options::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--debug" => o.debug = true,
            "--no-build" => o.no_build = true,
            "--keep" => o.keep = true,
            "--clean" => o.clean = true,
            "--dry-run" => o.dry_run = true,
            "--ignore-running" => o.ignore_running = true,
            "--dir" => {
                let dir = it.next().ok_or("--dir needs a folder")?;
                o.dir = Some(PathBuf::from(dir));
            }
            "--" => {
                o.app_args = it.by_ref().cloned().collect();
            }
            other => return Err(format!("unknown option '{other}' for user")),
        }
    }
    if o.clean && o.keep {
        return Err("--clean and --keep contradict each other".into());
    }
    Ok(o)
}

/// The system the tool runs on, as far as the home folder is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sys {
    Linux,
    Mac,
    Windows,
}

impl Sys {
    /// The system this tool was built for.
    pub fn current() -> Self {
        if cfg!(windows) {
            Sys::Windows
        } else if cfg!(target_os = "macos") {
            Sys::Mac
        } else {
            Sys::Linux
        }
    }
}

/// The environment the program gets: each name with its new value, or `None` to remove it. `get`
/// reads the real environment.
///
/// On Linux, `XAUTHORITY` is pinned to the real `~/.Xauthority` when it is not set: without it the X
/// server's cookie would be looked for in the empty home and the window could not open.
pub fn sandbox_env(
    sys: Sys,
    home: &Path,
    get: &dyn Fn(&str) -> Option<String>,
) -> Vec<(&'static str, Option<String>)> {
    let home_text = home.to_string_lossy().into_owned();
    match sys {
        Sys::Linux => {
            let mut env = vec![
                ("HOME", Some(home_text)),
                ("XDG_CONFIG_HOME", None),
                ("XDG_DATA_HOME", None),
                ("XDG_CACHE_HOME", None),
                ("XDG_STATE_HOME", None),
            ];
            if get("XAUTHORITY").is_none_or(|v| v.is_empty())
                && let Some(real) = get("HOME").filter(|h| !h.is_empty())
            {
                env.push(("XAUTHORITY", Some(format!("{real}/.Xauthority"))));
            }
            env
        }
        Sys::Mac => vec![("HOME", Some(home_text))],
        Sys::Windows => vec![
            ("USERPROFILE", Some(home_text.clone())),
            (
                "APPDATA",
                Some(
                    home.join("AppData")
                        .join("Roaming")
                        .to_string_lossy()
                        .into_owned(),
                ),
            ),
            (
                "LOCALAPPDATA",
                Some(
                    home.join("AppData")
                        .join("Local")
                        .to_string_lossy()
                        .into_owned(),
                ),
            ),
            ("HOMEDRIVE", None),
            ("HOMEPATH", None),
        ],
    }
}

/// The folder the program keeps its data in when `home` is the home folder (the same rule as
/// `support_dir_from` in `src/config/store.rs`).
pub fn support_dir(sys: Sys, home: &Path) -> PathBuf {
    match sys {
        Sys::Linux => home.join(".config").join("cursorpie"),
        Sys::Mac => home
            .join("Library")
            .join("Application Support")
            .join("CursorPie"),
        Sys::Windows => home.join("AppData").join("Roaming").join("CursorPie"),
    }
}

/// Whether the folder may be emptied: it is not there, it is empty, or this tool made it.
pub fn safe_to_wipe(exists: bool, empty: bool, has_marker: bool) -> bool {
    !exists || empty || has_marker
}

/// The built program, under the repository root.
pub fn binary_path(root: &Path, sys: Sys, debug: bool) -> PathBuf {
    let name = if sys == Sys::Windows {
        "cursorpie.exe"
    } else {
        "cursorpie"
    };
    root.join("target")
        .join(if debug { "debug" } else { "release" })
        .join(name)
}

/// The arguments of the `cargo build` that makes the program.
pub fn build_args(debug: bool) -> Vec<&'static str> {
    if debug {
        vec!["build"]
    } else {
        vec!["build", "--release"]
    }
}

/// The words that tell the person what this run is and is not. `account` is the name of a named
/// user, or `None` for the guest.
pub fn banner(
    sys: Sys,
    release: bool,
    home: &Path,
    support: &Path,
    account: Option<&str>,
) -> String {
    let (head, home_note, tail) = match account {
        None => (
            "Starting CursorPie as a new user.".to_string(),
            "empty; your own home folder is not touched",
            "Expect the welcome guide, the default pie and the default settings. Quit CursorPie to end this run."
                .to_string(),
        ),
        Some(name) => (
            format!("Starting CursorPie as user '{name}'."),
            "kept between runs; your own home folder is not touched",
            format!(
                "What this user did before is still here. Quit CursorPie to end this run; `cargo tools user reset {name}` starts this user over."
            ),
        ),
    };
    let build = if release {
        "release (what a person installs)"
    } else {
        "debug (slower than the real thing)"
    };
    let mut s = format!(
        "{head}\n  build:   {build}\n  home:    {}   ({home_note})\n  data:    {}\n{tail}\n",
        home.display(),
        support.display(),
    );
    s.push_str(
        "Not simulated: system permissions, browsers' own folders and the update check (a copy in target/ is never replaced).\n",
    );
    if sys == Sys::Windows {
        s.push_str(
            "Windows: switching on \"Start at login\" writes to the real registry; switch it off again before you quit.\n",
        );
    }
    s
}

/// What the new user's data folder holds after the run, one file or folder per line, for the report.
pub fn describe_listing(names: &[String]) -> String {
    if names.is_empty() {
        return "The program wrote nothing: the data folder is empty.".into();
    }
    let mut names = names.to_vec();
    names.sort();
    format!(
        "Left in the data folder: {}. (Run again to start from nothing, or with --keep to carry on.)",
        names.join(", ")
    )
}

/// What `user run` leaves of a named user's data folder, for the report.
pub fn describe_account_listing(names: &[String]) -> String {
    if names.is_empty() {
        return "The data folder is empty.".into();
    }
    let mut names = names.to_vec();
    names.sort();
    format!("In the data folder now: {}.", names.join(", "))
}

// ------------------------------------------------------------------------------------ the users

/// What is known about a named user: the file `account.txt` next to its `home/`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    /// When the user was made (seconds since 1970; 0 when unknown).
    pub created: u64,
    /// When the program last ran as this user.
    pub last_run: Option<u64>,
    /// How many times the program ran as this user.
    pub runs: u32,
    /// Where the data came from (`me`, `config.json`, another user), or empty.
    pub from: String,
    /// What the developer wrote about the user, on one line.
    pub note: String,
}

impl Meta {
    /// The text of the file.
    pub fn render(&self) -> String {
        let mut s = format!("created={}\n", self.created);
        if let Some(t) = self.last_run {
            s.push_str(&format!("last_run={t}\n"));
        }
        s.push_str(&format!("runs={}\n", self.runs));
        if !self.from.is_empty() {
            s.push_str(&format!("from={}\n", self.from));
        }
        if !self.note.is_empty() {
            s.push_str(&format!("note={}\n", self.note));
        }
        s
    }

    /// Reads the file; what it cannot read is left at its default, so a file edited by hand never breaks `list`.
    pub fn parse(text: &str) -> Self {
        let mut m = Meta::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "created" => m.created = value.parse().unwrap_or(0),
                "last_run" => m.last_run = value.parse().ok(),
                "runs" => m.runs = value.parse().unwrap_or(0),
                "from" => m.from = value.to_string(),
                "note" => m.note = value.to_string(),
                _ => {}
            }
        }
        m
    }
}

/// How long ago `then` was, in words (both in seconds since 1970).
pub fn ago(now: u64, then: u64) -> String {
    let d = now.saturating_sub(then);
    match d {
        0..=44 => "just now".into(),
        45..=3_599 => format!("{} min ago", (d + 30) / 60),
        3_600..=86_399 => format!("{} h ago", d / 3_600),
        86_400..=172_799 => "1 day ago".into(),
        _ => format!("{} days ago", d / 86_400),
    }
}

/// A size in bytes, short.
pub fn human_bytes(n: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if n < KIB {
        format!("{n} B")
    } else if n < MIB {
        format!("{:.1} KiB", n as f64 / KIB as f64)
    } else {
        format!("{:.1} MiB", n as f64 / MIB as f64)
    }
}

/// What the data folder of a user holds, in a few words.
pub fn data_label(files: usize, bytes: u64) -> String {
    match files {
        0 => "empty".into(),
        1 => format!("1 file, {}", human_bytes(bytes)),
        n => format!("{n} files, {}", human_bytes(bytes)),
    }
}

/// One line of `list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub meta: Meta,
    /// Files in the data folder.
    pub files: usize,
    /// Their size together.
    pub bytes: u64,
}

/// The table `list` prints.
pub fn format_list(rows: &[Row], now: u64) -> String {
    if rows.is_empty() {
        return "No users yet. Make one with: cargo tools user add NAME\n".into();
    }
    let w = rows
        .iter()
        .map(|r| r.name.chars().count())
        .max()
        .unwrap_or(4)
        .max(4);
    let mut s = format!(
        "{:<w$}  {:<13}  {:<13}  {:>4}  {:<18}  NOTE\n",
        "NAME", "CREATED", "LAST RUN", "RUNS", "DATA"
    );
    for r in rows {
        let created = if r.meta.created == 0 {
            "unknown".to_string()
        } else {
            ago(now, r.meta.created)
        };
        let last = r
            .meta
            .last_run
            .map_or_else(|| "never".to_string(), |t| ago(now, t));
        let mut note = r.meta.note.clone();
        if !r.meta.from.is_empty() {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(&format!("(from {})", r.meta.from));
        }
        let line = format!(
            "{:<w$}  {:<13}  {:<13}  {:>4}  {:<18}  {}",
            r.name,
            created,
            last,
            r.meta.runs,
            data_label(r.files, r.bytes),
            note
        );
        s.push_str(line.trim_end());
        s.push('\n');
    }
    s
}

/// What `info` says about one user.
pub fn describe_account(
    row: &Row,
    now: u64,
    home: &Path,
    support: &Path,
    names: &[String],
) -> String {
    let mut names = names.to_vec();
    names.sort();
    let mut s = format!("User:      {}\n", row.name);
    s.push_str(&format!("Home:      {}\n", home.display()));
    s.push_str(&format!(
        "Data:      {}  ({})\n",
        support.display(),
        data_label(row.files, row.bytes)
    ));
    if row.meta.created != 0 {
        s.push_str(&format!("Made:      {}\n", ago(now, row.meta.created)));
    }
    s.push_str(&format!(
        "Last run:  {}\n",
        row.meta
            .last_run
            .map_or_else(|| "never".to_string(), |t| ago(now, t))
    ));
    s.push_str(&format!("Runs:      {}\n", row.meta.runs));
    if !row.meta.from.is_empty() {
        s.push_str(&format!("From:      {}\n", row.meta.from));
    }
    if !row.meta.note.is_empty() {
        s.push_str(&format!("Note:      {}\n", row.meta.note));
    }
    if !names.is_empty() {
        s.push_str(&format!("Holds:     {}\n", names.join(", ")));
    }
    s
}

/// The data folder of the developer's own account, as the program itself would find it (the same
/// rule as `support_dir_from` in `src/config/store.rs`), or `None` when the home folder is unknown.
pub fn real_support(sys: Sys, get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let var = |name: &str| get(name).filter(|v| !v.is_empty());
    match sys {
        Sys::Linux => {
            let base = match var("XDG_CONFIG_HOME") {
                Some(x) => PathBuf::from(x),
                None => PathBuf::from(var("HOME")?).join(".config"),
            };
            Some(base.join("cursorpie"))
        }
        Sys::Mac => Some(support_dir(Sys::Mac, Path::new(&var("HOME")?))),
        Sys::Windows => match var("APPDATA") {
            Some(appdata) => Some(PathBuf::from(appdata).join("CursorPie")),
            None => Some(support_dir(Sys::Windows, Path::new(&var("USERPROFILE")?))),
        },
    }
}

// ------------------------------------------------------------------------------------ the run

fn real_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Whether a copy of CursorPie is running already. Only one copy runs at a time (a second one hands
/// over and exits), so the sandboxed program would end at once.
fn already_running() -> bool {
    if cfg!(windows) {
        Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq cursorpie.exe", "/NH"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("cursorpie.exe"))
    } else {
        Command::new("pgrep")
            .args(["-x", "cursorpie"])
            .output()
            .is_ok_and(|o| o.status.success() && !o.stdout.is_empty())
    }
}

/// Empties the sandbox folder, only when it is safe to.
fn wipe(sandbox: &Path) -> Result<(), String> {
    let exists = sandbox.exists();
    let empty = exists
        && std::fs::read_dir(sandbox)
            .map(|mut d| d.next().is_none())
            .unwrap_or(false);
    if !safe_to_wipe(exists, empty, sandbox.join(MARKER).exists()) {
        return Err(format!(
            "{} exists, is not empty and was not made by `user`: not touching it. Choose another --dir, or empty it yourself.",
            sandbox.display()
        ));
    }
    if exists {
        std::fs::remove_dir_all(sandbox)
            .map_err(|e| format!("cannot remove {}: {e}", sandbox.display()))?;
    }
    Ok(())
}

/// Seconds since 1970.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The folder the named users are in.
fn accounts_root(root: &Path, opts: &Options) -> Result<PathBuf, String> {
    Ok(match &opts.accounts {
        Some(d) if d.is_absolute() => d.clone(),
        Some(d) => std::env::current_dir().map_err(|e| e.to_string())?.join(d),
        None => root.join(ACCOUNTS_DIR),
    })
}

/// The folder of a user that exists, or the words that say it does not.
fn require(accounts: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = accounts.join(name);
    if dir.join(MARKER).is_file() {
        Ok(dir)
    } else {
        Err(format!(
            "there is no user '{name}'. `cargo tools user list` shows who there is."
        ))
    }
}

/// The names of the users, in order.
fn user_names(accounts: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(accounts)
        .map(|d| {
            d.filter_map(Result::ok)
                .filter(|e| e.path().join(MARKER).is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn read_meta(dir: &Path) -> Meta {
    std::fs::read_to_string(dir.join(META_FILE))
        .map(|t| Meta::parse(&t))
        .unwrap_or_default()
}

fn write_meta(dir: &Path, meta: &Meta) -> Result<(), String> {
    std::fs::write(dir.join(META_FILE), meta.render())
        .map_err(|e| format!("cannot write {}: {e}", dir.join(META_FILE).display()))
}

/// Files and bytes under a folder.
fn tree_stats(dir: &Path) -> (usize, u64) {
    let (mut files, mut bytes) = (0, 0);
    let Ok(read) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in read.filter_map(Result::ok) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let (f, b) = tree_stats(&entry.path());
            files += f;
            bytes += b;
        } else if kind.is_file() {
            files += 1;
            bytes += entry.metadata().map_or(0, |m| m.len());
        }
    }
    (files, bytes)
}

/// Copies a folder and what is in it. Links and other special files are left behind: a copy of the
/// data needs none of them.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// The names of what a folder holds, one level deep.
fn entry_names(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Empties the data of a user and keeps the user.
fn reset_home(dir: &Path) -> Result<(), String> {
    let home = dir.join(HOME_DIR);
    if home.exists() {
        std::fs::remove_dir_all(&home)
            .map_err(|e| format!("cannot remove {}: {e}", home.display()))?;
    }
    std::fs::create_dir_all(&home).map_err(|e| format!("cannot create {}: {e}", home.display()))
}

/// Runs `user`.
pub fn run(root: &Path, opts: &Options) -> Result<ExitCode, String> {
    match &opts.cmd {
        Cmd::Guest => guest(root, opts),
        cmd => users(root, opts, cmd),
    }
}

/// Plain `user`: the guest, new every time.
fn guest(root: &Path, opts: &Options) -> Result<ExitCode, String> {
    let sandbox = match &opts.dir {
        Some(d) if d.is_absolute() => d.clone(),
        Some(d) => std::env::current_dir().map_err(|e| e.to_string())?.join(d),
        None => root.join(DEFAULT_DIR),
    };
    if opts.clean {
        println!("Removing {}", sandbox.display());
        if !opts.dry_run {
            wipe(&sandbox)?;
        }
        return Ok(ExitCode::SUCCESS);
    }
    launch(root, opts, &sandbox, opts.keep, None)
}

/// Builds (unless told not to) and starts the program with `sandbox/home` as the home folder. With
/// `keep` false the sandbox is emptied first. `account` is the name of a named user, `None` for the guest.
fn launch(
    root: &Path,
    opts: &Options,
    sandbox: &Path,
    keep: bool,
    account: Option<&str>,
) -> Result<ExitCode, String> {
    let sys = Sys::current();
    let home = sandbox.join(HOME_DIR);
    let support = support_dir(sys, &home);

    let bin = binary_path(root, sys, opts.debug);
    if !opts.no_build {
        let args = build_args(opts.debug);
        println!("Building: cargo {}", args.join(" "));
        if !opts.dry_run {
            let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
            let status = Command::new(cargo)
                .args(&args)
                .current_dir(root)
                .status()
                .map_err(|e| format!("cannot run cargo: {e}"))?;
            if !status.success() {
                return Err("the build failed".into());
            }
        }
    }
    if !opts.dry_run && !bin.is_file() {
        return Err(format!(
            "{} is not there. Run without --no-build{}.",
            bin.display(),
            if opts.debug {
                ""
            } else {
                " (or with --debug if you built that)"
            }
        ));
    }
    if !opts.ignore_running && !opts.dry_run && already_running() {
        return Err("a copy of CursorPie is already running; only one copy runs at a time, so the new user would not start. Quit it first (or use --ignore-running).".into());
    }

    if !keep {
        println!("Emptying {}", sandbox.display());
        if !opts.dry_run {
            wipe(sandbox)?;
        }
    }
    if !opts.dry_run {
        std::fs::create_dir_all(&home)
            .map_err(|e| format!("cannot create {}: {e}", home.display()))?;
        std::fs::write(sandbox.join(MARKER), b"made by cargo tools user\n")
            .map_err(|e| format!("cannot write the marker: {e}"))?;
    }

    print!("{}", banner(sys, !opts.debug, &home, &support, account));
    let env = sandbox_env(sys, &home, &real_env);
    if opts.dry_run {
        println!(
            "\nWould start: {} {}",
            bin.display(),
            opts.app_args.join(" ")
        );
        for (name, value) in &env {
            match value {
                Some(v) => println!("  {name}={v}"),
                None => println!("  unset {name}"),
            }
        }
        return Ok(ExitCode::SUCCESS);
    }

    let mut cmd = Command::new(&bin);
    cmd.args(&opts.app_args).current_dir(root);
    for (name, value) in &env {
        match value {
            Some(v) => cmd.env(name, v),
            None => cmd.env_remove(name),
        };
    }
    let status = cmd
        .status()
        .map_err(|e| format!("cannot start {}: {e}", bin.display()))?;

    let left = entry_names(&support);
    if account.is_some() {
        println!("\n{}", describe_account_listing(&left));
    } else {
        println!("\n{}", describe_listing(&left));
    }
    println!("Data folder: {}", support.display());
    Ok(match status.code() {
        Some(0) | None => ExitCode::SUCCESS,
        Some(c) => ExitCode::from(u8::try_from(c).unwrap_or(1)),
    })
}

/// The commands on named users.
fn users(root: &Path, opts: &Options, cmd: &Cmd) -> Result<ExitCode, String> {
    let sys = Sys::current();
    let accounts = accounts_root(root, opts)?;
    match cmd {
        Cmd::Guest => unreachable!("the guest is started by `guest`"),
        Cmd::Add { name, seed, note } => add(sys, opts, &accounts, name, seed, note.as_deref())?,
        Cmd::Del { names, all } => {
            let names = if *all {
                user_names(&accounts)
            } else {
                names.clone()
            };
            if names.is_empty() {
                println!("There is no user to remove.");
            }
            // every name is looked up before one is removed: a typo in the last one removes nothing
            let dirs = names
                .iter()
                .map(|n| require(&accounts, n).map(|d| (n, d)))
                .collect::<Result<Vec<_>, _>>()?;
            for (name, dir) in dirs {
                println!("Removing user '{name}' ({})", dir.display());
                if !opts.dry_run {
                    wipe(&dir)?;
                }
            }
        }
        Cmd::List => {
            let rows: Vec<Row> = user_names(&accounts)
                .into_iter()
                .map(|name| {
                    let dir = accounts.join(&name);
                    let (files, bytes) = tree_stats(&support_dir(sys, &dir.join(HOME_DIR)));
                    Row {
                        meta: read_meta(&dir),
                        name,
                        files,
                        bytes,
                    }
                })
                .collect();
            print!("{}", format_list(&rows, now_secs()));
        }
        Cmd::Run { name, fresh } => {
            let dir = require(&accounts, name)?;
            if *fresh {
                println!("Starting {name} over: emptying its home folder");
                if !opts.dry_run {
                    reset_home(&dir)?;
                }
            }
            let code = launch(root, opts, &dir, true, Some(name.as_str()))?;
            if !opts.dry_run {
                let mut meta = read_meta(&dir);
                meta.last_run = Some(now_secs());
                meta.runs += 1;
                write_meta(&dir, &meta)?;
            }
            return Ok(code);
        }
        Cmd::Reset { name } => {
            let dir = require(&accounts, name)?;
            println!(
                "Emptying the data of '{name}' ({})",
                dir.join(HOME_DIR).display()
            );
            if !opts.dry_run {
                reset_home(&dir)?;
            }
        }
        Cmd::Rename { from, to } => {
            let dir = require(&accounts, from)?;
            let target = accounts.join(to);
            if target.exists() {
                return Err(format!("'{to}' exists already ({})", target.display()));
            }
            println!("Renaming '{from}' to '{to}'");
            if !opts.dry_run {
                std::fs::rename(&dir, &target)
                    .map_err(|e| format!("cannot rename {}: {e}", dir.display()))?;
            }
        }
        Cmd::Path { name, support } => {
            let dir = require(&accounts, name)?;
            let home = dir.join(HOME_DIR);
            let shown = if *support {
                support_dir(sys, &home)
            } else {
                home
            };
            println!("{}", shown.display());
        }
        Cmd::Info { name } => {
            let dir = require(&accounts, name)?;
            let home = dir.join(HOME_DIR);
            let support = support_dir(sys, &home);
            let (files, bytes) = tree_stats(&support);
            let row = Row {
                name: name.clone(),
                meta: read_meta(&dir),
                files,
                bytes,
            };
            print!(
                "{}",
                describe_account(&row, now_secs(), &home, &support, &entry_names(&support))
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `add`: makes a user, with the data of its seed.
fn add(
    sys: Sys,
    opts: &Options,
    accounts: &Path,
    name: &str,
    seed: &Seed,
    note: Option<&str>,
) -> Result<(), String> {
    let dir = accounts.join(name);
    if dir.exists() {
        return Err(if dir.join(MARKER).is_file() {
            format!(
                "user '{name}' exists already. `user del {name}` removes it, `user reset {name}` empties it."
            )
        } else {
            format!(
                "{} exists and was not made by `user`: not touching it.",
                dir.display()
            )
        });
    }
    let home = dir.join(HOME_DIR);
    let support = support_dir(sys, &home);
    let from = match seed {
        Seed::Empty => String::new(),
        Seed::User(other) => other.clone(),
        Seed::Me => "me".into(),
        Seed::Config(file) => file
            .file_name()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned()),
    };
    println!(
        "Making user '{name}'{}",
        if from.is_empty() {
            " with an empty home folder".to_string()
        } else {
            format!(" with the data of {from}")
        }
    );
    if opts.dry_run {
        println!("  home: {}", home.display());
        return Ok(());
    }
    // a user that could not be made completely is not left behind
    let made = (|| -> Result<(), String> {
        std::fs::create_dir_all(&home)
            .map_err(|e| format!("cannot create {}: {e}", home.display()))?;
        std::fs::write(dir.join(MARKER), b"made by cargo tools user\n")
            .map_err(|e| format!("cannot write the marker: {e}"))?;
        match seed {
            Seed::Empty => {}
            Seed::User(other) => {
                let other_dir = require(accounts, other)?;
                let source = support_dir(sys, &other_dir.join(HOME_DIR));
                if source.is_dir() {
                    copy_tree(&source, &support)
                        .map_err(|e| format!("cannot copy the data of '{other}': {e}"))?;
                }
            }
            Seed::Me => {
                let source = real_support(sys, &real_env).filter(|p| p.is_dir()).ok_or(
                    "your own data folder was not found: is CursorPie run on this account?",
                )?;
                copy_tree(&source, &support)
                    .map_err(|e| format!("cannot copy {}: {e}", source.display()))?;
            }
            Seed::Config(file) => {
                if !file.is_file() {
                    return Err(format!("{} is not a file", file.display()));
                }
                std::fs::create_dir_all(&support)
                    .map_err(|e| format!("cannot create {}: {e}", support.display()))?;
                std::fs::copy(file, support.join("config.json"))
                    .map_err(|e| format!("cannot copy {}: {e}", file.display()))?;
            }
        }
        write_meta(
            &dir,
            &Meta {
                created: now_secs(),
                last_run: None,
                runs: 0,
                from,
                note: note.unwrap_or_default().to_string(),
            },
        )
    })();
    if let Err(e) = made {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    println!("  home: {}", home.display());
    println!("Start it with: cargo tools user run {name}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_options_are_read() {
        assert_eq!(parse_args(&[]), Ok(Options::default()));
        let o = parse_args(&args(&[
            "--debug",
            "--keep",
            "--dry-run",
            "--dir",
            "x/y",
            "--",
            "--selftest",
            "-v",
        ]))
        .unwrap();
        assert!(o.debug && o.keep && o.dry_run && !o.clean && !o.no_build);
        assert_eq!(o.dir, Some(PathBuf::from("x/y")));
        assert_eq!(o.app_args, args(&["--selftest", "-v"]));
        assert!(parse_args(&args(&["--clean"])).unwrap().clean);
        assert!(parse_args(&args(&["--no-build", "--ignore-running"])).is_ok());
    }

    #[test]
    fn wrong_options_are_errors() {
        assert!(parse_args(&args(&["--fast"])).is_err());
        assert!(parse_args(&args(&["--dir"])).is_err());
        assert!(parse_args(&args(&["--clean", "--keep"])).is_err());
    }

    #[test]
    fn linux_gets_an_empty_home_and_keeps_the_x_cookie() {
        let get = |n: &str| match n {
            "HOME" => Some("/home/ann".to_string()),
            _ => None,
        };
        let env = sandbox_env(Sys::Linux, Path::new("/r/target/user/home"), &get);
        let value = |name: &str| env.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone());
        assert_eq!(value("HOME"), Some(Some("/r/target/user/home".into())));
        for xdg in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "XDG_STATE_HOME",
        ] {
            assert_eq!(
                value(xdg),
                Some(None),
                "{xdg} must not point at the real one"
            );
        }
        assert_eq!(
            value("XAUTHORITY"),
            Some(Some("/home/ann/.Xauthority".into()))
        );
    }

    #[test]
    fn an_x_cookie_that_is_set_is_left_alone() {
        let get = |n: &str| match n {
            "HOME" => Some("/home/ann".to_string()),
            "XAUTHORITY" => Some("/run/user/1000/xauth".to_string()),
            _ => None,
        };
        let env = sandbox_env(Sys::Linux, Path::new("/h"), &get);
        assert!(env.iter().all(|(n, _)| *n != "XAUTHORITY"));
    }

    #[test]
    fn macos_and_windows_move_what_their_data_folder_is_made_from() {
        let none = |_: &str| None;
        let mac = sandbox_env(Sys::Mac, Path::new("/h"), &none);
        assert_eq!(mac, vec![("HOME", Some("/h".to_string()))]);
        let win = sandbox_env(Sys::Windows, Path::new("C:/h"), &none);
        let names: Vec<_> = win.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            [
                "USERPROFILE",
                "APPDATA",
                "LOCALAPPDATA",
                "HOMEDRIVE",
                "HOMEPATH"
            ]
        );
        assert!(
            win.iter().any(
                |(n, v)| *n == "APPDATA" && v.as_deref().is_some_and(|v| v.contains("Roaming"))
            )
        );
    }

    #[test]
    fn the_data_folder_is_where_the_program_looks() {
        let h = Path::new("/h");
        assert_eq!(
            support_dir(Sys::Linux, h),
            Path::new("/h/.config/cursorpie")
        );
        assert_eq!(
            support_dir(Sys::Mac, h),
            Path::new("/h/Library/Application Support/CursorPie")
        );
        assert!(support_dir(Sys::Windows, h).ends_with("AppData/Roaming/CursorPie"));
    }

    #[test]
    fn only_a_folder_of_its_own_is_emptied() {
        assert!(safe_to_wipe(false, false, false), "nothing there");
        assert!(safe_to_wipe(true, true, false), "empty");
        assert!(safe_to_wipe(true, false, true), "made by this tool");
        assert!(!safe_to_wipe(true, false, false), "somebody's folder");
    }

    #[test]
    fn the_release_build_is_the_default() {
        assert_eq!(build_args(false), ["build", "--release"]);
        assert_eq!(build_args(true), ["build"]);
        assert_eq!(
            binary_path(Path::new("/r"), Sys::Linux, false),
            Path::new("/r/target/release/cursorpie")
        );
        assert_eq!(
            binary_path(Path::new("/r"), Sys::Linux, true),
            Path::new("/r/target/debug/cursorpie")
        );
        assert!(binary_path(Path::new("/r"), Sys::Windows, false).ends_with("cursorpie.exe"));
    }

    #[test]
    fn the_banner_says_what_is_and_is_not_simulated() {
        let b = banner(
            Sys::Linux,
            true,
            Path::new("/h"),
            Path::new("/h/.config/cursorpie"),
            None,
        );
        assert!(
            b.contains("release") && b.contains("welcome guide") && b.contains("Not simulated")
        );
        assert!(!b.contains("registry"));
        assert!(
            banner(
                Sys::Windows,
                true,
                Path::new("C:/h"),
                Path::new("C:/h"),
                None
            )
            .contains("registry")
        );
        assert!(
            banner(Sys::Linux, false, Path::new("/h"), Path::new("/h"), None).contains("debug")
        );
    }

    #[test]
    fn the_banner_of_a_named_user_says_who_and_how_to_start_over() {
        let b = banner(
            Sys::Linux,
            true,
            Path::new("/h"),
            Path::new("/h/.config/cursorpie"),
            Some("ann"),
        );
        assert!(b.contains("user 'ann'") && b.contains("user reset ann"));
        assert!(
            !b.contains("welcome guide"),
            "a user who has used it for a while is not welcomed again"
        );
    }

    #[test]
    fn the_report_names_what_was_left_behind() {
        assert!(describe_listing(&[]).contains("nothing"));
        let t = describe_listing(&args(&["welcome_shown", "config.json"]));
        assert!(t.contains("config.json, welcome_shown"));
    }

    // ------------------------------------------------------------------ the named users

    fn user_cmd(a: &[&str]) -> Cmd {
        parse_args(&args(a)).unwrap().cmd
    }

    #[test]
    fn plain_user_is_still_the_guest() {
        assert_eq!(user_cmd(&[]), Cmd::Guest);
        assert_eq!(user_cmd(&["--keep"]), Cmd::Guest);
        assert_eq!(user_cmd(&["--clean"]), Cmd::Guest);
    }

    #[test]
    fn add_reads_its_name_seed_and_note() {
        assert_eq!(
            user_cmd(&["add", "ann"]),
            Cmd::Add {
                name: "ann".into(),
                seed: Seed::Empty,
                note: None
            }
        );
        assert_eq!(
            user_cmd(&[
                "useradd",
                "old_user",
                "--from",
                "ann",
                "--note",
                "0.9 data\nmigration"
            ]),
            Cmd::Add {
                name: "old_user".into(),
                seed: Seed::User("ann".into()),
                note: Some("0.9 data migration".into())
            }
        );
        assert!(matches!(
            user_cmd(&["add", "me2", "--from-me"]),
            Cmd::Add { seed: Seed::Me, .. }
        ));
        assert!(matches!(
            user_cmd(&["add", "odd", "--config", "x/config.json"]),
            Cmd::Add { seed: Seed::Config(f), .. } if f == Path::new("x/config.json")
        ));
    }

    #[test]
    fn the_other_commands_are_read() {
        assert_eq!(
            user_cmd(&["del", "a", "b"]),
            Cmd::Del {
                names: args(&["a", "b"]),
                all: false
            }
        );
        assert_eq!(
            user_cmd(&["rm", "--all"]),
            Cmd::Del {
                names: vec![],
                all: true
            }
        );
        assert_eq!(user_cmd(&["ls"]), Cmd::List);
        assert_eq!(
            user_cmd(&["su", "ann", "--fresh"]),
            Cmd::Run {
                name: "ann".into(),
                fresh: true
            }
        );
        assert_eq!(
            user_cmd(&["reset", "ann"]),
            Cmd::Reset { name: "ann".into() }
        );
        assert_eq!(
            user_cmd(&["rename", "ann", "bob"]),
            Cmd::Rename {
                from: "ann".into(),
                to: "bob".into()
            }
        );
        assert_eq!(
            user_cmd(&["path", "ann", "--support"]),
            Cmd::Path {
                name: "ann".into(),
                support: true
            }
        );
        assert_eq!(user_cmd(&["id", "ann"]), Cmd::Info { name: "ann".into() });
    }

    #[test]
    fn run_takes_what_the_guest_takes() {
        let o = parse_args(&args(&[
            "run",
            "ann",
            "--debug",
            "--no-build",
            "--ignore-running",
            "--accounts",
            "x",
            "--",
            "--selftest",
        ]))
        .unwrap();
        assert!(o.debug && o.no_build && o.ignore_running);
        assert_eq!(o.accounts, Some(PathBuf::from("x")));
        assert_eq!(o.app_args, args(&["--selftest"]));
    }

    #[test]
    fn wrong_user_commands_are_errors() {
        for bad in [
            &["fly"][..],
            &["add"],
            &["add", "Ann"],
            &["add", "ann", "bob"],
            &["add", "9lives"],
            &["add", "ann", "--fresh"],
            &["add", "ann", "--from", "a", "--from-me"],
            &["add", "ann", "--debug"],
            &["add", "ann", "--keep"],
            &["del"],
            &["del", "ann", "--all"],
            &["list", "ann"],
            &["run"],
            &["run", "a", "b"],
            &["rename", "a"],
            &["path", "ann", "--fresh"],
            &["reset", "ann", "--no-build"],
        ] {
            assert!(parse_args(&args(bad)).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn a_user_name_is_a_safe_folder_name() {
        let (long, too_long) = ("a".repeat(32), "a".repeat(33));
        for good in ["ann", "_x", "a-b_9", long.as_str()] {
            assert!(valid_name(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "Ann",
            "9a",
            "-a",
            "a b",
            "a/b",
            "..",
            "a.b",
            too_long.as_str(),
        ] {
            assert!(valid_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_is_known_about_a_user_survives_the_file() {
        let m = Meta {
            created: 100,
            last_run: Some(250),
            runs: 3,
            from: "me".into(),
            note: "0.9 data".into(),
        };
        assert_eq!(Meta::parse(&m.render()), m);
        assert_eq!(Meta::parse(""), Meta::default());
        let odd = Meta::parse("runs=many\nnothing\ncreated=7\nfuture=1\n");
        assert_eq!((odd.created, odd.runs), (7, 0));
    }

    #[test]
    fn times_and_sizes_are_in_words() {
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(1_000, 700), "5 min ago");
        assert_eq!(ago(20_000, 20_000 - 7_300), "2 h ago");
        assert_eq!(ago(200_000, 200_000 - 90_000), "1 day ago");
        assert_eq!(ago(1_000_000, 1_000_000 - 3 * 86_400), "3 days ago");
        assert_eq!(ago(5, 10), "just now", "a clock that went back");
        assert_eq!(human_bytes(12), "12 B");
        assert_eq!(human_bytes(2048), "2.0 KiB");
        assert_eq!(human_bytes(3 * 1024 * 1024), "3.0 MiB");
        assert_eq!(data_label(0, 0), "empty");
        assert_eq!(data_label(1, 10), "1 file, 10 B");
        assert_eq!(data_label(3, 2048), "3 files, 2.0 KiB");
    }

    #[test]
    fn the_list_has_a_line_per_user() {
        assert!(format_list(&[], 0).contains("user add NAME"));
        let rows = [
            Row {
                name: "ann".into(),
                meta: Meta {
                    created: 1_000,
                    last_run: None,
                    runs: 0,
                    from: String::new(),
                    note: String::new(),
                },
                files: 0,
                bytes: 0,
            },
            Row {
                name: "old_timer".into(),
                meta: Meta {
                    created: 1_000,
                    last_run: Some(90_000),
                    runs: 12,
                    from: "me".into(),
                    note: "slow start".into(),
                },
                files: 4,
                bytes: 4096,
            },
        ];
        let text = format_list(&rows, 100_000);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("NAME") && lines[0].ends_with("NOTE"));
        assert!(
            lines[1].starts_with("ann") && lines[1].contains("never") && lines[1].contains("empty")
        );
        assert!(lines[2].starts_with("old_timer") && lines[2].contains("12"));
        assert!(lines[2].ends_with("slow start (from me)"));
        assert!(
            lines.iter().all(|l| *l == l.trim_end()),
            "no trailing blanks"
        );
    }

    #[test]
    fn info_says_what_the_user_holds() {
        let row = Row {
            name: "ann".into(),
            meta: Meta {
                created: 10,
                last_run: Some(20),
                runs: 2,
                from: String::new(),
                note: "first week".into(),
            },
            files: 2,
            bytes: 100,
        };
        let t = describe_account(
            &row,
            100,
            Path::new("/a/home"),
            Path::new("/a/home/.config/cursorpie"),
            &args(&["welcome_shown", "config.json"]),
        );
        assert!(t.contains("User:      ann") && t.contains("Runs:      2"));
        assert!(t.contains("Note:      first week") && !t.contains("From:"));
        assert!(t.contains("Holds:     config.json, welcome_shown"));
    }

    #[test]
    fn my_own_data_folder_is_found_the_way_the_program_finds_it() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |n: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == n)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert_eq!(
            real_support(Sys::Linux, &env(&[("HOME", "/home/ann")])),
            Some(PathBuf::from("/home/ann/.config/cursorpie"))
        );
        assert_eq!(
            real_support(
                Sys::Linux,
                &env(&[("HOME", "/home/ann"), ("XDG_CONFIG_HOME", "/x")])
            ),
            Some(PathBuf::from("/x/cursorpie"))
        );
        assert_eq!(
            real_support(Sys::Mac, &env(&[("HOME", "/Users/ann")])),
            Some(PathBuf::from(
                "/Users/ann/Library/Application Support/CursorPie"
            ))
        );
        assert_eq!(
            real_support(Sys::Windows, &env(&[("APPDATA", "C:/R")])),
            Some(PathBuf::from("C:/R/CursorPie"))
        );
        assert_eq!(real_support(Sys::Linux, &env(&[])), None);
    }

    #[test]
    fn what_a_user_left_is_listed() {
        assert!(describe_account_listing(&[]).contains("empty"));
        assert!(describe_account_listing(&args(&["b", "a"])).contains("a, b"));
    }
}
