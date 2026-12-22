//! Where myTerm's files go on each OS, and how to put them there safely.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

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
    /// `%APPDATA%` on Windows (holds the Start Menu).
    pub app_data: Option<PathBuf>,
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

/// A shortcut that launches myTerm (a Start Menu `.lnk` on Windows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub path: PathBuf,
    pub target: PathBuf,
    pub icon: PathBuf,
}

/// The files to write (or remove), and the directories to tidy up on uninstall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub os: Os,
    pub files: Vec<FileSpec>,
    pub shortcuts: Vec<Shortcut>,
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
    /// A generated shortcut was written again (it has no user content to back up).
    Refreshed(PathBuf),
    Removed(PathBuf),
    Missing(PathBuf),
    /// An old backup moved out of the macOS bundle.
    Moved {
        from: PathBuf,
        to: PathBuf,
    },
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
    /// The macOS bundle seal. Empty until [`sign_plan`] fills it in.
    Signature,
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
                (
                    contents.join("_CodeSignature/CodeResources"),
                    Kind::Signature,
                ),
            ];
            let dirs = vec![
                contents.join("MacOS"),
                contents.join("Resources"),
                contents.join("_CodeSignature"),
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
\t<key>NSLocalNetworkUsageDescription</key>\n\t<string>myTerm needs local network access so commands such as ssh can reach devices on your network.</string>\n\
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
        Kind::Signature => Vec::new(),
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
    plan.paths()
        .into_iter()
        .filter(|path| path.symlink_metadata().is_ok())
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
    let shortcuts = shortcuts(env);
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
        shortcuts,
        owned_dirs,
    }
}

/// Windows only: a Start Menu entry that launches myTerm with its icon.
fn shortcuts(env: &Env) -> Vec<Shortcut> {
    if env.os != Os::Windows {
        return Vec::new();
    }
    let root = install_root(env);
    let start_menu = env
        .app_data
        .clone()
        .unwrap_or_else(|| env.home.join("AppData").join("Roaming"))
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs");
    vec![Shortcut {
        path: start_menu.join("myTerm.lnk"),
        target: root.join("myterm.exe"),
        icon: root.join("myterm.ico"),
    }]
}

impl Plan {
    /// Every path the plan owns: files first, then shortcuts.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.files
            .iter()
            .map(|f| f.path.clone())
            .chain(self.shortcuts.iter().map(|s| s.path.clone()))
            .collect()
    }
}

/// The command that creates a shortcut: program arguments plus the environment
/// variables carrying the paths. Paths never appear inside the script text, so
/// a quote in a path cannot change what the script does.
pub fn shortcut_command(shortcut: &Shortcut) -> (Vec<String>, Vec<(String, std::ffi::OsString)>) {
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
        $s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:MYTERM_LNK); \
        $s.TargetPath = $env:MYTERM_TARGET; \
        $s.IconLocation = $env:MYTERM_ICON; \
        $s.WorkingDirectory = $env:USERPROFILE; \
        $s.Description = 'myTerm'; \
        $s.Save()";
    let mut icon = shortcut.icon.clone().into_os_string();
    icon.push(",0");
    (
        vec![
            "-NoProfile".to_string(),
            "-NonInteractive".to_string(),
            "-Command".to_string(),
            SCRIPT.to_string(),
        ],
        vec![
            (
                "MYTERM_LNK".to_string(),
                shortcut.path.clone().into_os_string(),
            ),
            (
                "MYTERM_TARGET".to_string(),
                shortcut.target.clone().into_os_string(),
            ),
            ("MYTERM_ICON".to_string(), icon),
        ],
    )
}

/// Create the shortcut by asking PowerShell's `WScript.Shell` (Windows only).
fn create_shortcut(shortcut: &Shortcut) -> io::Result<()> {
    let (args, vars) = shortcut_command(shortcut);
    let output = std::process::Command::new("powershell.exe")
        .args(args)
        .envs(vars)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "could not create the Start Menu shortcut: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Write every file in `plan`. With `dry_run`, only report what would happen.
pub fn apply(plan: &Plan, dry_run: bool) -> io::Result<Vec<Outcome>> {
    apply_with(plan, dry_run, &mut create_shortcut, &codesign)
}

/// Like [`apply`], with the shortcut creator injected (tests use a fake).
pub fn apply_with(
    plan: &Plan,
    dry_run: bool,
    make_shortcut: &mut dyn FnMut(&Shortcut) -> io::Result<()>,
    sign: &dyn Fn(&Path) -> io::Result<()>,
) -> io::Result<Vec<Outcome>> {
    let mut files = plan.files.clone();
    let mut outcomes = Vec::new();
    let mut backups = None;
    // macOS keeps permissions such as local network access only for a signed
    // app, and nothing but the app's own files may live inside the bundle.
    if let (Os::MacOs, Some(app)) = (plan.os, plan.owned_dirs.last()) {
        sign_files(app, &mut files, sign)?;
        // Renames cannot cross volumes, so follow a linked app to where it is.
        let real_app = if app.is_symlink() {
            std::fs::canonicalize(app)?
        } else {
            app.clone()
        };
        let dir = real_app.with_file_name("myTerm-backups");
        outcomes = move_old_backups(app, &dir, dry_run)?;
        backups = Some(dir);
    }
    let promised: Vec<PathBuf> = outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            Outcome::Moved { to, .. } => Some(to.clone()),
            _ => None,
        })
        .collect();
    for spec in &files {
        outcomes.push(apply_file(spec, backups.as_deref(), &promised, dry_run)?);
    }
    for shortcut in &plan.shortcuts {
        let existed = shortcut.path.symlink_metadata().is_ok();
        if !dry_run {
            if let Some(dir) = shortcut.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            make_shortcut(shortcut)?;
        }
        outcomes.push(if existed {
            Outcome::Refreshed(shortcut.path.clone())
        } else {
            Outcome::Created(shortcut.path.clone())
        });
    }
    Ok(outcomes)
}

/// Sign a copy of the bundle in a temporary directory and take the signed
/// files from it. Signing changes the executable, so comparing signed with
/// signed is what lets a second install report it unchanged.
fn sign_files(
    app: &Path,
    files: &mut [FileSpec],
    sign: &dyn Fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let stage = std::env::temp_dir().join(format!(
        "myterm-sign-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    // Fails if the path already exists, so nobody can prepare it for us.
    std::fs::create_dir(&stage)?;
    let result = (|| {
        let staged_app = stage.join("myTerm.app");
        let staged = |path: &Path| {
            path.strip_prefix(app)
                .map(|relative| staged_app.join(relative))
                .map_err(io::Error::other)
        };
        let seal = |spec: &FileSpec| spec.path.ends_with("_CodeSignature/CodeResources");
        for spec in files.iter().filter(|spec| !seal(spec)) {
            let mut copy = spec.clone();
            copy.path = staged(&spec.path)?;
            if let Some(dir) = copy.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            write_atomically(&copy)?;
        }
        sign(&staged_app)?;
        for spec in files.iter_mut() {
            spec.contents = std::fs::read(staged(&spec.path)?)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&stage);
    result
}

/// Ad-hoc sign the whole bundle. macOS only.
fn codesign(app: &Path) -> io::Result<()> {
    let output = std::process::Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(app)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "could not sign myTerm.app: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Earlier installers kept backups next to each file, inside the bundle,
/// which breaks its signature. Move them to `backups`.
fn move_old_backups(app: &Path, backups: &Path, dry_run: bool) -> io::Result<Vec<Outcome>> {
    let mut outcomes = Vec::new();
    for dir in ["Contents", "Contents/MacOS", "Contents/Resources"] {
        let entries = match std::fs::read_dir(app.join(dir)) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.contains(".myterm-backup") {
                continue;
            }
            let mut to = backups.join(&name);
            if to.symlink_metadata().is_ok() {
                to = free_backup_name(&to, &[]);
            }
            if !dry_run {
                std::fs::create_dir_all(backups)?;
                std::fs::rename(entry.path(), &to)?;
            }
            outcomes.push(Outcome::Moved {
                from: entry.path(),
                to,
            });
        }
    }
    Ok(outcomes)
}

fn apply_file(
    spec: &FileSpec,
    backups: Option<&Path>,
    promised: &[PathBuf],
    dry_run: bool,
) -> io::Result<Outcome> {
    let path = &spec.path;
    let existing = match std::fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    if existing.as_deref() == Some(spec.contents.as_slice()) {
        return Ok(Outcome::Unchanged(path.clone()));
    }
    let backup = existing
        .is_some()
        .then(|| match (backups, path.file_name()) {
            (Some(dir), Some(name)) => free_backup_name(&dir.join(name), promised),
            _ => free_backup_name(path, promised),
        });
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
        if let Some(dir) = backup.parent() {
            std::fs::create_dir_all(dir)?;
        }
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
fn free_backup_name(path: &Path, promised: &[PathBuf]) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut candidate = path.with_file_name(format!("{name}.myterm-backup"));
    let mut n = 2;
    while candidate.exists() || promised.contains(&candidate) {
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
    for shortcut in &plan.shortcuts {
        let exists = shortcut.path.symlink_metadata().is_ok();
        if exists && !dry_run {
            std::fs::remove_file(&shortcut.path)?;
        }
        outcomes.push(if exists {
            Outcome::Removed(shortcut.path.clone())
        } else {
            Outcome::Missing(shortcut.path.clone())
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
            app_data: None,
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
        install_mac(&plan_install(&e, &payload()), false).unwrap();
        let app = home.join("Applications/myTerm.app");
        remove(&plan_uninstall(&e), false).unwrap();
        assert!(!app.exists(), "empty bundle directory should be removed");

        install_mac(&plan_install(&e, &payload()), false).unwrap();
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

    // ---- Windows shortcut ----

    fn windows_env(home: &Path) -> Env {
        Env {
            os: Os::Windows,
            home: home.to_path_buf(),
            local_app_data: Some(home.join("Local")),
            app_data: Some(home.join("Roaming")),
            prefix: None,
        }
    }

    #[test]
    fn windows_gets_a_start_menu_shortcut_with_the_app_icon() {
        let plan = plan_install(&windows_env(Path::new("C:/Users/u")), &payload());
        assert_eq!(plan.shortcuts.len(), 1);
        let s = &plan.shortcuts[0];
        assert_eq!(
            s.path,
            PathBuf::from("C:/Users/u/Roaming/Microsoft/Windows/Start Menu/Programs/myTerm.lnk")
        );
        assert_eq!(
            s.target,
            PathBuf::from("C:/Users/u/Local/Programs/myTerm/myterm.exe")
        );
        assert_eq!(
            s.icon,
            PathBuf::from("C:/Users/u/Local/Programs/myTerm/myterm.ico")
        );
        assert!(
            plan.paths().contains(&s.path),
            "listed with the other paths"
        );
    }

    #[test]
    fn the_start_menu_falls_back_to_home_when_appdata_is_unset() {
        let mut e = windows_env(Path::new("C:/Users/u"));
        e.app_data = None;
        let plan = plan_install(&e, &payload());
        assert_eq!(
            plan.shortcuts[0].path,
            PathBuf::from(
                "C:/Users/u/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/myTerm.lnk"
            )
        );
    }

    #[test]
    fn other_systems_have_no_shortcuts_and_uninstall_knows_the_windows_one() {
        for os in [Os::Linux, Os::MacOs] {
            assert!(plan_install(&env(os, Path::new("/h")), &payload())
                .shortcuts
                .is_empty());
        }
        let install = plan_install(&windows_env(Path::new("C:/u")), &payload());
        let uninstall = plan_uninstall(&windows_env(Path::new("C:/u")));
        assert_eq!(install.shortcuts, uninstall.shortcuts);
    }

    #[test]
    fn the_shortcut_command_keeps_paths_out_of_the_script() {
        let s = Shortcut {
            path: PathBuf::from("C:/Start/O'Brien \"x\"; calc.exe/myTerm.lnk"),
            target: PathBuf::from("C:/Apps/my'Term/myterm.exe"),
            icon: PathBuf::from("C:/Apps/my'Term/myterm.ico"),
        };
        let (args, vars) = shortcut_command(&s);
        let script = args.join(" ");
        assert!(
            script.contains("CreateShortcut($env:MYTERM_LNK)"),
            "{script}"
        );
        assert!(
            !script.contains("O'Brien") && !script.contains("calc.exe"),
            "{script}"
        );
        let get = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        assert_eq!(get("MYTERM_LNK"), Some(s.path.clone().into_os_string()));
        assert_eq!(
            get("MYTERM_TARGET"),
            Some(s.target.clone().into_os_string())
        );
        let icon = get("MYTERM_ICON").unwrap().to_string_lossy().into_owned();
        assert!(
            icon.ends_with("myterm.ico,0"),
            "icon index is part of the value: {icon}"
        );
        assert!(
            args.iter().any(|a| a == "-NoProfile") && args.iter().any(|a| a == "-NonInteractive")
        );
    }

    #[test]
    fn applying_creates_the_shortcut_once_and_refreshes_it_later() {
        let home = scratch();
        let plan = plan_install(&windows_env(&home), &payload());
        let mut calls = Vec::new();
        let mut fake = |s: &Shortcut| -> io::Result<()> {
            calls.push(s.path.clone());
            std::fs::write(&s.path, b"LNK")
        };
        let first = apply_with(&plan, false, &mut fake, &fake_sign).unwrap();
        let second = apply_with(&plan, false, &mut fake, &fake_sign).unwrap();
        let lnk = plan.shortcuts[0].path.clone();
        assert!(first.contains(&Outcome::Created(lnk.clone())), "{first:?}");
        assert!(
            second.contains(&Outcome::Refreshed(lnk.clone())),
            "{second:?}"
        );
        assert_eq!(calls, vec![lnk.clone(), lnk]);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_dry_run_never_calls_the_shortcut_creator() {
        let home = scratch();
        let plan = plan_install(&windows_env(&home), &payload());
        let mut fake = |_: &Shortcut| -> io::Result<()> { panic!("must not run on a dry run") };
        let outcomes = apply_with(&plan, true, &mut fake, &fake_sign).unwrap();
        assert!(outcomes
            .iter()
            .any(|o| matches!(o, Outcome::Created(p) if p.ends_with("myTerm.lnk"))));
        assert!(!plan.shortcuts[0].path.exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_failing_shortcut_creator_fails_the_install() {
        let home = scratch();
        let plan = plan_install(&windows_env(&home), &payload());
        let mut fake =
            |_: &Shortcut| -> io::Result<()> { Err(io::Error::other("powershell failed")) };
        let err = apply_with(&plan, false, &mut fake, &fake_sign).unwrap_err();
        assert!(err.to_string().contains("powershell failed"), "{err}");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn uninstall_removes_the_shortcut_and_present_paths_sees_it() {
        let home = scratch();
        let e = windows_env(&home);
        let plan = plan_install(&e, &payload());
        let mut fake = |s: &Shortcut| -> io::Result<()> { std::fs::write(&s.path, b"LNK") };
        apply_with(&plan, false, &mut fake, &fake_sign).unwrap();
        let lnk = plan.shortcuts[0].path.clone();
        assert!(present_paths(&plan_uninstall(&e)).contains(&lnk));
        let outcomes = remove(&plan_uninstall(&e), false).unwrap();
        assert!(
            outcomes.contains(&Outcome::Removed(lnk.clone())),
            "{outcomes:?}"
        );
        assert!(!lnk.exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn powershell_really_creates_a_shortcut_on_windows() {
        let home = scratch();
        let exe = home.join("myterm.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let s = Shortcut {
            path: home.join("my test.lnk"),
            target: exe,
            icon: home.join("myterm.ico"),
        };
        create_shortcut(&s).unwrap();
        assert!(std::fs::metadata(&s.path).unwrap().len() > 0);
        std::fs::remove_dir_all(&home).unwrap();
    }

    // ---- symlinks: the installer must never write or delete through a link ----

    #[cfg(unix)]
    #[test]
    fn replacing_a_symlink_keeps_the_link_as_backup_and_never_writes_through_it() {
        let home = scratch();
        let e = env(Os::Linux, &home);
        let precious = home.join("precious.txt");
        std::fs::write(&precious, b"do not touch").unwrap();
        let bin = home.join(".local/bin/myterm");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&precious, &bin).unwrap();

        let outcomes = apply(&plan_install(&e, &payload()), false).unwrap();
        assert_eq!(
            std::fs::read(&precious).unwrap(),
            b"do not touch",
            "target was written through the link"
        );
        assert!(!std::fs::symlink_metadata(&bin)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read(&bin).unwrap(), b"BINARY");
        let backup = outcomes
            .iter()
            .find_map(|o| match o {
                Outcome::Replaced { path, backup } if *path == bin => Some(backup.clone()),
                _ => None,
            })
            .expect("replaced outcome");
        assert!(std::fs::symlink_metadata(&backup)
            .unwrap()
            .file_type()
            .is_symlink());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_symlink_is_replaced_without_creating_its_target() {
        let home = scratch();
        let e = env(Os::Linux, &home);
        let missing = home.join("nowhere/file");
        let bin = home.join(".local/bin/myterm");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&missing, &bin).unwrap();

        apply(&plan_install(&e, &payload()), false).unwrap();
        assert!(!missing.exists() && !home.join("nowhere").exists());
        assert_eq!(std::fs::read(&bin).unwrap(), b"BINARY");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn uninstall_removes_a_symlink_but_never_its_target() {
        let home = scratch();
        let e = env(Os::Linux, &home);
        let precious = home.join("precious.txt");
        std::fs::write(&precious, b"do not touch").unwrap();
        let bin = home.join(".local/bin/myterm");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&precious, &bin).unwrap();

        remove(&plan_uninstall(&e), false).unwrap();
        assert!(
            std::fs::symlink_metadata(&bin).is_err(),
            "the link itself is removed"
        );
        assert_eq!(std::fs::read(&precious).unwrap(), b"do not touch");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_directory_where_a_file_belongs_is_an_error_not_a_deletion() {
        let home = scratch();
        let e = env(Os::Linux, &home);
        let bin = home.join(".local/bin/myterm");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("keep.txt"), b"mine").unwrap();

        assert!(apply(&plan_install(&e, &payload()), false).is_err());
        assert!(remove(&plan_uninstall(&e), false).is_err());
        assert_eq!(std::fs::read(bin.join("keep.txt")).unwrap(), b"mine");
        std::fs::remove_dir_all(&home).unwrap();
    }

    // ---- macOS bundle signing ----

    /// Stands in for `codesign`: it changes the executable and writes the seal.
    fn fake_sign(app: &Path) -> io::Result<()> {
        let exe = app.join("Contents/MacOS/myterm");
        let mut bytes = std::fs::read(&exe)?;
        bytes.extend_from_slice(b"+SIGNED");
        std::fs::write(&exe, bytes)?;
        std::fs::create_dir_all(app.join("Contents/_CodeSignature"))?;
        std::fs::write(app.join("Contents/_CodeSignature/CodeResources"), b"SEAL")
    }

    fn install_mac(plan: &Plan, dry_run: bool) -> io::Result<Vec<Outcome>> {
        apply_with(plan, dry_run, &mut |_| Ok(()), &fake_sign)
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn macos_plist_explains_why_it_needs_the_local_network() {
        let plan = plan_install(&env(Os::MacOs, Path::new("/Users/u")), &payload());
        let plist = String::from_utf8(file(&plan, "Contents/Info.plist").contents.clone()).unwrap();
        assert!(plist.contains("<key>NSLocalNetworkUsageDescription</key>"));
    }

    #[test]
    fn macos_installs_the_signed_bundle_and_reinstalling_changes_nothing() {
        let home = scratch();
        let plan = plan_install(&env(Os::MacOs, &home), &payload());
        install_mac(&plan, false).unwrap();
        let contents = home.join("Applications/myTerm.app/Contents");
        assert_eq!(
            std::fs::read(contents.join("MacOS/myterm")).unwrap(),
            b"BINARY+SIGNED"
        );
        assert_eq!(
            std::fs::read(contents.join("_CodeSignature/CodeResources")).unwrap(),
            b"SEAL"
        );
        let again = install_mac(&plan, false).unwrap();
        assert!(
            again.iter().all(|o| matches!(o, Outcome::Unchanged(_))),
            "{again:?}"
        );
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn macos_backups_stay_outside_the_bundle() {
        let home = scratch();
        let env = env(Os::MacOs, &home);
        install_mac(&plan_install(&env, &payload()), false).unwrap();
        let mut newer = payload();
        newer.binary = b"NEWER".to_vec();
        install_mac(&plan_install(&env, &newer), false).unwrap();
        let apps = home.join("Applications");
        assert_eq!(names(&apps.join("myTerm.app/Contents/MacOS")), ["myterm"]);
        assert_eq!(
            std::fs::read(apps.join("myTerm-backups/myterm.myterm-backup")).unwrap(),
            b"BINARY+SIGNED"
        );
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn macos_moves_backups_left_inside_the_bundle_out_of_it() {
        let home = scratch();
        let apps = home.join("Applications");
        let contents = apps.join("myTerm.app/Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::write(contents.join("MacOS/myterm.myterm-backup-2"), b"OLD").unwrap();
        std::fs::write(contents.join("Info.plist.myterm-backup"), b"OLDPLIST").unwrap();
        let plan = plan_install(&env(Os::MacOs, &home), &payload());

        install_mac(&plan, true).unwrap();
        assert!(
            contents.join("Info.plist.myterm-backup").exists(),
            "dry run"
        );
        assert!(!apps.join("myTerm-backups").exists(), "dry run");

        install_mac(&plan, false).unwrap();
        assert_eq!(names(&contents.join("MacOS")), ["myterm"]);
        assert!(!contents.join("Info.plist.myterm-backup").exists());
        let kept = apps.join("myTerm-backups");
        assert_eq!(
            std::fs::read(kept.join("myterm.myterm-backup-2")).unwrap(),
            b"OLD"
        );
        assert_eq!(
            std::fs::read(kept.join("Info.plist.myterm-backup")).unwrap(),
            b"OLDPLIST"
        );
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn macos_writes_nothing_when_signing_fails() {
        let home = scratch();
        let plan = plan_install(&env(Os::MacOs, &home), &payload());
        let fail = |_: &Path| -> io::Result<()> { Err(io::Error::other("codesign failed")) };
        assert!(apply_with(&plan, false, &mut |_| Ok(()), &fail).is_err());
        assert!(!home.join("Applications").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn macos_uninstall_removes_the_signature_and_the_bundle() {
        let home = scratch();
        let env = env(Os::MacOs, &home);
        install_mac(&plan_install(&env, &payload()), false).unwrap();
        remove(&plan_uninstall(&env), false).unwrap();
        assert!(!home.join("Applications/myTerm.app").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn macos_dry_run_names_the_backups_the_install_will_make() {
        let home = scratch();
        let env = env(Os::MacOs, &home);
        install_mac(&plan_install(&env, &payload()), false).unwrap();
        let contents = home.join("Applications/myTerm.app/Contents");
        std::fs::write(contents.join("MacOS/myterm.myterm-backup"), b"OLD").unwrap();
        let mut newer = payload();
        newer.binary = b"NEWER".to_vec();
        let plan = plan_install(&env, &newer);
        let preview = install_mac(&plan, true).unwrap();
        assert_eq!(preview, install_mac(&plan, false).unwrap());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn macos_keeps_backups_on_the_volume_a_linked_app_lives_on() {
        let home = scratch();
        let elsewhere = home.join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("myTerm.app")).unwrap();
        std::fs::create_dir_all(home.join("Applications")).unwrap();
        std::os::unix::fs::symlink(
            elsewhere.join("myTerm.app"),
            home.join("Applications/myTerm.app"),
        )
        .unwrap();
        let env = env(Os::MacOs, &home);
        install_mac(&plan_install(&env, &payload()), false).unwrap();
        let mut newer = payload();
        newer.binary = b"NEWER".to_vec();
        install_mac(&plan_install(&env, &newer), false).unwrap();
        assert!(elsewhere
            .join("myTerm-backups/myterm.myterm-backup")
            .exists());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
