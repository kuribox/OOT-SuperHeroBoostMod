//! The Longshot launcher (v2, the nightly builds): a profile's own mods.
//!
//! From the launcher that replaced the side-by-side game folder, Longshot no longer keeps an exefs or a `mods/`
//! folder beside its program: the player's game file stays where it is, the launcher builds each version into
//! `versions/<instance>/builds/<build>/`, and the mods a game plays with are the **profile's**:
//! `<data>/profiles/<id>/mods/`. A mod there in the emulators' layout (`exefs/subsdk9`, the IPS, `romfs/`) is read as
//! the emulators read it; its code (the module and the patch) waits until the player switches the mod on and accepts
//! it in the launcher's Mods page, and the launcher builds it into the game at the next Play. So the install here is
//! the emulator's install into that folder, with nothing to compile on our side (no `.longshot_exefs`, no builder).
//!
//! The module loads where the console loads it, which Longshot does from its nightly of 2026-12-06 on (Longshot
//! pull request 3300); an earlier build leaves it out.
//!
//! Where the data is (the launcher's `docs/paths.md`): the folder `dataFolder` names in the launcher's own settings
//! (`launcher-settings.json`), else `%LOCALAPPDATA%\Longshot\data` on Windows and `$XDG_DATA_HOME/longshot` (or
//! `~/.local/share/longshot`) on Linux. A portable install keeps it in `Longshot/data` beside its program.

use crate::error::{Error, Result};
use crate::find::{self, MOD_NAME};
use crate::install::{InstallRequest, InstallResult};
use std::path::{Path, PathBuf};

/// A profile of the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// `<data>/profiles/<id>`, the folder with `profile.json`.
    pub dir: PathBuf,
    /// Its name as the launcher shows it (`profile.json`'s `name`), else the folder's.
    pub name: String,
}

impl Profile {
    /// The profile's mods folder.
    pub fn mods(&self) -> PathBuf {
        self.dir.join("mods")
    }
}

/// The launcher's own settings folder, where `launcher-settings.json` is.
fn settings_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        out.push(PathBuf::from(local).join("LongshotLauncher"));
    }
    #[cfg(not(windows))]
    out.push(xdg_data().join("longshot").join("launcher"));
    out
}

#[cfg(not(windows))]
fn xdg_data() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| crate::paths::home().join(".local").join("share"))
}

/// The data folders a launcher on this PC may use, most likely first: the one its settings name, then the defaults
/// (and, on Windows, the launcher's own folder, where some installs keep their profiles).
pub fn data_roots() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for dir in settings_dirs() {
        if let Some(named) = data_folder_in(&dir.join("launcher-settings.json")) {
            out.push(named);
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        out.push(local.join("Longshot").join("data"));
        out.push(local.join("LongshotLauncher"));
    }
    #[cfg(not(windows))]
    out.push(xdg_data().join("longshot"));
    let mut seen = Vec::new();
    out.retain(|p| {
        let new = !seen.contains(p);
        seen.push(p.clone());
        new
    });
    out
}

/// `dataFolder` in a launcher settings file, when it names a folder.
fn data_folder_in(file: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(file).ok()?;
    let value: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let named = value.get("dataFolder")?.as_str()?.trim();
    (!named.is_empty()).then(|| PathBuf::from(named))
}

/// The profiles under a data folder, in the order of their folder names.
pub fn profiles(data: &Path) -> Vec<Profile> {
    let Ok(entries) = std::fs::read_dir(data.join("profiles")) else {
        return Vec::new();
    };
    let mut out: Vec<Profile> = entries
        .flatten()
        .filter_map(|e| profile_at(&e.path()))
        .collect();
    out.sort_by(|a, b| a.dir.cmp(&b.dir));
    out
}

/// Every profile the launchers on this PC have.
pub fn all_profiles() -> Vec<Profile> {
    data_roots()
        .iter()
        .flat_map(|root| profiles(root))
        .collect()
}

/// A profile folder: one with `profile.json`.
fn profile_at(dir: &Path) -> Option<Profile> {
    let file = dir.join("profile.json");
    if !file.is_file() {
        return None;
    }
    let named = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| {
            serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok()
        })
        .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(str::to_owned))
        .filter(|n| !n.trim().is_empty());
    let name = named.unwrap_or_else(|| {
        dir.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    Some(Profile {
        dir: dir.to_path_buf(),
        name,
    })
}

/// The profile a chosen folder means: the profile folder itself, or a data folder (or a portable `Longshot` folder,
/// whose data is `data/`) with its profiles, of which the one called `default` or else the first.
pub fn find(path: &Path) -> Option<Profile> {
    if let Some(profile) = profile_at(path) {
        return Some(profile);
    }
    for data in [path.to_path_buf(), path.join("data")] {
        let found = profiles(&data);
        if let Some(default) = found
            .iter()
            .find(|p| p.dir.file_name().and_then(|n| n.to_str()) == Some("default"))
        {
            return Some(default.clone());
        }
        if let Some(first) = found.into_iter().next() {
            return Some(first);
        }
    }
    None
}

/// The profile the page starts with when no folder was chosen: the launcher's `default` profile, else its first.
pub fn detect() -> Option<Profile> {
    data_roots().iter().find_map(|root| find(root))
}

/// The launcher program, to open it from the page.
pub fn launcher_exe() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("Programs")
                .join("LongshotLauncher")
                .join("LongshotLauncher.exe"),
        );
    }
    #[cfg(not(windows))]
    candidates.push(
        xdg_data()
            .join("longshot")
            .join("LongshotLauncher.AppImage"),
    );
    candidates.into_iter().find(|p| p.is_file())
}

/// The mod is in the profile's mods folder.
pub fn is_installed(profile: &Profile) -> bool {
    installed_dir(profile).is_some()
}

/// Our folder in the profile's mods, when it is there.
pub fn installed_dir(profile: &Profile) -> Option<PathBuf> {
    find::our_mod_folders(&profile.mods())
        .into_iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(MOD_NAME))
}

/// Install into the profile `req.emu` names (a profile folder, or a data folder with profiles): the emulator's
/// install, into the profile's `mods/`. The launcher takes it from there.
pub fn install(req: &InstallRequest) -> Result<InstallResult> {
    let profile = find(&req.emu).ok_or_else(|| Error::NoModsDir(req.emu.clone()))?;
    crate::install::install_into(&profile.mods(), req, &profile.dir)
}

/// Remove the folders this app installed in the profile.
pub fn uninstall(path: &Path) -> Result<bool> {
    let profile = find(path).ok_or_else(|| Error::NoModsDir(path.to_path_buf()))?;
    let mut gone = false;
    for folder in find::our_mod_folders(&profile.mods()) {
        std::fs::remove_dir_all(&folder).map_err(|e| Error::io(&folder, e))?;
        gone = true;
    }
    Ok(gone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find::MARKER;

    fn temp_dir(tag: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("shb-rs-launcher-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn profile(data: &Path, id: &str, name: &str) -> PathBuf {
        let dir = data.join("profiles").join(id);
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        std::fs::write(
            dir.join("profile.json"),
            format!("\u{feff}{{\"v\": 1, \"name\": \"{name}\"}}"),
        )
        .unwrap();
        dir
    }

    #[test]
    fn a_profile_is_found_from_itself_a_data_folder_or_a_portable_folder() {
        let root = temp_dir("find");
        let data = root.join("Longshot").join("data");
        let first = profile(&data, "a1", "Ana");
        let default = profile(&data, "default", "Main");
        assert_eq!(
            find(&first).unwrap().name,
            "Ana",
            "the profile folder itself"
        );
        assert_eq!(
            find(&data).unwrap().dir,
            default,
            "a data folder: its default profile"
        );
        assert_eq!(
            find(&root.join("Longshot")).unwrap().dir,
            default,
            "a portable folder: data/ inside it"
        );
        std::fs::remove_dir_all(data.join("profiles").join("default")).unwrap();
        assert_eq!(find(&data).unwrap().dir, first, "no default: the first");
        assert!(find(&root.join("nothing")).is_none());
        assert!(find(&root).is_none(), "a folder with no profiles is none");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_settings_file_names_the_data_folder() {
        let root = temp_dir("settings");
        let file = root.join("launcher-settings.json");
        std::fs::write(
            &file,
            "\u{feff}{\"dataFolder\": \"D:\\\\Games\\\\Longshot\", \"other\": 1}",
        )
        .unwrap();
        assert_eq!(
            data_folder_in(&file),
            Some(PathBuf::from("D:\\Games\\Longshot"))
        );
        std::fs::write(&file, "{\"dataFolder\": \"\"}").unwrap();
        assert_eq!(data_folder_in(&file), None, "an empty one is none");
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(data_folder_in(&file), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn uninstall_takes_only_our_folder() {
        let root = temp_dir("uninstall");
        let dir = profile(&root, "default", "Main");
        let ours = dir.join("mods").join(MOD_NAME);
        std::fs::create_dir_all(ours.join("exefs")).unwrap();
        std::fs::write(ours.join(MARKER), "{}").unwrap();
        let other = dir.join("mods").join("SomeoneElse");
        std::fs::create_dir_all(other.join("romfs")).unwrap();
        let p = find(&dir).unwrap();
        assert!(is_installed(&p));
        assert!(uninstall(&dir).unwrap());
        assert!(!ours.exists() && other.exists(), "only our folder goes");
        assert!(!is_installed(&p));
        assert!(!uninstall(&dir).unwrap(), "nothing left to take");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
