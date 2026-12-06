//! Where myTerm's files go on each OS, and how to put them there safely.

use std::io;
use std::path::{Path, PathBuf};

/// Target operating system of an installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }
}

/// Where to install. Built from the real environment, or by hand in tests.
#[derive(Debug, Clone)]
pub struct Env {
    pub os: Os,
    pub home: PathBuf,
    /// `%LOCALAPPDATA%` on Windows.
    pub local_app_data: Option<PathBuf>,
    /// Overrides the default location (`--prefix`).
    pub prefix: Option<PathBuf>,
}

/// Everything the installer carries inside itself.
#[derive(Debug, Clone, Default)]
pub struct Payload {
    pub version: String,
    pub binary: Vec<u8>,
    pub desktop: String,
    pub svg: Vec<u8>,
    /// PNG icons as `(size, bytes)`.
    pub png: Vec<(u32, Vec<u8>)>,
    pub icns: Vec<u8>,
    pub ico: Vec<u8>,
}

/// One file the installer owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSpec {
    pub path: PathBuf,
    pub contents: Vec<u8>,
    pub executable: bool,
}

/// The files to write (or remove), and the directories to tidy up on uninstall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub os: Os,
    pub files: Vec<FileSpec>,
    /// Removed on uninstall once empty. Shared directories (`~/.local/bin`,
    /// the hicolor tree) are never listed here.
    pub owned_dirs: Vec<PathBuf>,
}

/// What happened to one path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Created(PathBuf),
    /// The file existed with other contents; the old one was moved to `backup`.
    Replaced {
        path: PathBuf,
        backup: PathBuf,
    },
    Unchanged(PathBuf),
    Removed(PathBuf),
    Missing(PathBuf),
}

/// What a path in the layout holds.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Binary,
    Desktop,
    Svg,
    Png(u32),
    Plist,
    Icns,
    Ico,
}

/// Sizes installed on Linux, as hicolor directories.
const PNG_SIZES: [u32; 8] = [16, 24, 32, 48, 64, 128, 256, 512];

/// The same sizes, for tests in other modules.
#[cfg(test)]
pub const PNG_SIZES_FOR_TESTS: [u32; 8] = PNG_SIZES;

fn layout(env: &Env) -> (Vec<(PathBuf, Kind)>, Vec<PathBuf>) {
    let root = install_root(env);
    match env.os {
        Os::Linux => {
            let icons = root.join("share/icons/hicolor");
            let mut files = vec![
                (root.join("bin/myterm"), Kind::Binary),
                (
                    root.join("share/applications/myterm.desktop"),
                    Kind::Desktop,
                ),
                (icons.join("scalable/apps/myterm.svg"), Kind::Svg),
            ];
            for size in PNG_SIZES {
                files.push((
                    icons.join(format!("{size}x{size}/apps/myterm.png")),
                    Kind::Png(size),
                ));
            }
            (files, Vec::new())
        }
        Os::MacOs => {
            let contents = root.join("Contents");
            let files = vec![
                (contents.join("Info.plist"), Kind::Plist),
                (contents.join("MacOS/myterm"), Kind::Binary),
                (contents.join("Resources/myterm.icns"), Kind::Icns),
            ];
            let dirs = vec![
                contents.join("MacOS"),
                contents.join("Resources"),
                contents,
                root,
            ];
            (files, dirs)
        }
        Os::Windows => {
            let files = vec![
                (root.join("myterm.exe"), Kind::Binary),
                (root.join("myterm.ico"), Kind::Ico),
            ];
            (files, vec![root])
        }
    }
}

fn info_plist(version: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
\t<key>CFBundleName</key>\n\t<string>myTerm</string>\n\
\t<key>CFBundleDisplayName</key>\n\t<string>myTerm</string>\n\
\t<key>CFBundleIdentifier</key>\n\t<string>com.github.angeldelcorral.myterm</string>\n\
\t<key>CFBundleExecutable</key>\n\t<string>myterm</string>\n\
\t<key>CFBundleIconFile</key>\n\t<string>myterm</string>\n\
\t<key>CFBundlePackageType</key>\n\t<string>APPL</string>\n\
\t<key>CFBundleShortVersionString</key>\n\t<string>{version}</string>\n\
\t<key>CFBundleVersion</key>\n\t<string>{version}</string>\n\
\t<key>NSHighResolutionCapable</key>\n\t<true/>\n\
</dict>\n\
</plist>\n"
    )
}

fn contents_of(kind: Kind, payload: &Payload) -> Vec<u8> {
    match kind {
        Kind::Binary => payload.binary.clone(),
        Kind::Desktop => payload.desktop.clone().into_bytes(),
        Kind::Svg => payload.svg.clone(),
        Kind::Png(size) => payload
            .png
            .iter()
            .find(|(s, _)| *s == size)
            .map(|(_, bytes)| bytes.clone())
            .unwrap_or_default(),
        Kind::Plist => info_plist(&payload.version).into_bytes(),
        Kind::Icns => payload.icns.clone(),
        Kind::Ico => payload.ico.clone(),
    }
}

/// The directory the installation lives in (shown to the user).
pub fn install_root(env: &Env) -> PathBuf {
    match env.os {
        Os::Linux => env
            .prefix
            .clone()
            .unwrap_or_else(|| env.home.join(".local")),
        Os::MacOs => env
            .prefix
            .clone()
            .unwrap_or_else(|| env.home.join("Applications"))
            .join("myTerm.app"),
        Os::Windows => env
            .prefix
            .clone()
            .unwrap_or_else(|| {
                env.local_app_data
                    .clone()
                    .unwrap_or_else(|| env.home.join("AppData").join("Local"))
                    .join("Programs")
            })
            .join("myTerm"),
    }
}

/// Paths of `plan` that exist on disk right now.
pub fn present_paths(plan: &Plan) -> Vec<PathBuf> {
    plan.files
        .iter()
        .filter(|spec| spec.path.symlink_metadata().is_ok())
        .map(|spec| spec.path.clone())
        .collect()
}

pub fn plan_install(env: &Env, payload: &Payload) -> Plan {
    build_plan(env, Some(payload))
}

/// Every path an install could have written, without contents.
pub fn plan_uninstall(env: &Env) -> Plan {
    build_plan(env, None)
}

/// With a payload, icon sizes it does not carry are left out (an empty icon
/// would be worse than none); without one, every possible path is listed.
fn build_plan(env: &Env, payload: Option<&Payload>) -> Plan {
    let (layout, owned_dirs) = layout(env);
    let empty = Payload::default();
    let source = payload.unwrap_or(&empty);
    let files = layout
        .into_iter()
        .filter(|(_, kind)| match (kind, payload) {
            (Kind::Png(size), Some(p)) => p.png.iter().any(|(s, _)| s == size),
            _ => true,
        })
        .map(|(path, kind)| FileSpec {
            path,
            contents: contents_of(kind, source),
            executable: matches!(kind, Kind::Binary),
        })
        .collect();
    Plan {
        os: env.os,
        files,
        owned_dirs,
    }
}

/// Write every file in `plan`. With `dry_run`, only report what would happen.
pub fn apply(plan: &Plan, dry_run: bool) -> io::Result<Vec<Outcome>> {
    plan.files
        .iter()
        .map(|spec| apply_file(spec, dry_run))
        .collect()
}

fn apply_file(spec: &FileSpec, dry_run: bool) -> io::Result<Outcome> {
    let path = &spec.path;
    let existing = match std::fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    if existing.as_deref() == Some(spec.contents.as_slice()) {
        return Ok(Outcome::Unchanged(path.clone()));
    }
    let backup = existing.is_some().then(|| free_backup_name(path));
    if dry_run {
        return Ok(match backup {
            Some(backup) => Outcome::Replaced {
                path: path.clone(),
                backup,
            },
            None => Outcome::Created(path.clone()),
        });
    }

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if let Some(backup) = &backup {
        std::fs::rename(path, backup)?;
    }
    write_atomically(spec)?;
    Ok(match backup {
        Some(backup) => Outcome::Replaced {
            path: path.clone(),
            backup,
        },
        None => Outcome::Created(path.clone()),
    })
}

/// `<file>.myterm-backup`, or `-2`, `-3`... when earlier backups exist.
fn free_backup_name(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut candidate = path.with_file_name(format!("{name}.myterm-backup"));
    let mut n = 2;
    while candidate.exists() {
        candidate = path.with_file_name(format!("{name}.myterm-backup-{n}"));
        n += 1;
    }
    candidate
}

/// Write to a sibling temporary file, then rename it into place.
fn write_atomically(spec: &FileSpec) -> io::Result<()> {
    let name = spec
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = spec.path.with_file_name(format!(".{name}.myterm-tmp"));
    std::fs::write(&tmp, &spec.contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if spec.executable { 0o755 } else { 0o644 };
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))?;
    }
    if let Err(err) = std::fs::rename(&tmp, &spec.path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// Remove every file in `plan`, then its owned directories when empty.
pub fn remove(plan: &Plan, dry_run: bool) -> io::Result<Vec<Outcome>> {
    let mut outcomes = Vec::new();
    for spec in &plan.files {
        let exists = spec.path.symlink_metadata().is_ok();
        if exists && !dry_run {
            std::fs::remove_file(&spec.path)?;
        }
        outcomes.push(if exists {
            Outcome::Removed(spec.path.clone())
        } else {
            Outcome::Missing(spec.path.clone())
        });
    }
    if !dry_run {
        // `remove_dir` only succeeds on empty directories, so anything the
        // user put next to our files stays.
        for dir in &plan.owned_dirs {
            let _ = std::fs::remove_dir(dir);
        }
    }
    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "myterm-installer-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn payload() -> Payload {
        Payload {
            version: "9.9.9".into(),
            binary: b"BINARY".to_vec(),
            desktop: "[Desktop Entry]\nName=myTerm\n".into(),
            svg: b"<svg/>".to_vec(),
            png: PNG_SIZES
                .iter()
                .map(|s| (*s, format!("P{s}").into_bytes()))
                .collect(),
            icns: b"ICNS".to_vec(),
            ico: b"ICO".to_vec(),
        }
    }

    fn env(os: Os, home: &Path) -> Env {
        Env {
            os,
            home: home.to_path_buf(),
            local_app_data: Some(home.join("LocalAppData")),
            prefix: None,
        }
    }

    fn file<'a>(plan: &'a Plan, tail: &str) -> &'a FileSpec {
        plan.files
            .iter()
            .find(|f| f.path.ends_with(tail))
            .unwrap_or_else(|| panic!("no file ending in {tail}: {:?}", plan.files))
    }

    #[test]
    fn linux_installs_binary_desktop_entry_and_icons_under_local() {
        let home = PathBuf::from("/home/u");
        let plan = plan_install(&env(Os::Linux, &home), &payload());
        let paths: Vec<_> = plan.files.iter().map(|f| f.path.clone()).collect();
        for expected in [
            "/home/u/.local/bin/myterm",
            "/home/u/.local/share/applications/myterm.desktop",
            "/home/u/.local/share/icons/hicolor/16x16/apps/myterm.png",
            "/home/u/.local/share/icons/hicolor/256x256/apps/myterm.png",
            "/home/u/.local/share/icons/hicolor/scalable/apps/myterm.svg",
        ] {
            assert!(paths.contains(&PathBuf::from(expected)), "{expected}");
        }
        assert_eq!(plan.files.len(), 3 + PNG_SIZES.len());
        assert!(plan.owned_dirs.is_empty());
        assert_eq!(file(&plan, "bin/myterm").contents, b"BINARY");
        assert!(file(&plan, "bin/myterm").executable);
        assert!(!file(&plan, "myterm.desktop").executable);
    }

    #[test]
    fn linux_prefix_replaces_local() {
        let mut e = env(Os::Linux, Path::new("/home/u"));
        e.prefix = Some(PathBuf::from("/usr/local"));
        let plan = plan_install(&e, &payload());
        assert!(plan
            .files
            .iter()
            .any(|f| f.path == Path::new("/usr/local/bin/myterm")));
        assert!(plan
            .files
            .iter()
            .any(|f| f.path == Path::new("/usr/local/share/applications/myterm.desktop")));
    }

    #[test]
    fn macos_installs_an_app_bundle_with_plist_and_icon() {
        let plan = plan_install(&env(Os::MacOs, Path::new("/Users/u")), &payload());
        let root = PathBuf::from("/Users/u/Applications/myTerm.app/Contents");
        assert_eq!(
            file(&plan, "Contents/MacOS/myterm").path,
            root.join("MacOS/myterm")
        );
        assert!(file(&plan, "Contents/MacOS/myterm").executable);
        assert_eq!(file(&plan, "Resources/myterm.icns").contents, b"ICNS");
        let plist = String::from_utf8(file(&plan, "Contents/Info.plist").contents.clone()).unwrap();
        assert!(plist.contains("<string>myterm</string>"), "executable");
        assert!(plist.contains("<key>CFBundleIconFile</key>"));
        assert!(plist.contains("<string>9.9.9</string>"), "version");
        assert!(plan
            .owned_dirs
            .contains(&PathBuf::from("/Users/u/Applications/myTerm.app")));
    }

    #[test]
    fn windows_installs_under_local_app_data_programs() {
        let plan = plan_install(&env(Os::Windows, Path::new("C:/Users/u")), &payload());
        let dir = PathBuf::from("C:/Users/u/LocalAppData/Programs/myTerm");
        assert_eq!(file(&plan, "myterm.exe").path, dir.join("myterm.exe"));
        assert_eq!(file(&plan, "myterm.ico").contents, b"ICO");
        assert!(plan.owned_dirs.contains(&dir));
    }

    #[test]
    fn windows_falls_back_to_home_when_local_app_data_is_unset() {
        let mut e = env(Os::Windows, Path::new("C:/Users/u"));
        e.local_app_data = None;
        let plan = plan_install(&e, &payload());
        assert!(plan
            .files
            .iter()
            .any(|f| f.path == Path::new("C:/Users/u/AppData/Local/Programs/myTerm/myterm.exe")));
    }

    #[test]
    fn uninstall_plan_has_the_same_paths_as_install() {
        for os in [Os::Linux, Os::MacOs, Os::Windows] {
            let e = env(os, Path::new("/h"));
            let installed: Vec<_> = plan_install(&e, &payload())
                .files
                .into_iter()
                .map(|f| f.path)
                .collect();
            let removed: Vec<_> = plan_uninstall(&e)
                .files
                .into_iter()
                .map(|f| f.path)
                .collect();
            assert_eq!(installed, removed, "{os:?}");
        }
    }

    #[test]
    fn apply_creates_files_with_contents_and_modes() {
        let home = scratch();
        let plan = plan_install(&env(Os::Linux, &home), &payload());
        let outcomes = apply(&plan, false).unwrap();
        assert_eq!(outcomes.len(), plan.files.len());
        assert!(outcomes.iter().all(|o| matches!(o, Outcome::Created(_))));
        let bin = home.join(".local/bin/myterm");
        assert_eq!(std::fs::read(&bin).unwrap(), b"BINARY");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&bin).unwrap().permissions().mode() & 0o777,
                0o755
            );
            let desktop = home.join(".local/share/applications/myterm.desktop");
            assert_eq!(
                std::fs::metadata(desktop).unwrap().permissions().mode() & 0o777,
                0o644
            );
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn applying_twice_changes_nothing_the_second_time() {
        let home = scratch();
        let plan = plan_install(&env(Os::Linux, &home), &payload());
        apply(&plan, false).unwrap();
        let again = apply(&plan, false).unwrap();
        assert!(
            again.iter().all(|o| matches!(o, Outcome::Unchanged(_))),
            "{again:?}"
        );
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_different_existing_file_is_backed_up_not_lost() {
        let home = scratch();
        let plan = plan_install(&env(Os::Linux, &home), &payload());
        let bin = home.join(".local/bin/myterm");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, b"OLD").unwrap();

        let outcomes = apply(&plan, false).unwrap();
        let backup = outcomes
            .iter()
            .find_map(|o| match o {
                Outcome::Replaced { path, backup } if *path == bin => Some(backup.clone()),
                _ => None,
            })
            .expect("replaced outcome");
        assert_eq!(std::fs::read(&backup).unwrap(), b"OLD");
        assert_eq!(std::fs::read(&bin).unwrap(), b"BINARY");

        // A second replacement must not overwrite the first backup.
        std::fs::write(&bin, b"OLDER").unwrap();
        let outcomes = apply(&plan, false).unwrap();
        let second = outcomes
            .iter()
            .find_map(|o| match o {
                Outcome::Replaced { path, backup } if *path == bin => Some(backup.clone()),
                _ => None,
            })
            .expect("second replaced outcome");
        assert_ne!(second, backup);
        assert_eq!(std::fs::read(&backup).unwrap(), b"OLD");
        assert_eq!(std::fs::read(&second).unwrap(), b"OLDER");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn dry_run_touches_nothing() {
        let home = scratch();
        let plan = plan_install(&env(Os::Linux, &home), &payload());
        let outcomes = apply(&plan, true).unwrap();
        assert_eq!(outcomes.len(), plan.files.len());
        assert!(!home.join(".local").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn uninstall_removes_only_what_was_installed() {
        let home = scratch();
        let e = env(Os::Linux, &home);
        apply(&plan_install(&e, &payload()), false).unwrap();
        let foreign = home.join(".local/bin/other-tool");
        std::fs::write(&foreign, b"keep me").unwrap();

        let outcomes = remove(&plan_uninstall(&e), false).unwrap();
        assert!(
            outcomes.iter().all(|o| matches!(o, Outcome::Removed(_))),
            "{outcomes:?}"
        );
        assert!(!home.join(".local/bin/myterm").exists());
        assert!(!home
            .join(".local/share/applications/myterm.desktop")
            .exists());
        assert_eq!(std::fs::read(&foreign).unwrap(), b"keep me");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn uninstalling_when_nothing_is_installed_is_fine() {
        let home = scratch();
        let outcomes = remove(&plan_uninstall(&env(Os::Linux, &home)), false).unwrap();
        assert!(outcomes.iter().all(|o| matches!(o, Outcome::Missing(_))));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn uninstall_tidies_owned_directories_but_keeps_foreign_content() {
        let home = scratch();
        let e = env(Os::MacOs, &home);
        apply(&plan_install(&e, &payload()), false).unwrap();
        let app = home.join("Applications/myTerm.app");
        remove(&plan_uninstall(&e), false).unwrap();
        assert!(!app.exists(), "empty bundle directory should be removed");

        apply(&plan_install(&e, &payload()), false).unwrap();
        std::fs::write(app.join("Contents/user-note.txt"), b"mine").unwrap();
        remove(&plan_uninstall(&e), false).unwrap();
        assert!(
            app.join("Contents/user-note.txt").exists(),
            "foreign file kept"
        );
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn dry_run_remove_deletes_nothing() {
        let home = scratch();
        let e = env(Os::Linux, &home);
        apply(&plan_install(&e, &payload()), false).unwrap();
        remove(&plan_uninstall(&e), true).unwrap();
        assert!(home.join(".local/bin/myterm").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn icon_sizes_missing_from_the_payload_are_not_written_empty() {
        let mut partial = payload();
        partial.png.retain(|(size, _)| *size == 64);
        let plan = plan_install(&env(Os::Linux, Path::new("/h")), &partial);
        let pngs: Vec<_> = plan
            .files
            .iter()
            .filter(|f| f.path.extension().is_some_and(|e| e == "png"))
            .collect();
        assert_eq!(pngs.len(), 1);
        assert_eq!(pngs[0].contents, b"P64");
        // Uninstall still knows every size an install could have written.
        let removable = plan_uninstall(&env(Os::Linux, Path::new("/h")));
        assert_eq!(removable.files.len(), 3 + PNG_SIZES.len());
    }

    #[test]
    fn install_root_is_the_directory_the_user_should_look_in() {
        assert_eq!(
            install_root(&env(Os::Linux, Path::new("/home/u"))),
            PathBuf::from("/home/u/.local")
        );
        assert_eq!(
            install_root(&env(Os::MacOs, Path::new("/Users/u"))),
            PathBuf::from("/Users/u/Applications/myTerm.app")
        );
        assert_eq!(
            install_root(&env(Os::Windows, Path::new("C:/Users/u"))),
            PathBuf::from("C:/Users/u/LocalAppData/Programs/myTerm")
        );
        let mut e = env(Os::Linux, Path::new("/home/u"));
        e.prefix = Some(PathBuf::from("/opt/x"));
        assert_eq!(install_root(&e), PathBuf::from("/opt/x"));
    }

    #[test]
    fn present_paths_reports_only_files_that_exist() {
        let home = scratch();
        let e = env(Os::Linux, &home);
        let plan = plan_uninstall(&e);
        assert!(present_paths(&plan).is_empty());
        apply(&plan_install(&e, &payload()), false).unwrap();
        assert_eq!(present_paths(&plan).len(), plan.files.len());
        std::fs::remove_file(home.join(".local/bin/myterm")).unwrap();
        assert_eq!(present_paths(&plan).len(), plan.files.len() - 1);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
