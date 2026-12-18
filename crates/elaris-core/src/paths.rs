// SPDX-License-Identifier: GPL-3.0-only

//! Where Elaris keeps its data and config on each platform, and how paths appear in messages.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub application_dir: PathBuf,
    pub profile_dir: PathBuf,
    pub history_file: PathBuf,
    pub session_file: PathBuf,
    /// Finished downloads kept across restarts (`download_history`).
    pub download_history_file: PathBuf,
    /// The user's bookmarks (`bookmarks`).
    pub bookmarks_file: PathBuf,
    /// The profile's Passport (`passport`).
    pub passport_file: PathBuf,
    pub config_file: PathBuf,
}

fn home_directory() -> Option<PathBuf> {
    #[cfg(windows)]
    return std::env::home_dir();
    #[cfg(not(windows))]
    std::env::var_os("HOME").map(PathBuf::from)
}

impl Paths {
    pub fn resolve() -> io::Result<Self> {
        let home = home_directory();
        #[cfg(windows)]
        let (platform, data_home, config_home) = (
            Platform::Windows,
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
            None::<PathBuf>,
        );
        #[cfg(not(windows))]
        let (platform, data_home, config_home) = (
            if cfg!(target_os = "macos") {
                Platform::MacOs
            } else {
                Platform::Linux
            },
            std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
            std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        );
        let data_dir = std::env::var_os("ELARIS_DATA_DIR")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let explicit_profile_dir = std::env::var_os("ELARIS_LADYBIRD_PROFILE_DIR")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        Self::resolve_with(
            platform,
            data_dir.as_deref(),
            home.as_deref(),
            data_home.as_deref(),
            config_home.as_deref(),
            explicit_profile_dir.as_deref(),
            cfg!(debug_assertions),
        )
    }

    pub fn resolve_with(
        platform: Platform,
        data_dir: Option<&Path>,
        home: Option<&Path>,
        data_home: Option<&Path>,
        config_home: Option<&Path>,
        explicit_profile_dir: Option<&Path>,
        development: bool,
    ) -> io::Result<Self> {
        let application_dir = if let Some(data_dir) = data_dir {
            if !data_dir.is_absolute() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "ELARIS_DATA_DIR must be an absolute path",
                ));
            }
            data_dir.to_path_buf()
        } else {
            application_dir(platform, home, data_home, development).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "cannot locate Elaris data directory",
                )
            })?
        };
        let profile_dir = profile_directory(&application_dir, explicit_profile_dir);
        let config_dir = if data_dir.is_some() || matches!(platform, Platform::Windows) {
            application_dir.clone()
        } else {
            config_directory(platform, home, config_home, development).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "cannot locate Elaris configuration directory",
                )
            })?
        };
        Ok(Self {
            history_file: application_dir.join("history.sqlite"),
            session_file: application_dir.join("session.json"),
            download_history_file: application_dir.join("downloads.json"),
            bookmarks_file: config_dir.join("bookmarks.toml"),
            passport_file: application_dir.join("passport.json"),
            config_file: config_dir.join("config.toml"),
            application_dir,
            profile_dir,
        })
    }

    /// The files of a profile that owns a whole directory. Its configuration lives beside its data.
    pub fn for_profile_root(root: &Path) -> Self {
        Self {
            application_dir: root.to_path_buf(),
            profile_dir: root.join("profile"),
            history_file: root.join("history.sqlite"),
            session_file: root.join("session.json"),
            download_history_file: root.join("downloads.json"),
            bookmarks_file: root.join("bookmarks.toml"),
            passport_file: root.join("passport.json"),
            config_file: root.join("config.toml"),
        }
    }

    pub fn create_directories(&self) -> io::Result<()> {
        create_private_dir(&self.application_dir)?;
        create_private_dir(&self.profile_dir)?;
        if let Some(parent) = self.config_file.parent() {
            create_private_dir(parent)?;
        }
        Ok(())
    }
}

/// A path for a message. The home directory shows as `~`, so logs and errors do not carry the user's name.
pub fn display_path(path: &Path) -> String {
    redact_home(path, home_directory().as_deref())
}

fn redact_home(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home
        && let Ok(rest) = path.strip_prefix(home)
    {
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

#[cfg(test)]
mod redaction_tests {
    use super::redact_home;
    use std::path::Path;

    #[test]
    fn the_home_directory_shows_as_tilde() {
        let home = Path::new("/Users/someone");
        assert_eq!(
            redact_home(
                Path::new("/Users/someone/Library/Application Support/Elaris/session.json"),
                Some(home)
            ),
            "~/Library/Application Support/Elaris/session.json"
        );
        assert_eq!(
            redact_home(Path::new("/var/tmp/profile"), Some(home)),
            "/var/tmp/profile"
        );
        assert_eq!(
            redact_home(Path::new("/Users/someonelse/x"), Some(home)),
            "/Users/someonelse/x"
        );
        assert_eq!(
            redact_home(Path::new("/Users/someone/x"), None),
            "/Users/someone/x"
        );
    }
}

pub fn default_download_directory() -> PathBuf {
    let home = home_directory().unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    #[cfg(target_os = "linux")]
    if let Some(path) = xdg_download_directory(
        &home,
        std::env::var_os("XDG_DOWNLOAD_DIR").as_deref(),
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .as_deref(),
    ) {
        return path;
    }
    home.join("Downloads")
}

#[cfg(target_os = "linux")]
fn xdg_download_directory(
    home: &Path,
    environment_path: Option<&std::ffi::OsStr>,
    config_home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path) = environment_path.map(PathBuf::from)
        && path.is_absolute()
    {
        return Some(path);
    }
    let default_config_home = home.join(".config");
    let config_home = config_home
        .filter(|path| path.is_absolute())
        .unwrap_or(&default_config_home);
    let contents = fs::read_to_string(config_home.join("user-dirs.dirs")).ok()?;
    contents
        .lines()
        .filter_map(|line| parse_xdg_download_directory(line, home))
        .next_back()
}

pub fn parse_xdg_download_directory(line: &str, home: &Path) -> Option<PathBuf> {
    let value = line
        .strip_prefix("XDG_DOWNLOAD_DIR")?
        .trim_start()
        .strip_prefix('=')?
        .trim_start()
        .strip_prefix('"')?;
    let (prefix, rest) = value
        .strip_prefix("$HOME")
        .map(|rest| (Some(home), rest))
        .or_else(|| value.starts_with('/').then_some((None, value)))?;
    let mut path = prefix
        .map(|home| home.as_os_str().to_os_string())
        .unwrap_or_default();
    let mut chars = rest.chars();
    let mut closed = false;
    while let Some(character) = chars.next() {
        match character {
            '"' => {
                closed = true;
                break;
            }
            '\\' => match chars.clone().next() {
                Some(next @ ('$' | '`' | '"' | '\\')) => {
                    path.push(next.to_string());
                    chars.next();
                }
                _ => path.push("\\"),
            },
            other => path.push(other.to_string()),
        }
    }
    let trailing = chars.as_str().trim();
    let path = PathBuf::from(path);
    (closed && (trailing.is_empty() || trailing.starts_with('#')) && path.is_absolute())
        .then_some(path)
}

pub fn profile_directory(application_dir: &Path, explicit: Option<&Path>) -> PathBuf {
    explicit
        .map(Path::to_path_buf)
        .unwrap_or_else(|| application_dir.join("profile"))
}

#[derive(Clone, Copy)]
/// The platform whose conventions pick the directories. All are always available, so the path rules are tested
/// on every host.
pub enum Platform {
    MacOs,
    Linux,
    Windows,
}

pub fn application_dir(
    platform: Platform,
    home: Option<&Path>,
    data_home: Option<&Path>,
    development: bool,
) -> Option<PathBuf> {
    let variant = |root: PathBuf| {
        if development {
            root.join("development")
        } else {
            root
        }
    };
    match platform {
        Platform::MacOs => Some(variant(home?.join("Library/Application Support/Elaris"))),
        Platform::Windows => {
            let local = data_home
                .filter(|path| path.is_absolute())
                .map(Path::to_path_buf)
                .or_else(|| home.map(|home| home.join("AppData/Local")))?;
            Some(variant(local.join("Elaris")))
        }
        Platform::Linux => {
            let data_home = data_home
                .filter(|path| path.is_absolute())
                .map(Path::to_path_buf)
                .or_else(|| home.map(|home| home.join(".local/share")))?;
            let legacy = variant(data_home.join("Elaris"));
            // Keep using the old directory if it exists or cannot be inspected. Never move
            // a profile or silently start a new one when the original path is inaccessible.
            match fs::symlink_metadata(&legacy) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    Some(variant(data_home.join("elaris")))
                }
                _ => Some(legacy),
            }
        }
    }
}

pub fn config_directory(
    platform: Platform,
    home: Option<&Path>,
    config_home: Option<&Path>,
    development: bool,
) -> Option<PathBuf> {
    let root = match platform {
        Platform::MacOs => home?.join("Library/Application Support/Elaris"),
        Platform::Windows => return application_dir(platform, home, config_home, development),
        Platform::Linux => config_home
            .filter(|path| path.is_absolute())
            .map(Path::to_path_buf)
            .or_else(|| home.map(|home| home.join(".config")))?
            .join("elaris"),
    };
    Some(if development {
        root.join("development")
    } else {
        root
    })
}

/// Makes sure `path` is a directory only this user can enter, deciding everything on one open
/// directory rather than on the path, which could be replaced between a check and a change: what
/// is inspected is what is changed, and a symlink is never followed to change its target.
///
/// With `allow_symlink`, a symlink to a directory is accepted when that directory is already
/// private to this user, and refused otherwise.
#[cfg(unix)]
pub(crate) fn restrict_directory(path: &Path, allow_symlink: bool) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let open = |follow: bool| {
        let flags = libc::O_DIRECTORY | if follow { 0 } else { libc::O_NOFOLLOW };
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(flags)
            .open(path)
    };
    let not_a_directory = || {
        io::Error::new(
            io::ErrorKind::NotADirectory,
            "browser data path is not a directory",
        )
    };
    match open(false) {
        Ok(directory) => {
            if directory.metadata()?.permissions().mode() & 0o077 != 0 {
                directory.set_permissions(fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        }
        // Where the final component is a symlink, `O_NOFOLLOW` fails with `ELOOP`, or with
        // `ENOTDIR` beside `O_DIRECTORY`, depending on the system.
        Err(error)
            if allow_symlink
                && matches!(error.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) =>
        {
            let target = open(true).map_err(|error| {
                if error.raw_os_error() == Some(libc::ENOTDIR) {
                    not_a_directory()
                } else {
                    error
                }
            })?;
            if target.metadata()?.permissions().mode() & 0o077 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "symlinked browser data directory is accessible by other users",
                ));
            }
            Ok(())
        }
        Err(error) if matches!(error.raw_os_error(), Some(libc::ENOTDIR | libc::ELOOP)) => {
            Err(not_a_directory())
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    #[cfg(unix)]
    {
        // A symlinked data directory is the user's own arrangement: it is accepted when its target
        // is already private, and never changed.
        restrict_directory(path, true)?;
    }
    Ok(())
}

#[cfg(test)]
mod resolution_tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    #[test]
    fn windows_keeps_settings_with_local_profile_data() {
        let local = std::env::temp_dir();
        let paths = Paths::resolve_with(
            Platform::Windows,
            None,
            None,
            Some(&local),
            None,
            None,
            true,
        )
        .unwrap();
        let root = local.join("Elaris/development");
        assert_eq!(paths.config_file, root.join("config.toml"));
        assert_eq!(paths.profile_dir, root.join("profile"));
        assert_eq!(
            application_dir(Platform::Windows, Some(&local), None, false),
            Some(local.join("AppData/Local/Elaris"))
        );
    }

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("elaris-paths-{}-{id}", std::process::id()));
            fs::create_dir_all(&path).expect("create temporary data directory");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn macos_and_linux_paths_follow_native_conventions() {
        let temp = TempDir::new();
        let home = temp.0.as_path();
        let xdg = home.join("custom-data");
        assert_eq!(
            application_dir(Platform::MacOs, Some(home), None, false),
            Some(home.join("Library/Application Support/Elaris"))
        );
        assert_eq!(
            application_dir(Platform::Linux, Some(home), None, false),
            Some(home.join(".local/share/elaris"))
        );
        assert_eq!(
            application_dir(Platform::Linux, Some(home), Some(&xdg), false),
            Some(xdg.join("elaris"))
        );
        assert_eq!(
            application_dir(
                Platform::Linux,
                Some(home),
                Some(Path::new("relative")),
                false
            ),
            Some(home.join(".local/share/elaris"))
        );
    }

    #[test]
    fn existing_linux_data_is_used_without_migrating_it() {
        let temp = TempDir::new();
        let home = temp.0.as_path();
        let xdg = home.join("custom-data");
        let legacy = xdg.join("Elaris");
        fs::create_dir_all(legacy.join("profile")).unwrap();
        let session = legacy.join("session.json");
        fs::write(&session, "saved session").unwrap();

        let paths = Paths::resolve_with(
            Platform::Linux,
            None,
            Some(home),
            Some(&xdg),
            None,
            None,
            false,
        )
        .unwrap();
        assert_eq!(paths.session_file, session);
        assert_eq!(paths.profile_dir, legacy.join("profile"));
        assert_eq!(
            fs::read_to_string(paths.session_file).unwrap(),
            "saved session"
        );
        assert_eq!(
            application_dir(Platform::Linux, Some(home), Some(&xdg), true),
            Some(xdg.join("elaris/development"))
        );

        fs::create_dir_all(legacy.join("development")).unwrap();
        fs::create_dir_all(xdg.join("elaris")).unwrap();
        assert_eq!(
            application_dir(Platform::Linux, Some(home), Some(&xdg), false),
            Some(legacy.clone())
        );
        assert_eq!(
            application_dir(Platform::Linux, Some(home), Some(&xdg), true),
            Some(legacy.join("development"))
        );
    }

    #[test]
    fn development_paths_are_isolated_from_release_paths() {
        let home = Path::new("/home/tester");
        let release = application_dir(Platform::Linux, Some(home), None, false).unwrap();
        let development = application_dir(Platform::Linux, Some(home), None, true).unwrap();
        assert_eq!(development, release.join("development"));
        let config_release = config_directory(Platform::Linux, Some(home), None, false).unwrap();
        let config_development = config_directory(Platform::Linux, Some(home), None, true).unwrap();
        assert_eq!(config_development, config_release.join("development"));
    }

    #[cfg(unix)]
    #[test]
    fn existing_browser_data_directories_are_restricted_to_the_current_user() {
        use std::os::unix::fs::PermissionsExt;

        let temp = TempDir::new();
        let home = temp.0.join("home");
        let data = home.join(".local/share/Elaris");
        let profile = data.join("profile");
        let config = temp.0.join("config/elaris");
        fs::create_dir_all(&profile).expect("create existing profile directory");
        fs::create_dir_all(&config).expect("create existing config directory");
        for path in [&data, &profile, &config] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))
                .expect("make existing directory broadly accessible");
        }

        let paths = Paths::resolve_with(
            Platform::Linux,
            None,
            Some(&home),
            None,
            Some(&temp.0.join("config")),
            None,
            false,
        )
        .expect("resolve browser paths");
        paths
            .create_directories()
            .expect("restrict existing browser data directories");

        for path in [&data, &profile, &config] {
            assert_eq!(
                fs::metadata(path)
                    .expect("read directory metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o700,
                "{path:?} must not be readable by other users"
            );
        }
    }

    /// The check and the change are made on one open directory, so a path that is a symlink when
    /// the change is made is never followed, whatever it was a moment before.
    #[cfg(unix)]
    #[test]
    fn restricting_a_directory_never_changes_what_a_symlink_points_at() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let temp = TempDir::new();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let victim = temp.0.join("victim");
        fs::create_dir(&victim).unwrap();
        fs::set_permissions(&victim, fs::Permissions::from_mode(0o755)).unwrap();
        let link = temp.0.join("link");
        symlink(&victim, &link).unwrap();
        // Negative controls: a real directory is tightened, and a file is not a directory.
        let real = temp.0.join("real");
        fs::create_dir(&real).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).unwrap();
        restrict_directory(&real, false).unwrap();
        assert_eq!(mode(&real), 0o700);
        let file = temp.0.join("file");
        fs::write(&file, b"x").unwrap();
        for allow in [false, true] {
            assert_eq!(
                restrict_directory(&file, allow).unwrap_err().kind(),
                io::ErrorKind::NotADirectory
            );
        }
        // The symlink is refused, or accepted only for a target that is already private, and in
        // no case is the target's mode changed.
        assert!(restrict_directory(&link, false).is_err());
        assert_eq!(
            restrict_directory(&link, true).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(mode(&victim), 0o755);
        fs::set_permissions(&victim, fs::Permissions::from_mode(0o700)).unwrap();
        restrict_directory(&link, true).unwrap();
        assert!(restrict_directory(&link, false).is_err());
        assert_eq!(mode(&victim), 0o700);
    }

    #[cfg(unix)]
    #[test]
    fn broadly_accessible_symlinked_data_directory_fails_closed() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let temp = TempDir::new();
        let target = temp.0.join("shared");
        let link = temp.0.join("elaris-data");
        fs::create_dir(&target).expect("create shared directory");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755))
            .expect("make shared directory broadly accessible");
        symlink(&target, &link).expect("link data directory");
        let paths = Paths::resolve_with(
            Platform::Linux,
            Some(&link),
            Some(Path::new("/home/tester")),
            None,
            None,
            None,
            false,
        )
        .expect("resolve symlinked data directory");

        let error = paths
            .create_directories()
            .expect_err("broadly accessible symlink target must fail closed");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(
            fs::metadata(target)
                .expect("read shared directory metadata")
                .permissions()
                .mode()
                & 0o777,
            0o755,
            "do not change permissions on an arbitrary symlink target"
        );
    }

    #[cfg(unix)]
    #[test]
    fn config_paths_follow_platform_conventions_and_xdg() {
        let home = Path::new("/home/tester");
        assert_eq!(
            config_directory(Platform::MacOs, Some(home), None, false),
            Some(home.join("Library/Application Support/Elaris"))
        );
        assert_eq!(
            config_directory(Platform::Linux, Some(home), None, false),
            Some(home.join(".config/elaris"))
        );
        assert_eq!(
            config_directory(
                Platform::Linux,
                Some(home),
                Some(Path::new("/mnt/user-config")),
                false
            ),
            Some(PathBuf::from("/mnt/user-config/elaris"))
        );
        let paths = Paths::resolve_with(
            Platform::Linux,
            None,
            Some(home),
            None,
            Some(Path::new("/mnt/user-config")),
            None,
            false,
        )
        .expect("resolve Linux paths");
        assert_eq!(
            paths.config_file,
            PathBuf::from("/mnt/user-config/elaris/config.toml")
        );
    }

    #[cfg(unix)]
    #[test]
    fn parses_xdg_download_directory_without_evaluating_shell_content() {
        let home = Path::new("/home/tester");
        assert_eq!(
            parse_xdg_download_directory(
                "XDG_DOWNLOAD_DIR=\"$HOME/Shared Downloads\" # user choice",
                home
            ),
            Some(home.join("Shared Downloads"))
        );
        assert_eq!(
            parse_xdg_download_directory("XDG_DOWNLOAD_DIR=\"/mnt/files\"", home),
            Some(PathBuf::from("/mnt/files"))
        );
        assert_eq!(
            parse_xdg_download_directory("XDG_DOWNLOAD_DIR=\"$(touch /tmp/pwned)\"", home),
            None
        );
    }

    #[test]
    fn data_directory_override_is_exact_and_sets_the_default_profile() {
        let temp = TempDir::new();
        let data_dir = temp.0.join("isolated-data");
        let paths = Paths::resolve_with(
            Platform::MacOs,
            Some(&data_dir),
            Some(Path::new("/Users/tester")),
            None,
            None,
            None,
            true,
        )
        .expect("resolve explicit data directory");

        assert_eq!(paths.application_dir, data_dir);
        assert_eq!(paths.profile_dir, paths.application_dir.join("profile"));
        assert_eq!(
            paths.history_file,
            paths.application_dir.join("history.sqlite")
        );
        assert_eq!(
            paths.session_file,
            paths.application_dir.join("session.json")
        );
        assert_eq!(paths.config_file, paths.application_dir.join("config.toml"));
        assert!(!paths.application_dir.exists());
    }

    #[test]
    fn data_directory_override_keeps_the_ladybird_profile_override() {
        let temp = TempDir::new();
        let data_dir = temp.0.join("isolated-data");
        let explicit_profile = temp.0.join("ladybird-profile");
        let paths = Paths::resolve_with(
            Platform::Linux,
            Some(&data_dir),
            Some(Path::new("/home/tester")),
            Some(Path::new("/xdg-data")),
            None,
            Some(&explicit_profile),
            true,
        )
        .expect("resolve explicit paths");

        assert_eq!(paths.application_dir, data_dir);
        assert_eq!(paths.profile_dir, explicit_profile);
        assert!(!paths.application_dir.exists());
        assert!(!paths.profile_dir.exists());
    }

    #[test]
    fn relative_data_directory_overrides_are_rejected() {
        let error = Paths::resolve_with(
            Platform::Linux,
            Some(Path::new("relative-data")),
            Some(Path::new("/home/tester")),
            None,
            None,
            None,
            true,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn explicit_ladybird_profile_directory_is_preserved() {
        let application = Path::new("/home/tester/.local/share/elaris/development");
        let explicit = Path::new("/tmp/elaris-profile-override");
        assert_eq!(profile_directory(application, Some(explicit)), explicit);
        assert_eq!(
            profile_directory(application, None),
            application.join("profile")
        );
    }
}
