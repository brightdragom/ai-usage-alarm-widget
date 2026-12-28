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
}

impl Locator {
    pub fn from_env() -> Self {
        let mut dirs: Vec<PathBuf> = env::var_os("PATH")
            .map(|path| env::split_paths(&path).collect())
            .unwrap_or_default();
        dirs.extend(well_known_dirs());
        Self { dirs }
    }

    #[cfg(test)]
    pub fn only(dir: &Path) -> Self {
        Self {
            dirs: vec![dir.to_owned(), "/bin".into(), "/usr/bin".into()],
        }
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        let names = file_names(name);
        self.dirs
            .iter()
            .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
            .find(|path| is_executable(path))
    }

    /// 자식 프로세스에 줄 `PATH`. npm으로 설치한 CLI는 스크립트라서 `node`도 찾을 수 있어야 한다.
    pub fn search_path(&self, program: &Path) -> OsString {
        let dirs = program.parent().map(Path::to_owned).into_iter();
        env::join_paths(dirs.chain(self.dirs.iter().cloned())).unwrap_or_default()
    }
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
        dirs.extend(dirs::data_local_dir().map(|local| local.join("Programs")));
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
