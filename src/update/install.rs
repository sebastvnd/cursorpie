//! Installing the newest release: finding the right package, downloading it, checking it and
//! swapping it in. The same steps on macOS, Windows and Linux; only the last two differ.
//!
//! | Step | What happens |
//! |---|---|
//! | choose | the release's package for this system: [`asset_name`] (and [`build_asset`] for the build that keeps the diagnostic log) |
//! | download | with the system's `curl`, from the release's own address, never from an address in the answer |
//! | check | the size and the SHA-256 that GitHub publishes for the file ([`verify`]); with no checksum nothing is installed |
//! | stage | macOS: the app is copied out of the disk image next to the installed one; Linux: the program is unpacked from the archive next to the installed one; both are started once with `--selftest`; Windows: the Setup program is kept as it is |
//! | swap | after CursorPie quit: macOS and Linux replace the old copy and start the new one (`APPLY_SCRIPT`); Windows runs Setup without wizard pages but with its progress window, which replaces the files and starts the new one |
//!
//! An AppImage is never updated in place (its program is inside a read-only mount of the file): the
//! person is told to download the new AppImage ([`Blocker::AppImage`]).
//!
//! A Linux copy in a folder the person cannot write to (`install.sh` without `--user` puts it in
//! `/usr/local/bin`) is updated too, when `pkexec` is there: the program is staged in the updates
//! folder, and after CursorPie quit the swap asks for the administrator's password (`ROOT_SWAP`).
//! Nobody can change the new program between the check and the swap, because the swap copies it
//! into the folder first and compares that copy with the SHA-256 made when it was staged.
//!
//! Everything up to *stage* runs while CursorPie keeps working, on a worker thread, and any failure
//! leaves the installed copy exactly as it was. Only an ordinary install is updated: a copy run from
//! a build folder, from an unzipped Windows download or from a folder the user cannot write to is
//! left alone and the person is sent to the release page (see [`InstallError`]).

use super::{CHECK_TIMEOUT_S, Failure, MAX_ANSWER_BYTES, Version, note_detail, sha256};
use crate::about::{
    APP_NAME, LATEST_RELEASE_API_URL, LATEST_RELEASE_URL, RELEASES_URL, SELFTEST_ARG,
};
use crate::config::app_support_dir;
use crate::msg::{Msg, Notifier};
use crate::platform::http::{self, HttpError};
use crate::platform::{self, Os};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

/// Longest a download takes before it is given up, in seconds. A transfer that has almost stopped
/// is given up much sooner (see `Client::download_args` in `platform::http`), so this only bounds a
/// slow link that still moves: half an hour is 30 MB at 20 KB/s.
const DOWNLOAD_TIMEOUT_S: u64 = 1800;

/// How many times the download of the package is tried (a broken connection, a package that does
/// not match its checksum) before the person is told.
const DOWNLOAD_ATTEMPTS: u64 = 3;

/// How much of the release page is read to find the tag in it (see [`page_release`]). The tag is in
/// the `<head>`, which is far smaller than this.
const PAGE_HEAD_BYTES: u64 = 512 * 1024;

/// Biggest package that is downloaded. The packages are a few MiB.
const MAX_PACKAGE_BYTES: u64 = 200 * 1024 * 1024;

/// Biggest checksum file that is read.
const MAX_CHECKSUM_BYTES: u64 = 4 * 1024;

/// Folder of the downloaded package, inside the app support directory. Emptied before every download.
const UPDATES_DIR: &str = "updates";

/// What the swap leaves next to the installed copy while it works.
const NEW_SUFFIX: &str = ".cursorpie-new";

/// How Setup is started on Windows: no wizard pages and no message boxes, but with its small
/// progress window (`/SILENT`, not `/VERYSILENT`: CursorPie has quit by then, and a replacement that
/// takes minutes with nothing on screen looks like a crash), no restart of the PC, the "start at
/// login" task left as the person has it, and the new program started when it is done
/// (`installer/cursorpie.iss` reads `RESTARTAPP`).
const SETUP_ARGS: [&str; 5] = [
    "/SILENT",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/MERGETASKS=!startup",
    "/RESTARTAPP=1",
];

/// The swap on macOS and Linux, run by `/bin/sh` after CursorPie quit. Arguments: the process id to
/// wait for, the staged copy, the installed copy and the mode (`mac` or anything else). The installed
/// copy is moved aside first and moved back when the new one cannot take its place, so the person
/// always has a program to start; the program is started in every case but "the old one is still
/// running".
const APPLY_SCRIPT: &str = r#"#!/bin/sh
pid=$1
staged=$2
target=$3
mode=$4
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 100 ]; do
    sleep 0.3
    n=$((n + 1))
done
if kill -0 "$pid" 2>/dev/null; then
    rm -rf "$staged"
    exit 1
fi
old="$target.cursorpie-old"
rm -rf "$old"
if mv "$target" "$old"; then
    if mv "$staged" "$target"; then
        rm -rf "$old"
    else
        mv "$old" "$target"
    fi
fi
rm -rf "$staged"
case "$mode" in
    mac) open "$target" ;;
    *) nohup "$target" >/dev/null 2>&1 & ;;
esac
"#;

/// The swap of a Linux copy that only an administrator can write to, run by `/bin/sh` after
/// CursorPie quit. Arguments: the process id to wait for, the staged program, the installed program
/// and the SHA-256 of the staged program. The part that needs the administrator is [`ROOT_SWAP`],
/// given to `pkexec` as text so nothing that the person's own programs can write is run as root.
/// Whatever `pkexec` says (a wrong or cancelled password, no agent to ask it), the program is
/// started afterwards: the new one when it went in, the old one when it did not.
const APPLY_ROOT_SCRIPT: &str = r#"#!/bin/sh
pid=$1
staged=$2
target=$3
want=$4
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 100 ]; do
    sleep 0.3
    n=$((n + 1))
done
if kill -0 "$pid" 2>/dev/null; then
    rm -rf "$staged"
    exit 1
fi
"${PKEXEC:-/usr/bin/pkexec}" /bin/sh -c '@ROOT@' sh "$staged" "$target" "$want" >/dev/null 2>&1
rm -rf "$staged"
nohup "$target" >/dev/null 2>&1 &
"#;

/// What runs as root (see [`APPLY_ROOT_SCRIPT`]); arguments: the staged program, the installed
/// program, the SHA-256 the staged program must have. The program is copied (not moved) into the
/// folder of the installed one, so it gets what that folder gives new files, including the SELinux
/// type on Fedora; the copy is what is compared with the checksum, so a staged file that was
/// changed meanwhile is never installed; then one rename puts it in place (the old program, which
/// may still be running, is not written to). It holds no single quote, it is given to `sh -c` in
/// single quotes.
const ROOT_SWAP: &str = r#"staged=$1; target=$2; want=$3; new="$target.cursorpie-new"
rm -f "$new"
cp "$staged" "$new" || exit 1
got=$(sha256sum "$new" | cut -d" " -f1)
if [ -z "$want" ] || [ "$got" != "$want" ]; then rm -f "$new"; exit 1; fi
chmod 755 "$new" || { rm -f "$new"; exit 1; }
command -v restorecon >/dev/null 2>&1 && restorecon "$new" >/dev/null 2>&1
mv -f "$new" "$target" || { rm -f "$new"; exit 1; }"#;

/// Where `pkexec` is looked for (the program that asks for the administrator's password).
const PKEXEC: &str = "/usr/bin/pkexec";

// ---------------------------------------------------------------------------- the release

/// One file attached to a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    /// The file name, letters, digits, `.`, `_` and `-` only.
    pub name: String,
    /// Its size in bytes (0 = not said).
    pub size: u64,
    /// The SHA-256 GitHub publishes for it, 64 lower-case hex digits.
    pub digest: Option<String>,
}

/// The newest stable release as far as an update needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The tag, `v` and the version, or the version alone: the only forms an address is made from.
    pub tag: String,
    pub assets: Vec<Asset>,
    /// The release was not read from GitHub's API but made from the tag on the release page (the API
    /// refused: its limit of requests for one address, a proxy). Its `assets` are then the names the
    /// release workflow gives its files, not a list of what is there, and its checksums can only
    /// come from the `.sha256` files.
    pub from_page: bool,
}

/// A name that is safe in a file path and in an address.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// 64 hex digits, lower-cased.
fn hex64(text: &str) -> Option<String> {
    let t = text.trim();
    (t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| t.to_ascii_lowercase())
}

/// Reads the answer of GitHub's "latest release". `None` for a draft, a pre-release, a tag that is
/// not `vX.Y.Z` or `X.Y.Z`, or text that is not JSON. Assets with an unsafe name are left out.
pub fn parse_release(json: &str) -> Option<Release> {
    let answer: serde_json::Value = serde_json::from_str(json).ok()?;
    let flagged = |key: &str| answer.get(key).and_then(serde_json::Value::as_bool) == Some(true);
    if flagged("draft") || flagged("prerelease") {
        return None;
    }
    let tag = answer.get("tag_name")?.as_str()?.to_string();
    let version = Version::parse(&tag)?;
    if tag != format!("v{version}") && tag != version.to_string() {
        return None;
    }
    let mut assets = Vec::new();
    let listed = answer.get("assets").and_then(serde_json::Value::as_array);
    for item in listed.into_iter().flatten() {
        let Some(name) = item.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        if !plain_name(name) {
            continue;
        }
        let size = item.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
        let digest = item
            .get("digest")
            .and_then(|d| d.as_str())
            .and_then(|d| d.strip_prefix("sha256:"))
            .and_then(hex64);
        assets.push(Asset {
            name: name.to_string(),
            size,
            digest,
        });
    }
    Some(Release {
        version,
        tag,
        assets,
        from_page: false,
    })
}

/// The newest release as the release page names it: the tag in the page's own address (the
/// `<head>` of `releases/latest` holds `.../releases/tag/v0.10.1`). This is the way round when
/// GitHub's API says no, which it does for every request after the 60th in an hour from one address,
/// and a school, an office or a mobile operator shares one address between many people. It costs no
/// request to the API, and the address it reads is a constant ([`LATEST_RELEASE_URL`]); the tag is
/// checked like any other (see [`tag_in_page`]).
pub fn page_release() -> Option<(Version, String)> {
    let head = http::get_head(LATEST_RELEASE_URL, CHECK_TIMEOUT_S, PAGE_HEAD_BYTES).ok()?;
    tag_in_page(&String::from_utf8_lossy(&head))
}

/// The first `/releases/tag/<tag>` in `html` whose tag is `vX.Y.Z` or `X.Y.Z` and that ends there
/// (a pre-release such as `v0.10.1-beta` is not a stable release and is skipped).
pub fn tag_in_page(html: &str) -> Option<(Version, String)> {
    const MARK: &str = "/releases/tag/";
    let mut rest = html;
    while let Some(at) = rest.find(MARK) {
        rest = &rest[at + MARK.len()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
            .unwrap_or(rest.len());
        let tag = &rest[..end];
        let ends_there = rest[end..].chars().next().is_none_or(|c| {
            matches!(c, '"' | '\'' | '<' | '>' | '?' | '#' | '&') || c.is_whitespace()
        });
        if ends_there
            && let Some(version) = Version::parse(tag)
            && (tag == format!("v{version}") || tag == version.to_string())
        {
            return Some((version, tag.to_string()));
        }
    }
    None
}

/// A release made from a tag alone (see [`Release::from_page`]): the packages of both builds and
/// the `.sha256` file of each, under the names the release workflow gives them.
fn release_from_tag(version: Version, tag: String, standard: &str) -> Release {
    let mut assets = Vec::new();
    for build in [Build::Standard, Build::Log] {
        let name = build_asset(standard, build);
        assets.push(Asset {
            name: format!("{name}.sha256"),
            size: 0,
            digest: None,
        });
        assets.push(Asset {
            name,
            size: 0,
            digest: None,
        });
    }
    Release {
        version,
        tag,
        assets,
        from_page: true,
    }
}

/// The newest stable release: GitHub's API answer, or, when the API cannot be used, the release
/// that the release page names (see [`page_release`]).
fn latest_release(standard: &str) -> Result<Release, InstallError> {
    let failure = match http::get_text(LATEST_RELEASE_API_URL, CHECK_TIMEOUT_S, MAX_ANSWER_BYTES) {
        Ok(json) => match parse_release(&json) {
            Some(release) => return Ok(release),
            None => {
                note_detail("release API: the answer is not a release");
                InstallError::Network(Failure::BadAnswer)
            }
        },
        Err(e) => {
            note_detail(&format!("release API: {}", http::last_detail()));
            InstallError::from(e)
        }
    };
    page_release()
        .map(|(version, tag)| release_from_tag(version, tag, standard))
        .ok_or(failure)
}

/// The address of a file of `release`: GitHub's own download address for its tag. Made here, never
/// taken from the answer, so the answer cannot point the download anywhere else.
pub fn asset_url(release: &Release, name: &str) -> String {
    format!("{RELEASES_URL}/download/{}/{name}", release.tag)
}

/// The checksum in a `.sha256` file as `shasum` writes it: the hash, then the file name.
pub fn parse_checksum_file(text: &str) -> Option<String> {
    hex64(text.split_whitespace().next()?)
}

// ---------------------------------------------------------------------------- choosing

/// Whether an `os-release` file names a distribution of the Fedora family (the `ID` or one of the
/// `ID_LIKE` entries).
fn rpm_family(os_release: &str) -> bool {
    os_release
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            matches!(key.trim(), "ID" | "ID_LIKE").then_some(value)
        })
        .flat_map(|value| value.trim_matches(['"', '\'']).split_whitespace())
        .any(|id| matches!(id, "fedora" | "rhel" | "centos"))
}

/// The package of a release for a system: `arch` is `std::env::consts::ARCH`, `os_release` the text
/// of `/etc/os-release` (Linux only). `None` when the release has no package for it. These are the
/// stable names the release workflow gives its files (`.github/workflows/ci.yml`).
pub fn asset_name(os: Os, arch: &str, os_release: &str) -> Option<&'static str> {
    match os {
        Os::Mac => Some("CursorPie-macos-universal.dmg"),
        Os::Windows => {
            matches!(arch, "x86_64" | "aarch64").then_some("CursorPie-windows-setup.exe")
        }
        Os::Linux if arch != "x86_64" => None,
        Os::Linux if rpm_family(os_release) => Some("CursorPie-fedora-44-x86_64.tar.gz"),
        Os::Linux => Some("CursorPie-ubuntu-24.04-x86_64.tar.gz"),
    }
}

/// Which build of a release is wanted: the ordinary one, or the one that keeps the diagnostic log
/// (`--features debug-log`, see `docs/DEBUGGING.md`, "Developer mode").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    Standard,
    Log,
}

impl Build {
    /// The build this program is.
    pub fn running() -> Build {
        if crate::devmode::LOG_BUILD {
            Build::Log
        } else {
            Build::Standard
        }
    }

    /// A word for the file that remembers a swap (`standard`, `log`).
    pub fn word(self) -> &'static str {
        match self {
            Build::Standard => "standard",
            Build::Log => "log",
        }
    }
}

/// What a run of [`prepare_with`] looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    pub build: Build,
    /// Whether the release of the version that runs now is good enough: the same version in another
    /// build is not an update, but it is what *Install the log build* asks for.
    pub same_version: bool,
}

/// The name of the package of `build`, from the name of the ordinary one: the log build has the same
/// names with `devlog-` after `CursorPie-` (`CursorPie-devlog-windows-setup.exe`). The release
/// workflow builds both (`.github/workflows/ci.yml`).
pub fn build_asset(standard: &str, build: Build) -> String {
    match build {
        Build::Standard => standard.to_string(),
        Build::Log => standard.replacen("CursorPie-", "CursorPie-devlog-", 1),
    }
}

/// Why this copy is not updated in place. Each reason says what is the matter and what the person
/// can do about it ([`Blocker::explain`]); until now all of them were told as one sentence, "not
/// installed in the usual way", and the person was left with the release page and a guess.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// The program could not find out where it is.
    UnknownPath,
    /// A copy run from a build folder (`target/release`).
    BuildFolder,
    /// macOS: the program is not inside a `CursorPie.app`.
    NotABundle,
    /// macOS: the app runs from the disk image or from the temporary place macOS makes for an app
    /// that was opened straight from a download (App Translocation); both are read-only.
    Translocated,
    /// Linux: the program file was replaced while it was running (the path ends in `(deleted)`).
    Replaced,
    /// Windows: the program runs from this folder, not from the one Setup installs to.
    OtherFolder(String),
    /// Windows: the program is the administrator install in `%ProgramFiles%` (*Reinstall as
    /// administrator*). Its files need administrator rights, so the swap is not done in place; a
    /// newer copy offers to update it (`admin::settle`).
    AdminInstall(String),
    /// Windows: `LOCALAPPDATA` is not set.
    NoProfileFolder,
    /// The folder of the program cannot be written to (macOS, or Linux without `pkexec`).
    FolderNotWritable(String),
    /// Linux: the folder is only writable by an administrator and `pkexec` is not installed.
    NoPkexec(String),
    /// Linux: the program belongs to the system's package manager.
    PackageManaged(String),
    /// Linux: the program runs from an AppImage (the file the person downloaded). Its program
    /// is inside a read-only image, so the update is a new AppImage, not a swapped program.
    AppImage(String),
    /// The releases have no package for this system.
    NoPackage(String),
}

impl Blocker {
    /// What is the matter and what to do about it, in sentences for the About tab and the update
    /// sheet. Every one ends with a way forward; *Download page* is always one of them.
    pub fn explain(&self) -> String {
        match self {
            Blocker::UnknownPath => {
                "CursorPie could not find out where its program file is, so it cannot replace it. Download the new version from the release page.".to_string()
            }
            Blocker::BuildFolder => {
                "This copy runs from a build folder (target/release), which an update never replaces. Build it again with cargo, or install a release package.".to_string()
            }
            Blocker::NotABundle => {
                "This copy is not inside a CursorPie app, so there is nothing to replace. Install CursorPie from the disk image on the release page.".to_string()
            }
            Blocker::Translocated => {
                "macOS runs this copy from a temporary read-only place because it was opened straight from the download or from the disk image. Drag CursorPie to your Applications folder, start it from there, and update again.".to_string()
            }
            Blocker::Replaced => {
                "The program file was replaced while CursorPie was running (by a package manager or another update). Quit CursorPie and start it again; it can update itself after that.".to_string()
            }
            Blocker::OtherFolder(folder) => format!(
                "This copy runs from {folder}, not from the folder that Setup installs to. Run CursorPie-windows-setup.exe from the release page once; after that CursorPie updates itself."
            ),
            Blocker::AdminInstall(folder) => format!(
                "CursorPie is installed as administrator in {folder}, and replacing those files needs administrator rights, so it does not update itself there. Download CursorPie-windows-setup.exe from the release page and run it, then start CursorPie: the new version asks whether to update the installed one (Windows asks for your permission, and your settings are kept)."
            ),
            Blocker::NoProfileFolder => {
                "Windows did not tell CursorPie where your program folder is (LOCALAPPDATA is not set), so it cannot find its installed copy. Run CursorPie-windows-setup.exe from the release page.".to_string()
            }
            Blocker::FolderNotWritable(folder) => format!(
                "You cannot write to {folder}, so CursorPie cannot replace itself there. Move CursorPie to a folder you own (for example ~/Applications, or ~/.local/bin on Linux), or update it from an administrator account."
            ),
            Blocker::NoPkexec(folder) => format!(
                "{folder} can only be written by an administrator, and pkexec (polkit) is not installed to ask for the password. Install polkit, or run ./install.sh --user to move CursorPie to ~/.local/bin."
            ),
            Blocker::PackageManaged(path) => format!(
                "{path} belongs to your system's package manager, which is the one to update it (for example apt or dnf). Or run ./install.sh --user to install CursorPie to ~/.local/bin, which it can update itself."
            ),
            Blocker::AppImage(file) => format!(
                "This copy runs from the AppImage {file}, which an update cannot change from inside. Download the new CursorPie-x86_64.AppImage from the release page and replace that file (your settings are kept), or update it with AppImageUpdate."
            ),
            Blocker::NoPackage(system) => format!(
                "The releases have no package for this system ({system}) yet, so there is nothing to install. The release page lists what exists."
            ),
        }
    }
}

/// Where an update of the running copy goes: the app bundle on macOS, the installed `.exe` on
/// Windows, the program on Linux. `None` when this copy is not an ordinary install: a copy run from
/// a build folder (`target/release`), from an unzipped Windows download, or a program that was
/// already replaced. `exe` is the path of the running program, `local_app_data` is `%LOCALAPPDATA%`.
/// `check_target` says why when it is none.
pub fn install_target(os: Os, exe: &str, local_app_data: Option<&str>) -> Option<PathBuf> {
    check_target(os, exe, local_app_data, same_install_path).ok()
}

/// Whether two Windows paths name the same file: the text is compared first (case and slashes do not
/// matter), and when it differs both are resolved by the file system, which turns 8.3 short names
/// (`JOHNDO~1`), junctions and links into the one real path. Without that, an installed copy that
/// was started through such a path was taken for another copy and never updated (the same trap
/// `HANDOVER_ARG` in `about.rs` exists for).
fn same_install_path(a: &str, b: &str) -> bool {
    let text = |p: &str| p.replace('/', "\\").to_lowercase();
    text(a) == text(b)
        || matches!(
            (fs::canonicalize(a), fs::canonicalize(b)),
            (Ok(x), Ok(y)) if text(x.to_string_lossy().as_ref()) == text(y.to_string_lossy().as_ref())
        )
}

/// [`install_target`] with the reason when there is none. `same` tells whether two paths are the
/// same file (a parameter so the rule can be tested without a file system).
fn check_target(
    os: Os,
    exe: &str,
    local_app_data: Option<&str>,
    same: impl Fn(&str, &str) -> bool,
) -> Result<PathBuf, Blocker> {
    let slashes = exe.replace('\\', "/");
    if slashes.contains("/target/release/") || slashes.contains("/target/debug/") {
        return Err(Blocker::BuildFolder);
    }
    match os {
        Os::Mac => {
            if exe.contains("/AppTranslocation/") || exe.starts_with("/Volumes/") {
                return Err(Blocker::Translocated);
            }
            let at = exe
                .find(".app/Contents/MacOS/")
                .ok_or(Blocker::NotABundle)?;
            Ok(PathBuf::from(&exe[..at + ".app".len()]))
        }
        Os::Windows => {
            // the file system's own spelling of a path can start with `\\?\`
            let exe = exe.strip_prefix(r"\\?\").unwrap_or(exe);
            let local = local_app_data
                .filter(|l| !l.trim().is_empty())
                .ok_or(Blocker::NoProfileFolder)?
                .trim_end_matches(['\\', '/']);
            let installed = format!(r"{local}\Programs\{APP_NAME}\cursorpie.exe");
            if same(exe, &installed) {
                Ok(PathBuf::from(exe))
            } else {
                // by hand: a Windows path is not one on the system the tests run on
                let folder = exe
                    .rsplit_once(['\\', '/'])
                    .map_or(exe, |(folder, _)| folder);
                Err(Blocker::OtherFolder(folder.to_string()))
            }
        }
        Os::Linux => {
            if exe.ends_with(" (deleted)") {
                Err(Blocker::Replaced)
            } else {
                Ok(PathBuf::from(exe))
            }
        }
    }
}

// ---------------------------------------------------------------------------- errors

/// Why an update could not be installed. In every case the installed copy is untouched, and the
/// release page is still the way to update by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallError {
    /// The release has no package for this system, or no newer release exists any more.
    NoPackage,
    /// The release is there but none of its files are: it is still being published.
    NotPublishedYet,
    /// This copy is not an ordinary install, or its folder cannot be written.
    NotInstalled,
    /// The release gives no checksum to check the download with.
    NoChecksum,
    /// The release or the package could not be fetched.
    Network(Failure),
    /// The download is not the file the release published.
    Corrupt,
    /// The package could not be opened, or does not hold CursorPie.
    Unpack,
    /// The disk has no room for the download or for the new copy.
    NoSpace,
    /// The downloaded program does not start on this system.
    SelfTest,
    /// The step that swaps the files could not be started.
    Launch,
}

impl InstallError {
    /// One sentence for the About tab.
    pub fn explain(self) -> &'static str {
        match self {
            InstallError::NoPackage => "This release has no package for this system.",
            InstallError::NotPublishedYet => {
                "The new release is still being published: its files are not all there yet. Try again in a few minutes."
            }
            InstallError::NotInstalled => {
                "This copy of CursorPie was not installed in the usual way, or its folder cannot be written."
            }
            InstallError::NoChecksum => {
                "The release does not publish a checksum to check the download with. If it came out a moment ago, its files may still be uploading: try again in a few minutes."
            }
            InstallError::Network(why) => why.explain(),
            InstallError::Corrupt => {
                "The download is not the file the release published, so it was thrown away."
            }
            InstallError::Unpack => "The downloaded package could not be opened.",
            InstallError::NoSpace => {
                "There is not enough free disk space to install the update. Free some space and try again."
            }
            InstallError::SelfTest => "The downloaded program does not start on this system.",
            InstallError::Launch => "The step that replaces CursorPie could not be started.",
        }
    }
}

impl From<HttpError> for InstallError {
    fn from(e: HttpError) -> Self {
        InstallError::Network(Failure::from(e))
    }
}

// ---------------------------------------------------------------------------- checking

/// Checks the downloaded file against what the release says: the size (when it says one) and the
/// SHA-256.
///
/// # Errors
///
/// [`InstallError::Corrupt`] when either differs or the file cannot be read.
pub fn verify(package: &Path, size: u64, expected_hex: &str) -> Result<(), InstallError> {
    let len = fs::metadata(package)
        .map_err(|_| InstallError::Corrupt)?
        .len();
    if size != 0 && len != size {
        return Err(InstallError::Corrupt);
    }
    let actual = sha256::file_hex(package).map_err(|_| InstallError::Corrupt)?;
    if actual.eq_ignore_ascii_case(expected_hex) {
        Ok(())
    } else {
        Err(InstallError::Corrupt)
    }
}

// ---------------------------------------------------------------------------- staging

/// An update that is downloaded, checked and ready to be swapped in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    pub version: Version,
    /// The build the package is.
    pub build: Build,
    pub os: Os,
    /// The downloaded file (the Setup program on Windows).
    pub package: PathBuf,
    /// What replaces the installed copy: the new app bundle or program next to it (macOS, Linux), the
    /// Setup program itself (Windows).
    pub staged: PathBuf,
    /// The installed copy that is replaced.
    pub target: PathBuf,
    /// Linux, a folder that only an administrator can write to: the SHA-256 of the staged program,
    /// which the swap (run with the administrator's rights) checks again. `None` for an ordinary
    /// install.
    pub root_sha256: Option<String>,
}

/// `target`'s name and `suffix`, in the same folder (the same file system, so a rename is atomic).
fn sibling(target: &Path, suffix: &str) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    target.with_file_name(name)
}

/// Whether files can be made in `dir`: the swap needs it, and an app in `/Applications` or
/// `/usr/local/bin` that the person cannot write to is not updated behind their back.
fn can_write(dir: &Path) -> bool {
    let probe = dir.join(".cursorpie-write-test");
    let ok = fs::File::create(&probe).is_ok();
    let _ = fs::remove_file(&probe);
    ok
}

/// Runs `program` with `args` and no input or output; whether it ended well.
fn succeeds(program: impl AsRef<std::ffi::OsStr>, args: &[&std::ffi::OsStr]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Runs `program` with `args` and no input or output; how it ended (`None`: it could not be started
/// or was ended by a signal). For the steps whose failure the person is told about in one sentence
/// only: the code goes to the log.
fn exit_code(program: impl AsRef<std::ffi::OsStr>, args: &[&std::ffi::OsStr]) -> Option<i32> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .and_then(|s| s.code())
}

/// The last `max` characters of `text`, trimmed and on one line: the end of what a program said is
/// the part that names the cause.
fn tail(text: &str, max: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let skip = one_line.chars().count().saturating_sub(max);
    one_line.chars().skip(skip).collect()
}

/// Starts `program --selftest` (see [`SELFTEST_ARG`]): whether the program runs on this system.
/// When it does not, what it said (a missing library, a C library that is too old) is kept for the
/// person (see [`note_detail`]): "does not start on this system" alone cannot be acted on.
fn starts(program: &Path) -> bool {
    let output = Command::new(program)
        .arg(SELFTEST_ARG)
        .stdin(Stdio::null())
        .output();
    match output {
        Ok(out) if out.status.success() => true,
        Ok(out) => {
            let said = String::from_utf8_lossy(&out.stderr);
            note_detail(&format!(
                "the new program ended with {:?} when started to test it: {}",
                out.status.code(),
                tail(&said, 300)
            ));
            false
        }
        Err(e) => {
            note_detail(&format!("the new program could not be started: {e}"));
            false
        }
    }
}

/// macOS: copies `CursorPie.app` out of the disk image to `target`'s folder and starts it once.
fn stage_mac(package: &Path, target: &Path, dir: &Path) -> Result<PathBuf, InstallError> {
    use std::ffi::OsStr;
    let mount = dir.join("mount");
    fs::create_dir_all(&mount).map_err(|_| {
        diag::log!("ui", "unpack_failed", step = "mount_dir");
        InstallError::Unpack
    })?;
    let attach = [
        "attach",
        "-nobrowse",
        "-readonly",
        "-noverify",
        "-noautoopen",
        "-quiet",
        "-mountpoint",
    ];
    let mut args: Vec<&OsStr> = attach.iter().map(|a| OsStr::new(*a)).collect();
    args.push(mount.as_os_str());
    args.push(package.as_os_str());
    let attached = exit_code("hdiutil", &args);
    if attached != Some(0) {
        diag::log!("ui", "unpack_failed", step = "attach", code = attached);
        note_detail(&format!("hdiutil attach ended with {attached:?}"));
        return Err(InstallError::Unpack);
    }
    let staged = sibling(target, NEW_SUFFIX);
    let copied = copy_app(&mount.join(format!("{APP_NAME}.app")), &staged);
    // the image must be let go of whatever happened; `-force` for a Finder that still looks at it
    let detach = [
        OsStr::new("detach"),
        mount.as_os_str(),
        OsStr::new("-quiet"),
    ];
    if !succeeds("hdiutil", &detach) {
        let forced = [
            OsStr::new("detach"),
            mount.as_os_str(),
            OsStr::new("-force"),
            OsStr::new("-quiet"),
        ];
        succeeds("hdiutil", &forced);
    }
    copied?;
    let program = staged.join("Contents").join("MacOS").join(APP_NAME);
    if !starts(&program) {
        let _ = fs::remove_dir_all(&staged);
        return Err(InstallError::SelfTest);
    }
    Ok(staged)
}

/// macOS: `ditto` copies the bundle with everything macOS keeps on its files; an app that does not
/// hold the program is refused.
fn copy_app(app: &Path, staged: &Path) -> Result<(), InstallError> {
    let program = app.join("Contents").join("MacOS").join(APP_NAME);
    if !program.is_file() {
        diag::log!("ui", "unpack_failed", step = "no_program");
        return Err(InstallError::Unpack);
    }
    let _ = fs::remove_dir_all(staged);
    let copied = exit_code("ditto", &[app.as_os_str(), staged.as_os_str()]);
    if copied == Some(0) {
        Ok(())
    } else {
        diag::log!("ui", "unpack_failed", step = "copy", code = copied);
        note_detail(&format!("ditto ended with {copied:?}"));
        let _ = fs::remove_dir_all(staged);
        Err(InstallError::Unpack)
    }
}

/// Linux: unpacks the archive, copies the program next to the installed one (into the updates
/// folder when only an administrator can write next to it: `root`) and starts it once.
fn stage_linux(
    package: &Path,
    target: &Path,
    dir: &Path,
    root: bool,
) -> Result<PathBuf, InstallError> {
    use std::ffi::OsStr;
    let unpacked = dir.join("unpacked");
    fs::create_dir_all(&unpacked).map_err(|e| {
        note_detail(&format!("making {}: {e}", unpacked.display()));
        InstallError::Unpack
    })?;
    let args = [
        OsStr::new("-xzf"),
        package.as_os_str(),
        OsStr::new("-C"),
        unpacked.as_os_str(),
    ];
    let untarred = exit_code("tar", &args);
    if untarred != Some(0) {
        note_detail(&format!("tar ended with {untarred:?}"));
        return Err(InstallError::Unpack);
    }
    // the archive holds one folder, `cursorpie-<version>-linux-<arch>`, with the program in it
    let found = fs::read_dir(&unpacked)
        .map_err(|_| InstallError::Unpack)?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("cursorpie"))
        .find(|program| program.is_file())
        .ok_or(InstallError::Unpack)?;
    let staged = if root {
        dir.join("cursorpie-new")
    } else {
        sibling(target, NEW_SUFFIX)
    };
    let _ = fs::remove_file(&staged);
    fs::copy(&found, &staged).map_err(|e| {
        note_detail(&format!("copying the program to {}: {e}", staged.display()));
        InstallError::Unpack
    })?;
    if crate::platform::make_executable(&staged).is_err() || !starts(&staged) {
        let _ = fs::remove_file(&staged);
        return Err(InstallError::SelfTest);
    }
    Ok(staged)
}

/// Makes the package ready to be swapped in (see the table at the top).
fn stage(
    version: Version,
    build: Build,
    os: Os,
    package: PathBuf,
    target: PathBuf,
    dir: &Path,
    needs_password: bool,
) -> Result<Staged, InstallError> {
    let root = needs_password && os == Os::Linux;
    let staged = match os {
        Os::Windows => package.clone(),
        Os::Mac => stage_mac(&package, &target, dir)?,
        Os::Linux => stage_linux(&package, &target, dir, root)?,
    };
    // the swap with the administrator's rights compares the program with this
    let root_sha256 = if root {
        Some(sha256::file_hex(&staged).map_err(|_| InstallError::Unpack)?)
    } else {
        None
    };
    Ok(Staged {
        version,
        build,
        os,
        package,
        staged,
        target,
        root_sha256,
    })
}

// ---------------------------------------------------------------------------- the worker

/// Folder of the downloaded package, emptied and made again.
/// How much room an update needs: the download, the copy next to the installed one and some slack,
/// from the size of the package (at least [`MIN_FREE_BYTES`]).
fn space_needed(package_bytes: u64) -> u64 {
    package_bytes.saturating_mul(3).max(MIN_FREE_BYTES)
}

/// The least room an update is checked for.
const MIN_FREE_BYTES: u64 = 64 * 1024 * 1024;

/// Writes `bytes` of zeros to a file in `folder` and removes it again: the way to ask a disk whether
/// it has the room, the same on every OS (the system calls that report it differ, and a
/// subprocess such as `curl`, `ditto` or `tar` that ran out of room only says that it failed).
fn probe_space(folder: &Path, bytes: u64) -> io::Result<()> {
    use std::io::Write;
    let probe = folder.join(".cursorpie-space-check");
    let result = (|| {
        let mut file = fs::File::create(&probe)?;
        let chunk = vec![0u8; 1024 * 1024];
        let mut left = bytes;
        while left > 0 {
            let n = usize::try_from(left.min(chunk.len() as u64)).unwrap_or(chunk.len());
            file.write_all(&chunk[..n])?;
            left -= n as u64;
        }
        file.sync_all()
    })();
    let _ = fs::remove_file(&probe);
    result
}

/// Whether one of `folders` has no room for `bytes`. A folder that cannot be probed for another
/// reason (permissions, a missing folder) does not count: that is not a full disk.
fn is_short_of_space(folders: &[&Path], bytes: u64) -> bool {
    folders.iter().any(|f| {
        probe_space(f, bytes)
            .err()
            .is_some_and(|e| platform::is_disk_full(&e))
    })
}

fn fresh_updates_dir() -> io::Result<PathBuf> {
    let dir = app_support_dir().join(UPDATES_DIR);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The checksum of `name`: the one in the release's answer, else the one in its `name.sha256` file.
pub(crate) fn expected_checksum(release: &Release, asset: &Asset) -> Result<String, InstallError> {
    if let Some(digest) = &asset.digest {
        return Ok(digest.clone());
    }
    let sidecar = format!("{}.sha256", asset.name);
    if !release.assets.iter().any(|a| a.name == sidecar) {
        return Err(InstallError::NoChecksum);
    }
    let url = asset_url(release, &sidecar);
    let text = http::get_text(&url, CHECK_TIMEOUT_S, MAX_CHECKSUM_BYTES).map_err(|e| {
        note_detail(&format!("{sidecar}: {}", http::last_detail()));
        // a release known only by its tag may simply have no such file (an older release)
        if release.from_page {
            InstallError::NoChecksum
        } else {
            InstallError::from(e)
        }
    })?;
    parse_checksum_file(&text).ok_or(InstallError::NoChecksum)
}

/// Where an update of the running copy would go, or `None` when this copy is not one that is updated
/// in place (see [`install_target`]) or its folder cannot be written. Makes and removes one empty file,
/// so call it when something opens, never on every frame.
pub fn installable_here() -> Option<PathBuf> {
    install_plan().map(|p| p.target)
}

/// Where an update goes and whether the swap needs the administrator (see [`installable_here`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallPlan {
    pub target: PathBuf,
    /// Linux only: the folder cannot be written by this person, so the swap asks for the
    /// administrator's password with `pkexec`.
    pub needs_password: bool,
}

/// The AppImage file this copy runs from, when it runs from one: the AppImage runtime sets
/// `APPIMAGE` to the file itself (the program is inside a read-only mount of it). `None` for any
/// other copy, and for an empty value.
fn appimage_file(var: Option<&str>) -> Option<&str> {
    var.map(str::trim).filter(|p| !p.is_empty())
}

/// Whether a program at `path` belongs to the system's package manager, which is the one to update
/// it: a program there is never replaced behind its back.
fn package_managed(path: &Path) -> bool {
    [
        "/usr/bin/",
        "/usr/sbin/",
        "/usr/lib/",
        "/bin/",
        "/sbin/",
        "/lib/",
    ]
    .iter()
    .any(|dir| path.starts_with(dir))
}

/// [`installable_here`] with the way the swap is done, or the reason there is none (see
/// [`Blocker`]). A Linux copy in a folder the person cannot write to (`/usr/local/bin`, where
/// `install.sh` puts it without `--user`) is updated with the administrator's password when
/// `pkexec` is there and the program is not the package manager's.
///
/// # Errors
///
/// The [`Blocker`] that says why this copy is not updated in place.
pub fn install_check() -> Result<InstallPlan, Blocker> {
    let os = platform::OS;
    // an AppImage runs from a read-only mount: nothing there can be replaced, so say so first
    if os == Os::Linux
        && let Some(file) = appimage_file(std::env::var("APPIMAGE").ok().as_deref())
    {
        return Err(Blocker::AppImage(file.to_string()));
    }
    let exe = std::env::current_exe().map_err(|_| Blocker::UnknownPath)?;
    let local = std::env::var("LOCALAPPDATA").ok();
    let target = check_target(
        os,
        &exe.to_string_lossy(),
        local.as_deref(),
        same_install_path,
    )
    .map_err(|why| match why {
        // the administrator install lives in %ProgramFiles%: say so, not "run Setup once"
        Blocker::OtherFolder(folder)
            if os == Os::Windows
                && platform::admin_mode().installed
                && folder
                    .replace('/', "\\")
                    .to_lowercase()
                    .contains("\\program files") =>
        {
            Blocker::AdminInstall(folder)
        }
        other => other,
    })?;
    let os_release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let arch = std::env::consts::ARCH;
    if asset_name(os, arch, &os_release).is_none() {
        return Err(Blocker::NoPackage(format!("{os:?} {arch}")));
    }
    let folder = target_folder(&target).display().to_string();
    if os == Os::Windows || target.parent().is_some_and(can_write) {
        return Ok(InstallPlan {
            target,
            needs_password: false,
        });
    }
    if os != Os::Linux {
        return Err(Blocker::FolderNotWritable(folder));
    }
    if package_managed(&target) {
        return Err(Blocker::PackageManaged(target.display().to_string()));
    }
    if !Path::new(PKEXEC).is_file() {
        return Err(Blocker::NoPkexec(folder));
    }
    Ok(InstallPlan {
        target,
        needs_password: true,
    })
}

/// [`install_check`] without the reason.
pub fn install_plan() -> Option<InstallPlan> {
    install_check().ok()
}

/// Downloads the newest release's package for this system, checks it and stages it. Blocks for as
/// long as the download takes: call it from a worker thread. Asks GitHub again instead of trusting an
/// earlier answer, so a release that came out meanwhile is the one installed.
///
/// # Errors
///
/// See [`InstallError`]. Nothing outside the updates folder and the folder of the installed copy is
/// touched, and what was made there is removed again on failure.
pub fn prepare() -> Result<Staged, InstallError> {
    prepare_with(Want {
        build: Build::running(),
        same_version: false,
    })
}

/// [`prepare`] for a given build. An update keeps the build that runs (a copy that keeps the log
/// stays one), and falls back to the ordinary package when the release has no log build; a person who
/// asked for one build gets that build or an error, never the other one.
///
/// # Errors
///
/// See [`prepare`].
pub fn prepare_with(want: Want) -> Result<Staged, InstallError> {
    reset_progress();
    super::clear_detail();
    let os = platform::OS;
    let InstallPlan {
        target,
        needs_password,
    } = install_check().map_err(|why| {
        note_detail(&why.explain());
        InstallError::NotInstalled
    })?;
    let os_release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let standard =
        asset_name(os, std::env::consts::ARCH, &os_release).ok_or(InstallError::NoPackage)?;

    let release = latest_release(standard)?;
    let newer = Version::current().is_some_and(|current| {
        release.version > current || (want.same_version && release.version == current)
    });
    if !newer {
        return Err(InstallError::NoPackage);
    }
    let has = |n: &str| release.assets.iter().any(|a| a.name == n);
    let (build, name) = match want.build {
        Build::Log if has(&build_asset(standard, Build::Log)) => {
            (Build::Log, build_asset(standard, Build::Log))
        }
        // an update of a log build without a log package: the ordinary one is better than none
        Build::Log if !want.same_version => (Build::Standard, standard.to_string()),
        Build::Log => return Err(InstallError::NoPackage),
        Build::Standard => (Build::Standard, standard.to_string()),
    };
    let name = name.as_str();
    let Some(asset) = release.assets.iter().find(|a| a.name == name) else {
        // a release that is still being uploaded has none of its packages yet: that is a matter of
        // waiting, not of this system having no package
        let any_package = release
            .assets
            .iter()
            .any(|a| a.name.starts_with("CursorPie-"));
        return Err(if any_package {
            InstallError::NoPackage
        } else {
            InstallError::NotPublishedYet
        });
    };
    let expected = expected_checksum(&release, asset)?;

    let dir = fresh_updates_dir().map_err(|e| {
        note_detail(&format!("making the updates folder: {e}"));
        if platform::is_disk_full(&e) {
            InstallError::NoSpace
        } else {
            InstallError::NotInstalled
        }
    })?;
    let package = dir.join(name);
    let url = asset_url(&release, name);
    // A program that ran out of room (`curl`, `ditto`, `tar`) only says that it failed, which would
    // be told as "no connection" or "could not be opened". So when one of those ends badly the
    // disks are asked whether they have room, and the person is told when they have not.
    let room = space_needed(asset.size);
    let failed = |e: InstallError| {
        let full = matches!(
            e,
            InstallError::Network(Failure::Unreachable) | InstallError::Unpack
        ) && is_short_of_space(&[dir.as_path(), target_folder(&target)], room);
        let _ = fs::remove_dir_all(&dir);
        if full {
            diag::log!("ui", "no_space", needed_mb = room / (1024 * 1024));
            InstallError::NoSpace
        } else {
            e
        }
    };
    fetch_package(&url, &package, asset.size, &expected).map_err(&failed)?;
    set_step(Step::Preparing);
    stage(
        release.version,
        build,
        os,
        package,
        target.clone(),
        &dir,
        needs_password,
    )
    .map_err(failed)
}

/// Downloads the package and checks it, up to [`DOWNLOAD_ATTEMPTS`] times: a connection that broke
/// half way, or a download that is not the file the release published (a proxy that rewrote it, a
/// mirror that was not finished), is nearly always right on the next try, and the person had to
/// press *Try again* by hand. A missing `curl` and `wget`, and a file that is too big, are not tried
/// again: the next try would end the same way.
fn fetch_package(url: &str, package: &Path, size: u64, expected: &str) -> Result<(), InstallError> {
    let mut failure = InstallError::Network(Failure::Unreachable);
    for attempt in 0..DOWNLOAD_ATTEMPTS {
        if attempt > 0 {
            // 2 s, then 4 s: long enough for a router or a proxy to be done with a hiccup
            std::thread::sleep(Duration::from_secs(2 * attempt));
        }
        match download_watched(url, package, size) {
            Ok(()) => {}
            Err(e @ (HttpError::NoClient | HttpError::BadAnswer)) => {
                note_detail(&format!("download: {}", http::last_detail()));
                return Err(InstallError::from(e));
            }
            Err(e) => {
                note_detail(&format!(
                    "download, try {} of {DOWNLOAD_ATTEMPTS}: {}",
                    attempt + 1,
                    http::last_detail()
                ));
                failure = InstallError::from(e);
                continue;
            }
        }
        set_step(Step::Checking);
        match verify(package, size, expected) {
            Ok(()) => return Ok(()),
            Err(e) => {
                note_detail(&format!(
                    "the download is not the published file (try {} of {DOWNLOAD_ATTEMPTS})",
                    attempt + 1
                ));
                let _ = fs::remove_file(package);
                failure = e;
            }
        }
    }
    Err(failure)
}

// ---------------------------------------------------------------------------- progress

/// Where [`prepare_with`] is in its work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Asking GitHub which release and which package.
    Looking,
    /// Downloading the package.
    Downloading,
    /// Checking the package against the checksum of the release.
    Checking,
    /// Unpacking the package and making the copy that will be swapped in.
    Preparing,
}

/// A look at the progress of [`prepare_with`], for the sheet that shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub step: Step,
    /// Bytes of the package on disk so far.
    pub done: u64,
    /// Bytes of the package, as the release says (0 until it is known).
    pub total: u64,
}

impl Progress {
    /// How much of the download is done, from 0.0 to 1.0, or `None` when it is not known (the
    /// size is not known yet, or the step is not the download).
    pub fn fraction(self) -> Option<f32> {
        match self.step {
            Step::Downloading if self.total > 0 => {
                Some((self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32)
            }
            Step::Checking | Step::Preparing => Some(1.0),
            _ => None,
        }
    }
}

// One update runs at a time (the UI refuses a second one while the first is busy), so the state
// of the running one is kept in plain atomics that the worker writes and the UI reads.
static STEP: AtomicU8 = AtomicU8::new(0);
static DONE: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);

fn set_step(step: Step) {
    STEP.store(step as u8, Ordering::Relaxed);
}

/// The progress of the update that is being prepared (the last one, when none is).
pub fn progress() -> Progress {
    let step = match STEP.load(Ordering::Relaxed) {
        1 => Step::Downloading,
        2 => Step::Checking,
        3 => Step::Preparing,
        _ => Step::Looking,
    };
    Progress {
        step,
        done: DONE.load(Ordering::Relaxed),
        total: TOTAL.load(Ordering::Relaxed),
    }
}

/// Forgets the progress of the last update.
fn reset_progress() {
    set_step(Step::Looking);
    DONE.store(0, Ordering::Relaxed);
    TOTAL.store(0, Ordering::Relaxed);
}

/// [`http::download`] while a second thread reads how big the file on disk has grown, which is
/// what [`progress`] reports. `curl` and `wget` write into the file as the bytes come in, so this
/// needs nothing from them.
fn download_watched(url: &str, package: &Path, total: u64) -> Result<(), HttpError> {
    TOTAL.store(total, Ordering::Relaxed);
    DONE.store(0, Ordering::Relaxed);
    set_step(Step::Downloading);
    let stop = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                if let Ok(meta) = fs::metadata(package) {
                    let got = if total > 0 {
                        meta.len().min(total)
                    } else {
                        meta.len()
                    };
                    DONE.store(got, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        });
        let result = http::download(url, package, DOWNLOAD_TIMEOUT_S, MAX_PACKAGE_BYTES);
        stop.store(true, Ordering::Relaxed);
        result
    });
    if result.is_ok() {
        DONE.store(total, Ordering::Relaxed);
    }
    result
}

/// The folder the installed copy lives in (the new copy is made next to it).
fn target_folder(target: &Path) -> &Path {
    target.parent().unwrap_or(target)
}

/// Runs [`prepare`] on a worker thread; the result arrives as [`Msg::UpdateStaged`].
pub fn spawn_prepare(notifier: Notifier) {
    spawn_prepare_with(
        notifier,
        Want {
            build: Build::running(),
            same_version: false,
        },
    );
}

/// Runs [`prepare_with`] on a worker thread; the result arrives as [`Msg::UpdateStaged`].
pub fn spawn_prepare_with(notifier: Notifier, want: Want) {
    std::thread::spawn(move || {
        let result = prepare_with(want);
        let ok = result.is_ok();
        diag::log!("ui", "update_staged", ok = ok);
        notifier.send(Msg::UpdateStaged(result));
    });
}

// ---------------------------------------------------------------------------- swapping

/// Starts the swap of a staged update. The caller quits CursorPie right after: the swap waits for it
/// (macOS, Linux) or ends it (Windows Setup).
///
/// # Errors
///
/// [`InstallError::Launch`] when the step that swaps the files could not be started; nothing has
/// changed then.
pub fn apply(staged: &Staged) -> Result<(), InstallError> {
    // the program that starts afterwards tells the person how the swap ended (see `update::take_outcome`)
    crate::update::mark_applied(staged.version, staged.build);
    let started = match staged.os {
        Os::Windows => apply_windows(staged),
        Os::Mac | Os::Linux => apply_unix(staged),
    };
    started.map_err(|_| {
        crate::update::clear_applied();
        InstallError::Launch
    })
}

/// Windows: runs Setup silently and detached, so it outlives this program.
fn apply_windows(staged: &Staged) -> io::Result<()> {
    let mut cmd = Command::new(&staged.staged);
    cmd.args(SETUP_ARGS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::platform::detach_from_parent(&mut cmd); // outlives this program
    cmd.spawn().map(|_| ())
}

/// macOS and Linux: writes the swap script next to the package and starts it in a process group of
/// its own, so it goes on when this program quits.
fn apply_unix(staged: &Staged) -> io::Result<()> {
    let script = staged.package.with_file_name("apply.sh");
    let mut cmd = Command::new("/bin/sh");
    cmd.arg(&script)
        .arg(std::process::id().to_string())
        .arg(&staged.staged)
        .arg(&staged.target);
    if let Some(sha) = &staged.root_sha256 {
        fs::write(&script, APPLY_ROOT_SCRIPT.replace("@ROOT@", ROOT_SWAP))?;
        cmd.arg(sha);
    } else {
        fs::write(&script, APPLY_SCRIPT)?;
        cmd.arg(if staged.os == Os::Mac { "mac" } else { "linux" });
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::platform::detach_from_parent(&mut cmd); // its own process group
    cmd.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let id = std::process::id();
        let d = std::env::temp_dir().join(format!("cursorpie-install-{id}-{name}"));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn a_release_is_read_with_its_files_and_their_checksums() {
        let json = format!(
            r#"{{"tag_name": "v0.9.0", "draft": false, "prerelease": false, "assets": [
                {{"name": "CursorPie-macos-universal.dmg", "size": 123, "digest": "sha256:{HASH}"}},
                {{"name": "CursorPie-windows.zip", "size": 7}},
                {{"name": "../evil", "size": 1}},
                {{"name": ".hidden", "size": 1}},
                {{"size": 1}}
            ]}}"#
        );
        let r = parse_release(&json).expect("a release");
        assert_eq!(r.version, Version::parse("0.9.0").unwrap());
        assert_eq!(r.tag, "v0.9.0");
        let names: Vec<&str> = r.assets.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(
            names,
            ["CursorPie-macos-universal.dmg", "CursorPie-windows.zip"]
        );
        assert_eq!(r.assets[0].size, 123);
        assert_eq!(r.assets[0].digest.as_deref(), Some(HASH));
        assert_eq!(r.assets[1].digest, None);
    }

    #[test]
    fn a_bad_checksum_text_is_not_a_checksum() {
        let release = |digest: &str| {
            let item = format!(r#"{{"name": "a.dmg", "digest": "{digest}"}}"#);
            parse_release(&format!(r#"{{"tag_name": "0.9.0", "assets": [{item}]}}"#)).unwrap()
        };
        assert_eq!(release("md5:abc").assets[0].digest, None);
        assert_eq!(release("sha256:abc").assets[0].digest, None);
        assert_eq!(
            release(&format!("sha256:{}", HASH.to_uppercase())).assets[0]
                .digest
                .as_deref(),
            Some(HASH)
        );
    }

    #[test]
    fn a_tag_that_is_not_a_plain_version_is_refused() {
        for tag in [
            "v0.9.0-rc1",
            "release-0.9.0",
            "V0.9.0",
            "vv0.9.0",
            " v0.9.0",
            "v0.9",
        ] {
            let json = format!(r#"{{"tag_name": "{tag}", "assets": []}}"#);
            assert_eq!(parse_release(&json), None, "{tag:?}");
        }
        assert!(parse_release(r#"{"tag_name": "v0.9.0", "draft": true, "assets": []}"#).is_none());
        let bare = parse_release(r#"{"tag_name": "v0.9.0"}"#).expect("a release");
        assert!(bare.assets.is_empty(), "no assets list means no assets");
    }

    #[test]
    fn the_address_of_a_file_is_made_from_the_tag_and_the_name() {
        let r = parse_release(r#"{"tag_name": "v0.9.0", "assets": []}"#).unwrap();
        assert_eq!(
            asset_url(&r, "CursorPie-windows-setup.exe"),
            "https://github.com/sebastvnd/cursorpie/releases/download/v0.9.0/CursorPie-windows-setup.exe"
        );
    }

    #[test]
    fn a_checksum_file_is_read_like_shasum_writes_it() {
        let text = format!("{HASH}  CursorPie-macos-universal.dmg\n");
        assert_eq!(parse_checksum_file(&text).as_deref(), Some(HASH));
        assert_eq!(parse_checksum_file(""), None);
        assert_eq!(parse_checksum_file("not a hash  file"), None);
        assert_eq!(parse_checksum_file(&HASH[..60]), None);
    }

    #[test]
    fn each_system_gets_its_own_package() {
        assert_eq!(
            asset_name(Os::Mac, "aarch64", ""),
            Some("CursorPie-macos-universal.dmg")
        );
        assert_eq!(
            asset_name(Os::Mac, "x86_64", ""),
            Some("CursorPie-macos-universal.dmg")
        );
        assert_eq!(
            asset_name(Os::Windows, "x86_64", ""),
            Some("CursorPie-windows-setup.exe")
        );
        assert_eq!(asset_name(Os::Windows, "x86", ""), None);
    }

    #[test]
    fn linux_picks_by_distribution_and_only_for_x86_64() {
        let ubuntu = "NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n";
        let fedora = "NAME=\"Fedora Linux\"\nID=fedora\n";
        let rocky = "ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n";
        let arch = "ID=arch\n";
        assert_eq!(
            asset_name(Os::Linux, "x86_64", ubuntu),
            Some("CursorPie-ubuntu-24.04-x86_64.tar.gz")
        );
        assert_eq!(
            asset_name(Os::Linux, "x86_64", fedora),
            Some("CursorPie-fedora-44-x86_64.tar.gz")
        );
        assert_eq!(
            asset_name(Os::Linux, "x86_64", rocky),
            Some("CursorPie-fedora-44-x86_64.tar.gz")
        );
        assert_eq!(
            asset_name(Os::Linux, "x86_64", arch),
            Some("CursorPie-ubuntu-24.04-x86_64.tar.gz")
        );
        assert_eq!(
            asset_name(Os::Linux, "x86_64", ""),
            Some("CursorPie-ubuntu-24.04-x86_64.tar.gz")
        );
        assert_eq!(asset_name(Os::Linux, "aarch64", ubuntu), None);
    }

    #[test]
    fn only_an_ordinary_install_is_updated_on_macos() {
        let app = "/Applications/CursorPie.app/Contents/MacOS/CursorPie";
        assert_eq!(
            install_target(Os::Mac, app, None),
            Some(PathBuf::from("/Applications/CursorPie.app"))
        );
        let user = "/Users/ann/Applications/CursorPie.app/Contents/MacOS/CursorPie";
        assert_eq!(
            install_target(Os::Mac, user, None),
            Some(PathBuf::from("/Users/ann/Applications/CursorPie.app"))
        );
        assert_eq!(
            install_target(
                Os::Mac,
                "/Users/ann/cursorpie/target/release/cursorpie",
                None
            ),
            None
        );
    }

    #[test]
    fn only_the_installed_exe_is_updated_on_windows() {
        let local = Some(r"C:\Users\Ann\AppData\Local");
        let installed = r"C:\Users\Ann\AppData\Local\Programs\CursorPie\cursorpie.exe";
        assert!(install_target(Os::Windows, installed, local).is_some());
        let shouty = r"c:\users\ann\appdata\local\programs\cursorpie\CURSORPIE.EXE";
        assert!(
            install_target(Os::Windows, shouty, local).is_some(),
            "case and slashes do not matter"
        );
        let slashes = "C:/Users/Ann/AppData/Local/Programs/CursorPie/cursorpie.exe";
        assert!(install_target(Os::Windows, slashes, local).is_some());
        let unzipped = r"C:\Users\Ann\Downloads\CursorPie\cursorpie.exe";
        assert_eq!(install_target(Os::Windows, unzipped, local), None);
        assert_eq!(
            install_target(Os::Windows, installed, None),
            None,
            "no profile folder known"
        );
    }

    #[test]
    fn a_linux_build_folder_or_a_replaced_program_is_left_alone() {
        let path = |p: &str| install_target(Os::Linux, p, None);
        assert_eq!(
            path("/usr/local/bin/cursorpie"),
            Some(PathBuf::from("/usr/local/bin/cursorpie"))
        );
        assert!(path("/home/ann/.local/bin/cursorpie").is_some());
        assert_eq!(
            path("/home/ann/src/cursorpie/target/release/cursorpie"),
            None
        );
        assert_eq!(path("/home/ann/src/cursorpie/target/debug/cursorpie"), None);
        assert_eq!(path("/usr/local/bin/cursorpie (deleted)"), None);
    }

    #[test]
    fn an_appimage_is_told_by_the_variable_its_runtime_sets() {
        assert_eq!(
            appimage_file(Some("/home/ann/Apps/CursorPie-x86_64.AppImage")),
            Some("/home/ann/Apps/CursorPie-x86_64.AppImage")
        );
        assert_eq!(appimage_file(Some("")), None);
        assert_eq!(appimage_file(Some("  ")), None);
        assert_eq!(appimage_file(None), None);
        let why = Blocker::AppImage("/home/ann/Apps/CursorPie-x86_64.AppImage".into());
        assert!(
            why.explain()
                .contains("/home/ann/Apps/CursorPie-x86_64.AppImage")
        );
    }

    #[test]
    fn a_program_of_the_package_manager_is_never_replaced_by_an_update() {
        assert!(package_managed(Path::new("/usr/bin/cursorpie")));
        assert!(package_managed(Path::new("/bin/cursorpie")));
        assert!(!package_managed(Path::new("/usr/local/bin/cursorpie")));
        assert!(!package_managed(Path::new("/opt/cursorpie/cursorpie")));
        assert!(!package_managed(Path::new(
            "/home/ann/.local/bin/cursorpie"
        )));
    }

    #[test]
    fn the_root_script_holds_no_single_quote_because_it_is_given_in_single_quotes() {
        assert!(!ROOT_SWAP.contains('\''));
        assert!(APPLY_ROOT_SCRIPT.contains("@ROOT@"));
    }

    /// Runs the part of the swap that needs the administrator, as the current user in a folder of
    /// its own: the same text `pkexec` is given.
    #[cfg(unix)]
    fn run_root_swap(staged: &Path, target: &Path, want: &str) -> bool {
        Command::new("/bin/sh")
            .arg("-c")
            .arg(ROOT_SWAP)
            .arg("sh")
            .arg(staged)
            .arg(target)
            .arg(want)
            .status()
            .is_ok_and(|s| s.success())
    }

    #[cfg(unix)]
    #[test]
    fn the_root_swap_installs_the_program_only_when_it_is_the_one_that_was_checked() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir("rootswap");
        let target = d.join("cursorpie");
        let staged = d.join("staged");
        fs::write(&target, b"old").unwrap();
        fs::write(&staged, b"new program").unwrap();
        let good = sha256::file_hex(&staged).unwrap();

        // a program that is not the checked one (changed after the check) is not installed
        assert!(!run_root_swap(&staged, &target, &"0".repeat(64)));
        assert!(!run_root_swap(&staged, &target, ""));
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert!(
            !d.join("cursorpie.cursorpie-new").exists(),
            "nothing left behind"
        );

        assert!(run_root_swap(&staged, &target, &good));
        assert_eq!(fs::read(&target).unwrap(), b"new program");
        let mode = fs::metadata(&target).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert!(!d.join("cursorpie.cursorpie-new").exists());
        let _ = fs::remove_dir_all(&d);
    }

    /// Runs the waiting script with a `pkexec` that is `fake` (a shell script), for a program that
    /// has already ended; returns what the started program wrote, after it had time to start.
    #[cfg(unix)]
    fn run_root_apply(name: &str, fake: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir(name);
        let target = d.join("cursorpie");
        let staged = d.join("staged");
        let marker = d.join("marker");
        let program = |word: &str| format!("#!/bin/sh\necho {word} > '{}'\n", marker.display());
        fs::write(&target, program("old")).unwrap();
        fs::write(&staged, program("new")).unwrap();
        let sha = sha256::file_hex(&staged).unwrap();
        let pkexec = d.join("pkexec");
        fs::write(&pkexec, fake).unwrap();
        for f in [&target, &staged, &pkexec] {
            fs::set_permissions(f, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let script = d.join("apply.sh");
        fs::write(&script, APPLY_ROOT_SCRIPT.replace("@ROOT@", ROOT_SWAP)).unwrap();
        // a process id that surely does not exist: the program "already quit"
        let status = Command::new("/bin/sh")
            .arg(&script)
            .arg("999999999")
            .arg(&staged)
            .arg(&target)
            .arg(&sha)
            .env("PKEXEC", &pkexec)
            .status()
            .unwrap();
        assert!(status.success());
        let mut said = String::new();
        for _ in 0..50 {
            said = fs::read_to_string(&marker).unwrap_or_default();
            if !said.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = fs::remove_dir_all(&d);
        said.trim().to_string()
    }

    #[cfg(unix)]
    #[test]
    fn after_the_password_the_new_program_starts_and_after_a_refusal_the_old_one_does() {
        // the password was given: pkexec runs what it is given
        let ok = "#!/bin/sh\nexec \"$@\"\n";
        assert_eq!(run_root_apply("pk-ok", ok), "new");
        // it was cancelled (or there is no agent to ask): nothing changes and the old one starts
        let no = "#!/bin/sh\nexit 126\n";
        assert_eq!(run_root_apply("pk-no", no), "old");
    }

    #[test]
    fn a_download_is_accepted_only_if_size_and_checksum_match() {
        let d = temp_dir("verify");
        let file = d.join("abc.bin");
        fs::write(&file, b"abc").unwrap();
        assert_eq!(verify(&file, 3, HASH), Ok(()));
        assert_eq!(
            verify(&file, 0, HASH),
            Ok(()),
            "a release that does not say the size"
        );
        assert_eq!(verify(&file, 3, &HASH.to_uppercase()), Ok(()));
        assert_eq!(
            verify(&file, 4, HASH),
            Err(InstallError::Corrupt),
            "wrong size"
        );
        assert_eq!(
            verify(&file, 3, &HASH.replace('b', "c")),
            Err(InstallError::Corrupt)
        );
        assert_eq!(
            verify(&d.join("missing"), 3, HASH),
            Err(InstallError::Corrupt)
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_staged_copy_is_made_next_to_the_installed_one() {
        let app = Path::new("/Applications/CursorPie.app");
        assert_eq!(
            sibling(app, NEW_SUFFIX),
            Path::new("/Applications/CursorPie.app.cursorpie-new")
        );
        let bin = Path::new("/usr/local/bin/cursorpie");
        assert_eq!(
            sibling(bin, NEW_SUFFIX),
            Path::new("/usr/local/bin/cursorpie.cursorpie-new")
        );
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_told_apart() {
        let d = temp_dir("write");
        assert!(can_write(&d));
        assert!(!can_write(&d.join("missing")));
        assert!(
            !d.join(".cursorpie-write-test").exists(),
            "the probe is removed"
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn every_package_the_update_looks_for_is_built_by_the_release_workflow() {
        let workflow = include_str!("../../.github/workflows/ci.yml");
        let fedora = "ID=fedora\n";
        let wanted = [
            asset_name(Os::Mac, "aarch64", ""),
            asset_name(Os::Windows, "x86_64", ""),
            asset_name(Os::Linux, "x86_64", ""),
            asset_name(Os::Linux, "x86_64", fedora),
        ];
        for name in wanted.into_iter().flatten() {
            assert!(workflow.contains(name), "ci.yml no longer builds {name}");
        }
        assert!(workflow.contains("CursorPie-macos-universal.dmg.sha256"));
    }

    #[test]
    fn every_log_build_package_is_built_by_the_release_workflow() {
        let workflow = include_str!("../../.github/workflows/ci.yml");
        let fedora = "ID=fedora\n";
        let wanted = [
            asset_name(Os::Mac, "aarch64", ""),
            asset_name(Os::Windows, "x86_64", ""),
            asset_name(Os::Linux, "x86_64", ""),
            asset_name(Os::Linux, "x86_64", fedora),
        ];
        for name in wanted.into_iter().flatten() {
            let log = build_asset(name, Build::Log);
            assert!(workflow.contains(&log), "ci.yml no longer builds {log}");
            assert!(plain_name(&log), "{log} is a safe name");
        }
        assert!(workflow.contains("CursorPie-devlog-macos-universal.dmg.sha256"));
    }

    #[test]
    fn the_log_build_has_its_own_names() {
        assert_eq!(
            build_asset("CursorPie-windows-setup.exe", Build::Standard),
            "CursorPie-windows-setup.exe"
        );
        assert_eq!(
            build_asset("CursorPie-windows-setup.exe", Build::Log),
            "CursorPie-devlog-windows-setup.exe"
        );
        assert_eq!(
            build_asset("CursorPie-ubuntu-24.04-x86_64.tar.gz", Build::Log),
            "CursorPie-devlog-ubuntu-24.04-x86_64.tar.gz"
        );
    }

    #[test]
    fn the_room_asked_for_is_three_packages_and_never_less_than_the_floor() {
        assert_eq!(space_needed(0), MIN_FREE_BYTES);
        assert_eq!(space_needed(100 * 1024 * 1024), 300 * 1024 * 1024);
        assert_eq!(space_needed(u64::MAX), u64::MAX);
    }

    #[test]
    fn a_probe_of_a_disk_with_room_succeeds_and_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("cursorpie-probe-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(probe_space(&dir, 3 * 1024 * 1024 + 17).is_ok());
        assert!(!is_short_of_space(&[dir.as_path()], 1024));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_that_cannot_be_probed_is_not_called_a_full_disk() {
        let missing = std::env::temp_dir().join("cursorpie-no-such-folder-for-probe");
        assert!(probe_space(&missing, 1024).is_err());
        assert!(!is_short_of_space(&[missing.as_path()], 1024));
    }

    #[test]
    fn a_full_disk_is_told_from_the_code_of_the_error() {
        // ENOSPC on the Unix systems, ERROR_DISK_FULL on Windows
        let full = if platform::OS == Os::Windows { 112 } else { 28 };
        assert!(platform::is_disk_full(&io::Error::from_raw_os_error(full)));
        assert!(!platform::is_disk_full(&io::Error::from_raw_os_error(2)));
        assert!(!platform::is_disk_full(&io::Error::other("x")));
    }

    #[test]
    fn the_download_is_a_fraction_only_when_the_size_is_known() {
        let at = |step, done, total| Progress { step, done, total }.fraction();
        assert_eq!(at(Step::Looking, 0, 0), None);
        assert_eq!(at(Step::Downloading, 5, 0), None);
        assert_eq!(at(Step::Downloading, 0, 200), Some(0.0));
        assert_eq!(at(Step::Downloading, 50, 200), Some(0.25));
        assert_eq!(at(Step::Downloading, 900, 200), Some(1.0));
        assert_eq!(at(Step::Checking, 200, 200), Some(1.0));
        assert_eq!(at(Step::Preparing, 0, 0), Some(1.0));
    }

    #[test]
    fn every_error_has_its_own_sentence() {
        let all = [
            InstallError::NoPackage,
            InstallError::NotPublishedYet,
            InstallError::NotInstalled,
            InstallError::NoChecksum,
            InstallError::Network(Failure::Unreachable),
            InstallError::Corrupt,
            InstallError::Unpack,
            InstallError::NoSpace,
            InstallError::SelfTest,
            InstallError::Launch,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a.explain(), b.explain());
            }
        }
        assert_eq!(
            InstallError::from(HttpError::NoClient),
            InstallError::Network(Failure::NoClient)
        );
    }

    #[test]
    fn the_swap_script_waits_swaps_back_on_failure_and_starts_the_program() {
        let s = APPLY_SCRIPT;
        assert!(s.starts_with("#!/bin/sh\n"));
        assert!(
            s.contains("kill -0 \"$pid\""),
            "waits for CursorPie to quit"
        );
        assert!(
            s.contains("mv \"$old\" \"$target\""),
            "puts the old copy back if the swap fails"
        );
        assert!(s.contains("open \"$target\"") && s.contains("nohup \"$target\""));
        // every argument is quoted, so a path with a space or a quote is one word
        for var in ["$pid", "$staged", "$target", "$mode", "$old"] {
            assert!(!s.contains(&format!(" {var} ")), "{var} unquoted");
        }
    }

    const WIN_LOCAL: Option<&str> = Some(r"C:\Users\Ann\AppData\Local");
    const WIN_INSTALLED: &str = r"C:\Users\Ann\AppData\Local\Programs\CursorPie\cursorpie.exe";

    /// A path rule with no file system: only the text counts.
    fn text_only(a: &str, b: &str) -> bool {
        a.replace('/', "\\").to_lowercase() == b.replace('/', "\\").to_lowercase()
    }

    #[test]
    fn every_reason_a_copy_is_not_updated_says_what_to_do() {
        let all = [
            Blocker::UnknownPath,
            Blocker::BuildFolder,
            Blocker::NotABundle,
            Blocker::Translocated,
            Blocker::Replaced,
            Blocker::OtherFolder(r"C:\Users\Ann\Downloads\CursorPie".into()),
            Blocker::AdminInstall(r"C:\Program Files\CursorPie".into()),
            Blocker::NoProfileFolder,
            Blocker::FolderNotWritable("/Applications".into()),
            Blocker::NoPkexec("/usr/local/bin".into()),
            Blocker::PackageManaged("/usr/bin/cursorpie".into()),
            Blocker::AppImage("/home/ann/Apps/CursorPie-x86_64.AppImage".into()),
            Blocker::NoPackage("Linux aarch64".into()),
        ];
        for (i, a) in all.iter().enumerate() {
            let text = a.explain();
            assert!(text.ends_with('.'), "{text}");
            assert!(
                text.len() > 60,
                "a reason is a sentence, not a label: {text}"
            );
            for b in &all[i + 1..] {
                assert_ne!(text, b.explain());
            }
        }
        // the folder or the path that is the matter is named, so it can be acted on
        assert!(
            Blocker::FolderNotWritable("/Applications".into())
                .explain()
                .contains("/Applications")
        );
        assert!(
            Blocker::OtherFolder(r"C:\Temp\x".into())
                .explain()
                .contains(r"C:\Temp\x")
        );
    }

    #[test]
    fn a_macos_app_opened_from_the_download_or_the_image_is_told_apart() {
        let translocated = "/private/var/folders/ab/xyz/AppTranslocation/1234/d/CursorPie.app/Contents/MacOS/CursorPie";
        assert_eq!(
            check_target(Os::Mac, translocated, None, text_only),
            Err(Blocker::Translocated)
        );
        let image = "/Volumes/CursorPie/CursorPie.app/Contents/MacOS/CursorPie";
        assert_eq!(
            check_target(Os::Mac, image, None, text_only),
            Err(Blocker::Translocated)
        );
        assert_eq!(
            check_target(Os::Mac, "/opt/bin/cursorpie", None, text_only),
            Err(Blocker::NotABundle)
        );
    }

    #[test]
    fn a_build_folder_is_named_on_every_system() {
        for (os, exe) in [
            (Os::Mac, "/Users/ann/cursorpie/target/release/cursorpie"),
            (Os::Linux, "/home/ann/cursorpie/target/debug/cursorpie"),
            (
                Os::Windows,
                r"C:\src\cursorpie\target\release\cursorpie.exe",
            ),
        ] {
            assert_eq!(
                check_target(os, exe, WIN_LOCAL, text_only),
                Err(Blocker::BuildFolder),
                "{exe}"
            );
        }
    }

    #[test]
    fn windows_says_which_folder_it_runs_from_and_accepts_the_file_systems_spelling() {
        let unzipped = r"C:\Users\Ann\Downloads\CursorPie\cursorpie.exe";
        assert_eq!(
            check_target(Os::Windows, unzipped, WIN_LOCAL, text_only),
            Err(Blocker::OtherFolder(
                r"C:\Users\Ann\Downloads\CursorPie".into()
            ))
        );
        assert_eq!(
            check_target(Os::Windows, WIN_INSTALLED, None, text_only),
            Err(Blocker::NoProfileFolder)
        );
        assert_eq!(
            check_target(Os::Windows, WIN_INSTALLED, Some("  "), text_only),
            Err(Blocker::NoProfileFolder),
            "an empty profile folder is none"
        );
        // `\\?\` is how the file system spells a path it resolved
        let verbatim = format!(r"\\?\{WIN_INSTALLED}");
        assert_eq!(
            check_target(Os::Windows, &verbatim, WIN_LOCAL, text_only),
            Ok(PathBuf::from(WIN_INSTALLED))
        );
        // the same file under another spelling (a short name, a junction) is told by the resolver
        let short = r"C:\Users\ANN~1\AppData\Local\Programs\CursorPie\cursorpie.exe";
        let resolves = |a: &str, b: &str| text_only(a, b) || (a == short && b == WIN_INSTALLED);
        assert!(check_target(Os::Windows, short, WIN_LOCAL, resolves).is_ok());
    }

    #[test]
    fn a_program_replaced_while_it_runs_is_told_apart_from_other_linux_copies() {
        assert_eq!(
            check_target(
                Os::Linux,
                "/usr/local/bin/cursorpie (deleted)",
                None,
                text_only
            ),
            Err(Blocker::Replaced)
        );
        assert!(check_target(Os::Linux, "/usr/local/bin/cursorpie", None, text_only).is_ok());
    }

    #[test]
    fn the_release_page_names_the_newest_release_in_its_head() {
        let head = r#"<html><head><meta property="og:url" content="https://github.com/sebastvnd/cursorpie/releases/tag/v0.10.1"><link rel="canonical" href="https://github.com/sebastvnd/cursorpie/releases/tag/v0.10.1">"#;
        let (version, tag) = tag_in_page(head).expect("a tag");
        assert_eq!(
            (version, tag.as_str()),
            (Version::parse("0.10.1").unwrap(), "v0.10.1")
        );
        // a tag without the v is as good
        let plain = r#"<a href="/sebastvnd/cursorpie/releases/tag/0.9.0">"#;
        assert_eq!(
            tag_in_page(plain).map(|(_, t)| t),
            Some("0.9.0".to_string())
        );
    }

    #[test]
    fn a_pre_release_or_a_page_without_a_tag_is_never_taken_for_a_release() {
        let none = |html: &str| assert_eq!(tag_in_page(html), None, "{html}");
        none(r#"<a href="/x/releases/tag/v0.10.1-beta">"#);
        none(r#"<a href="/x/releases/tag/v0.10.1-rc1">"#);
        none(r#"<a href="/x/releases/tag/latest">"#);
        none(r#"<a href="/x/releases/tag/v1.2">"#);
        none("<html>rate limited</html>");
        none("");
        // a pre-release first and a stable release after it: the stable one is the answer
        let both = r#"<a href="/x/releases/tag/v0.11.0-beta"><a href="/x/releases/tag/v0.10.1">"#;
        assert_eq!(
            tag_in_page(both).map(|(_, t)| t),
            Some("v0.10.1".to_string())
        );
    }

    #[test]
    fn a_release_known_only_by_its_tag_names_both_builds_and_their_checksums() {
        let v = Version::parse("0.10.1").unwrap();
        let r = release_from_tag(v, "v0.10.1".into(), "CursorPie-windows-setup.exe");
        assert!(r.from_page);
        let names: Vec<&str> = r.assets.iter().map(|a| a.name.as_str()).collect();
        for want in [
            "CursorPie-windows-setup.exe",
            "CursorPie-windows-setup.exe.sha256",
            "CursorPie-devlog-windows-setup.exe",
            "CursorPie-devlog-windows-setup.exe.sha256",
        ] {
            assert!(names.contains(&want), "{want} in {names:?}");
        }
        // no digest is invented: the checksum comes from the .sha256 file or not at all
        assert!(r.assets.iter().all(|a| a.digest.is_none() && a.size == 0));
        let package = r
            .assets
            .iter()
            .find(|a| a.name == "CursorPie-windows-setup.exe")
            .unwrap();
        assert_eq!(
            asset_url(&r, &package.name),
            format!("{RELEASES_URL}/download/v0.10.1/CursorPie-windows-setup.exe")
        );
    }

    #[test]
    fn the_end_of_what_a_program_said_is_kept_on_one_line() {
        assert_eq!(tail("a\n  b\n\tc", 100), "a b c");
        assert_eq!(tail("one two three four", 10), "three four");
        assert_eq!(tail("", 10), "");
        // characters, not bytes: a cut never lands inside one
        assert_eq!(tail("ééééé", 2), "éé");
    }

    #[test]
    fn a_failed_selftest_keeps_what_the_program_said() {
        super::super::clear_detail();
        assert!(!starts(Path::new("/nonexistent/cursorpie-selftest")));
        assert!(super::super::last_detail().contains("could not be started"));
    }

    #[test]
    fn setup_is_started_silently_and_keeps_the_login_choice() {
        assert!(
            SETUP_ARGS.contains(&"/SILENT"),
            "Setup shows its progress window"
        );
        assert!(!SETUP_ARGS.contains(&"/VERYSILENT"));
        assert!(SETUP_ARGS.contains(&"/MERGETASKS=!startup"));
        assert!(SETUP_ARGS.contains(&"/RESTARTAPP=1"));
    }
}
