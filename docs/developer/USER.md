# Seeing what a new user sees

`cargo run` starts CursorPie with **your** home folder: your `config.json`, your profiles, the welcome guide you
dismissed long ago, your autostart entry, your browsers already wired up. That is the program as its author knows it. A
person who has just installed it meets something else: no settings, the default pie, the welcome guide, an empty
profile list. Bugs hide in that difference (a default that was never looked at, a first start that needs a file that is
only there on your machine).

`cargo tools user` starts the program the way that person meets it.

```sh
cargo tools user                # release build, brand-new user, welcome guide opens
cargo tools user --keep         # the same user again: second start, the day after
cargo tools user --clean        # throw the new user away
cargo tools user --dry-run      # print what would happen and do none of it
```

## What it does

1. Builds the **release** build (`cargo build --release`), because that is what people install. A debug build is much
   slower and feels different; `--debug` uses it anyway when you only want a fast compile, `--no-build` starts what is
   already built.
2. Empties `target/user/` (the new user becomes new again) and makes an empty `home/` in it. `--keep` skips the
   emptying.
3. Starts the program with the variables its data folder is made from pointed at that `home/`
   (see `support_dir_from` in `src/config/store.rs`):

   | System | Changed | Data folder the program uses |
   |---|---|---|
   | Linux | `HOME`; `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME` removed | `target/user/home/.config/cursorpie` |
   | macOS | `HOME` | `target/user/home/Library/Application Support/CursorPie` |
   | Windows | `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`; `HOMEDRIVE`, `HOMEPATH` removed | `target\user\home\AppData\Roaming\CursorPie` |

   On Linux `XAUTHORITY` is pinned to your real `~/.Xauthority` when it is not set, or the X server would refuse the
   window. Nothing in the app is changed for this and nothing outside `target/user/` is written: your own settings
   stay as they are.
4. When the program quits, lists what it left in the data folder, so you can see what a first run writes
   (`config.json`, `welcome_shown`, ...).

Everything after `--` goes to the program: `cargo tools user -- --touchpad-debug 5`.

## Several users

The guest above is one person who is new every time. A developer also needs people who are **not** new, and more than
one: the one who has used the last version for a month and now meets this one, the one with a hundred slices, the one
who never opened Settings. `user` keeps named users for that, with the verbs of a Unix system:

```sh
cargo tools user add ann                       # an empty user, like the guest but one that stays
cargo tools user add old --from-me             # a copy of YOUR data folder: your config, flows, profiles
cargo tools user add odd --config bad.json     # starts with this file as its config.json
cargo tools user add ann2 --from ann           # a snapshot of ann: try a change on it, throw it away
cargo tools user run ann                       # start the program as ann (data is kept between runs)
cargo tools user run ann --fresh               # empty ann's data first, then start
cargo tools user list                          # who there is, when last run, how much data
cargo tools user info ann                      # details and the files in ann's data folder
cargo tools user reset ann                     # empty ann's data, keep ann
cargo tools user rename ann bob
cargo tools user del ann2                      # remove one user (or several), with the data
cargo tools user del --all
cd "$(cargo tools user path ann --support)"    # go and look at ann's files
```

| Command | Does | Unix cousin (also accepted as a word) |
|---|---|---|
| `add NAME` | makes a user; `--from USER`, `--from-me` or `--config FILE` give it data, `--note TEXT` a reminder | `useradd` |
| `del NAME...`, `del --all` | removes users and their data | `userdel`, `rm` |
| `list` | one line per user: made, last run, runs, data, note | `ls` |
| `run NAME` | starts the program as that user; takes `--debug`, `--no-build`, `--ignore-running` and `-- ARGS` like the guest | `su` |
| `reset NAME` | empties the data, keeps the user and its history | |
| `rename OLD NEW` | renames | `mv` |
| `path NAME` | prints the home folder (`--support`: the data folder), nothing else, for scripts | |
| `info NAME` | what is known about the user and what its data folder holds | `id`, `show` |

Every command takes `--dry-run` (print and do nothing) and `--accounts DIR` (another folder for the users).

A user's name follows the rule of `useradd`: lowercase letters, digits, `_` and `-`, starting with a letter or `_`, at
most 32 characters. That also makes it a safe folder name on every system.

### What a user is

A folder, `target/accounts/NAME/`:

| What | Is |
|---|---|
| `home/` | the home folder the program is pointed at, the same way as for the guest (the table above) |
| `account.txt` | when the user was made, when it last ran and how many times, where its data came from, the note |
| `.cursorpie-user` | the marker that says this tool made the folder: only such a folder is ever removed |

The program is not told it is a named user: it sees a home folder with or without data, as it would on any machine.
`cargo clean` removes the users with the rest of `target/`; to keep one, copy `home/` out or use `--accounts` to put
the users somewhere else.

### What to use which for

- **The upgrade path.** Make a user with data written by the **last release** (`add old --from-me` while you run the old
  build, or `add old --config old-config.json`), then run the new build as that user. What a person who updates sees is
  what the config of the old version turns into: a field that was renamed, a default that changed under a saved choice.
- **A change that edits the configuration.** `add try --from old`, run it, look at what changed with `info try`, and
  `del try`. The original is not touched.
- **A broken configuration.** `add odd --config broken.json` is the way to see that CursorPie starts, and says what is
  wrong, when its config is damaged.
- **Two people at once is not possible**: only one copy of CursorPie runs at a time, so `run` stops with a message while
  another copy (the guest, a user, or your own) is running.
- **Room to experiment.** `add lab --from-me`, break it as much as you like, `run lab --fresh` or `del lab`: your own
  settings are never at risk, because the program only ever sees the home folder of the user it was started for.

## What to look at

A first-run pass, in the order a new user goes through it:

- the welcome guide opens (`src/config/first_run.rs`), its pages fit, the last page's choices do what they say;
- the default pie, the default profiles and the default settings are what you want a stranger to start with;
- the first hold of the button or the key combination shows the pie;
- Settings opens on a sensible tab, with empty lists that explain themselves instead of looking broken;
- quitting and starting again (`--keep`) does not show the welcome guide a second time, and the choices you made are
  still there.

The checklists of the platforms (`WINDOWS_MIGRATION.md`, `LINUX_MIGRATION.md`, `UI_DESIGN.md`) say what to check on each
screen; this command is the way to reach them from a clean state without deleting your own files.

## What it does not simulate

It lives inside the home folder, so what lives outside is not a new user's:

- **System permissions.** macOS Accessibility, the `input` group and the udev rule on Linux belong to the system and to
  the program file, not to the home folder. A real new user may be asked for them where you were not. Test those with a
  fresh account or a fresh virtual machine.
- **Browsers.** The empty home holds no browser profiles, so no browser is found and the bridge is not registered
  (`src/bridge/install.rs`).
- **The update check.** A program in `target/` is never replaced (`Blocker::BuildFolder` in `src/update/install.rs`), so
  *Install update* cannot be tried here. See [UPDATES_TESTING.md](UPDATES_TESTING.md).
- **The Windows registry.** *Start at login* on Windows writes to the real registry, which no folder can hide. Switch
  it off again before you quit. On Linux and macOS the login entry is a file in the home folder, so it stays in the
  sandbox.
- **The installer.** The package a person unpacks (tarball, AppImage, Setup) is not the program in `target/release`.
  Try those with `scripts/package-linux.sh`, `scripts/package-appimage.sh` or `scripts/package-windows.ps1`.

## Safety

- Only one copy of CursorPie runs at a time (a second one hands over and exits). If yours is running, `user` stops
  with a message instead of starting a program that would end at once; `--ignore-running` starts anyway.
- The folder is emptied only when `user` made it (it holds a `.cursorpie-user` file) or when it is empty or
  missing. `--dir PATH` can therefore never point the wipe at a folder of yours; it refuses and says why.

The decisions (the environment, the data folder, what may be wiped, the arguments of the build, the names and the
commands, the table of `list`) are pure functions with unit tests in `tools/src/user.rs`. `--from-me` copies files
and nothing else: links and sockets are left behind, and nothing is ever written to your own folder.
