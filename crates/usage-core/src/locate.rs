//! 설치된 CLI를 찾는다.
//!
//! macOS의 Finder나 Windows 시작 메뉴로 연 앱은 셸의 `PATH`를 물려받지 않으므로
//! 흔한 설치 위치를 직접 살핀다.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) struct Locator {
    dirs: Vec<PathBuf>,
    bundled: Vec<Bundled>,
}

/// 데스크톱 앱에 들어 있는 CLI의 이름, 기준 폴더, 그 아래의 패턴.
type Bundled = (&'static str, PathBuf, &'static str);

impl Locator {
    pub fn from_env() -> Self {
        let mut dirs: Vec<PathBuf> = env::var_os("PATH")
            .map(|path| env::split_paths(&path).collect())
            .unwrap_or_default();
        dirs.extend(well_known_dirs());
        Self {
            dirs,
            bundled: bundled(),
        }
    }

    #[cfg(test)]
    pub fn only(dir: &Path) -> Self {
        Self {
            dirs: vec![dir.to_owned(), "/bin".into(), "/usr/bin".into()],
            bundled: Vec::new(),
        }
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        let names = file_names(name);
        self.dirs
            .iter()
            .filter(|dir| !is_store_alias_dir(dir))
            .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
            .find(|path| is_executable(path))
            .or_else(|| self.find_bundled(name))
    }

    /// 앱이 업데이트되면 폴더 이름이 바뀌므로 찾을 때마다 다시 살피고, 가장 새것을 고른다.
    fn find_bundled(&self, name: &str) -> Option<PathBuf> {
        self.bundled
            .iter()
            .filter(|(bundled, ..)| *bundled == name)
            .flat_map(|(_, root, pattern)| expand(root, pattern))
            .filter(|path| is_executable(path))
            .max_by_key(|path| path.metadata().and_then(|file| file.modified()).ok())
    }

    /// 자식 프로세스에 줄 `PATH`. npm으로 설치한 CLI는 스크립트라서 `node`도 찾을 수 있어야 한다.
    pub fn search_path(&self, program: &Path) -> OsString {
        let dirs = program.parent().map(Path::to_owned).into_iter();
        env::join_paths(dirs.chain(self.dirs.iter().cloned())).unwrap_or_default()
    }
}

/// Claude 데스크톱 앱은 `WindowsApps`에 `Claude.exe`라는 별칭을 만들기도 한다. 실행하면 CLI가 아니라 앱 창이 열린다.
fn is_store_alias_dir(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("WindowsApps"))
}

#[cfg(windows)]
fn file_names(name: &str) -> Vec<String> {
    // npm은 실행 파일 대신 .cmd 래퍼를 만든다.
    vec![format!("{name}.exe"), format!("{name}.cmd")]
}

#[cfg(not(windows))]
fn file_names(name: &str) -> Vec<String> {
    vec![name.to_owned()]
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// 데스크톱 앱만 쓰는 사람은 따로 설치하지 않고도 볼 수 있게 한다.
/// 공식 문서에 없는 위치라 언제든 바뀔 수 있다. 근거는 `docs/providers.md`에 있다.
fn bundled() -> Vec<Bundled> {
    let config = dirs::config_dir().unwrap_or_default();
    let local = dirs::data_local_dir().unwrap_or_default();
    if cfg!(windows) {
        let store = "Packages/Claude_*/LocalCache/Roaming/Claude/claude-code/*/claude.exe";
        vec![
            ("claude", config, "Claude/claude-code/*/claude.exe"),
            ("claude", local.clone(), store),
            ("codex", local.clone(), "OpenAI/Codex/bin/codex.exe"),
            ("codex", local, "OpenAI/Codex/bin/*/codex.exe"),
        ]
    } else if cfg!(target_os = "macos") {
        let claude = [
            "Claude/claude-code/*/claude.app/Contents/MacOS/claude",
            "Claude/claude-code/*/*/claude.app/Contents/MacOS/claude",
        ];
        let codex = [
            "ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
            "ChatGPT.app/Contents/Resources/codex",
            "Codex.app/Contents/Resources/codex",
        ];
        let claude = claude.map(|pattern| ("claude", config.clone(), pattern));
        let codex = codex.map(|pattern| ("codex", "/Applications".into(), pattern));
        claude.into_iter().chain(codex).collect()
    } else {
        Vec::new()
    }
}

/// 패턴의 각 단계는 이름 그대로이거나, `*`로 끝나는 이름의 앞부분이다.
fn expand(root: &Path, pattern: &str) -> Vec<PathBuf> {
    pattern
        .split('/')
        .fold(vec![root.to_owned()], |paths, part| {
            let Some(prefix) = part.strip_suffix('*') else {
                return paths.into_iter().map(|path| path.join(part)).collect();
            };
            paths
                .into_iter()
                .filter_map(|path| fs::read_dir(path).ok())
                .flat_map(|entries| entries.flatten())
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
                .map(|entry| entry.path())
                .collect()
        })
}

fn well_known_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = dirs::home_dir() {
        dirs.extend(
            [
                ".local/bin",
                ".claude/local",
                ".npm-global/bin",
                ".volta/bin",
                ".bun/bin",
            ]
            .map(|dir| home.join(dir)),
        );
        dirs.extend(nvm_dirs(&home.join(".nvm/versions/node")));
    }
    if cfg!(windows) {
        dirs.extend(dirs::config_dir().map(|roaming| roaming.join("npm")));
        if let Some(local) = dirs::data_local_dir() {
            // 앞의 둘은 Codex와 Antigravity의 공식 설치 스크립트가, 마지막은 WinGet이 쓰는 폴더다.
            dirs.extend(
                [
                    "Programs/OpenAI/Codex/bin",
                    "agy/bin",
                    "Microsoft/WinGet/Links",
                ]
                .map(|dir| local.join(dir)),
            );
        }
    } else {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    dirs
}

/// 최신 Node 버전에 설치된 CLI를 먼저 찾는다.
fn nvm_dirs(root: &Path) -> Vec<PathBuf> {
    let version = |path: &PathBuf| -> Vec<u32> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.trim_start_matches('v')
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    };
    let mut versions: Vec<PathBuf> = fs::read_dir(root)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    versions.sort_by_key(|path| std::cmp::Reverse(version(path)));
    versions.into_iter().map(|path| path.join("bin")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn desktop_app_alias_is_not_the_cli() {
        let root = tempfile::tempdir().unwrap();
        let program = &file_names("claude")[0];
        let dirs = ["WindowsApps", "bin"].map(|dir| root.path().join(dir));
        for dir in &dirs {
            install(&dir.join(program));
        }
        let expected = dirs[1].join(program);
        let locator = Locator {
            dirs: dirs.into(),
            bundled: Vec::new(),
        };
        assert_eq!(locator.find("claude"), Some(expected));
    }

    #[test]
    fn bundled_cli_is_the_last_resort_and_the_newest_wins() {
        use std::time::{Duration, SystemTime};
        let root = tempfile::tempdir().unwrap();
        let paths = ["Claude_x/2.1.9", "Claude_x/2.1.10", "Other/9.0.0"].map(|version| {
            root.path()
                .join("Packages")
                .join(version)
                .join("claude.exe")
        });
        for (path, age) in paths.iter().zip([60, 30, 0]) {
            install(path);
            let file = fs::File::options().write(true).open(path).unwrap();
            let modified = SystemTime::now() - Duration::from_secs(age);
            file.set_modified(modified).unwrap();
        }
        let bin = root.path().join("bin");
        let pattern = "Packages/Claude_*/*/claude.exe";
        let locator = Locator {
            dirs: vec![bin.clone()],
            bundled: vec![("claude", root.path().into(), pattern)],
        };
        let [old, new, _] = paths;
        assert_eq!(locator.find("claude"), Some(new.clone()));
        assert_eq!(locator.find("codex"), None);
        fs::remove_file(new).unwrap();
        assert_eq!(locator.find("claude"), Some(old));
        let installed = bin.join(&file_names("claude")[0]);
        install(&installed);
        assert_eq!(locator.find("claude"), Some(installed));
    }

    #[test]
    fn newest_node_version_comes_first() {
        let root = tempfile::tempdir().unwrap();
        for version in ["v9.1.0", "v24.2.0", "v24.10.0"] {
            fs::create_dir(root.path().join(version)).unwrap();
        }
        let found = nvm_dirs(root.path());
        let expected = ["v24.10.0", "v24.2.0", "v9.1.0"].map(|v| root.path().join(v).join("bin"));
        assert_eq!(found, expected);
    }
}
