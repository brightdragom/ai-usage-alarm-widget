//! 설치된 CLI를 찾는다.
//!
//! macOS의 Finder나 Windows 시작 메뉴로 연 앱은 셸의 `PATH`를 물려받지 않으므로
//! 흔한 설치 위치를 직접 살핀다.

use std::collections::HashSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::process::{Cleanup, Process};

#[derive(Clone)]
pub(crate) struct Locator {
    dirs: Vec<PathBuf>,
    bundled: Vec<Bundled>,
    /// 실행되는 것을 확인한 스토어 앱의 CLI.
    runnable: Arc<Mutex<Option<PathBuf>>>,
}

/// 데스크톱 앱에 들어 있는 CLI의 이름, 기준 폴더, 그 아래의 패턴.
type Bundled = (&'static str, PathBuf, &'static str);

/// 스토어용 ChatGPT 앱. 이름은 Codex지만 ChatGPT 데스크톱 앱이 이 패키지다.
const CHATGPT_PACKAGE: &str = "OpenAI.Codex_2p2nqsd0c76g0";
const CHATGPT_CODEX: &str = "app/resources/codex.exe";
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

impl Locator {
    pub fn from_env() -> Self {
        let mut dirs: Vec<PathBuf> = env::var_os("PATH")
            .map(|path| env::split_paths(&path).collect())
            .unwrap_or_default();
        dirs.extend(well_known_dirs());
        Self {
            dirs,
            bundled: bundled(),
            runnable: Arc::default(),
        }
    }

    #[cfg(test)]
    pub fn only(dir: &Path) -> Self {
        Self::with_dirs(&[dir])
    }

    #[cfg(test)]
    pub fn with_dirs(dirs: &[&Path]) -> Self {
        let system = ["/bin", "/usr/bin"].map(PathBuf::from);
        Self {
            dirs: dirs
                .iter()
                .map(|&dir| dir.to_owned())
                .chain(system)
                .collect(),
            bundled: Vec::new(),
            runnable: Arc::default(),
        }
    }

    /// 앞의 것이 너무 오래된 버전이면 다음 것을 쓸 수 있게 찾은 순서대로 내놓는다. 뒤의 것은 필요할 때만 찾는다.
    pub fn candidates<'a>(&'a self, name: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
        let names = file_names(name);
        let installed = self
            .dirs
            .iter()
            .filter(|dir| !is_store_alias_dir(dir))
            .flat_map(move |dir| names.iter().map(|name| dir.join(name)).collect::<Vec<_>>())
            .filter(|path| is_executable(path));
        let bundled = iter::once_with(|| self.find_bundled(name)).flatten();
        let in_store_app = iter::once_with(|| self.find_in_store_app(name)).flatten();
        // `PATH`에는 같은 폴더가 여러 번 있거나 같은 파일을 가리키는 링크가 있을 수 있다.
        let mut seen = HashSet::new();
        installed
            .chain(bundled)
            .chain(in_store_app)
            .filter(move |path| {
                seen.insert(fs::canonicalize(path).unwrap_or_else(|_| path.clone()))
            })
    }

    /// 앱이 업데이트되면 폴더 이름이 바뀌므로 찾을 때마다 다시 살핀다. 새것이 앞에 온다.
    fn find_bundled(&self, name: &str) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = self
            .bundled
            .iter()
            .filter(|(bundled, ..)| *bundled == name)
            .flat_map(|(_, root, pattern)| expand(root, pattern))
            .filter(|path| is_executable(path))
            .collect();
        let modified = |path: &PathBuf| path.metadata().and_then(|file| file.modified()).ok();
        found.sort_by_key(|path| std::cmp::Reverse(modified(path)));
        found
    }

    fn find_in_store_app(&self, name: &str) -> Option<PathBuf> {
        if name != "codex" {
            return None;
        }
        let program = store_app_dir(CHATGPT_PACKAGE)?.join(CHATGPT_CODEX);
        self.runs(&program).then_some(program)
    }

    /// 스토어 앱의 폴더는 PC에 따라 다른 앱의 실행을 막는다. 실패는 기억하지 않아 다음에 다시 확인한다.
    fn runs(&self, program: &Path) -> bool {
        let Ok(mut runnable) = self.runnable.lock() else {
            return false;
        };
        if runnable.as_deref() == Some(program) {
            return true;
        }
        let runs = Process::spawn(
            program,
            &self.search_path(program),
            &env::temp_dir(),
            VERSION_TIMEOUT,
            Cleanup::Descendants,
            |command| {
                command.arg("--version");
            },
        )
        .and_then(|mut process| {
            process.close_input();
            process.wait(&AtomicBool::new(false))
        })
        .unwrap_or(false);
        if runs {
            *runnable = Some(program.to_owned());
        }
        runs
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
        windows_bundled(&config, &local)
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

/// Claude 앱은 2026년 10월에 데이터 폴더를 `Claude-Data`로 옮겼다. 그 전 버전의 위치도 함께 찾는다.
fn windows_bundled(config: &Path, local: &Path) -> Vec<Bundled> {
    let claude = [
        (local, "Claude-Data/claude_*/claude-code/*/*/claude.exe"),
        (local, "Claude-Data/claude_*/claude-code/*/claude.exe"),
        (
            local,
            "Packages/Claude_*/LocalCache/Roaming/Claude/claude-code/*/*/claude.exe",
        ),
        (
            local,
            "Packages/Claude_*/LocalCache/Roaming/Claude/claude-code/*/claude.exe",
        ),
        (config, "Claude/claude-code/*/*/claude.exe"),
        (config, "Claude/claude-code/*/claude.exe"),
    ];
    let codex = [
        (local, "OpenAI/Codex/bin/codex.exe"),
        (local, "OpenAI/Codex/bin/*/codex.exe"),
    ];
    let claude = claude.map(|(root, pattern)| ("claude", root.to_owned(), pattern));
    let codex = codex.map(|(root, pattern)| ("codex", root.to_owned(), pattern));
    claude.into_iter().chain(codex).collect()
}

/// 스토어 앱이 설치된 폴더. 상위 폴더는 관리자도 목록을 볼 수 없어 Windows에 묻는다.
#[cfg(windows)]
fn store_app_dir(family: &str) -> Option<PathBuf> {
    use windows::Management::Deployment::PackageManager;
    use windows::core::HSTRING;
    // 빈 문자열은 지금 사용자를 뜻한다. 다른 사용자의 앱은 관리자만 볼 수 있다.
    let packages = PackageManager::new()
        .ok()?
        .FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))
        .ok()?;
    let path = packages.into_iter().next()?.InstalledPath().ok()?;
    Some(PathBuf::from(path.to_os_string()))
}

#[cfg(not(windows))]
fn store_app_dir(_family: &str) -> Option<PathBuf> {
    None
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
            // 앞은 Codex의 공식 설치 스크립트가, 뒤는 WinGet이 쓰는 폴더다.
            dirs.extend(
                ["Programs/OpenAI/Codex/bin", "Microsoft/WinGet/Links"].map(|dir| local.join(dir)),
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
            runnable: Arc::default(),
        };
        let found: Vec<_> = locator.candidates("claude").collect();
        assert_eq!(found, [expected]);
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
            runnable: Arc::default(),
        };
        let find = |name| locator.candidates(name).collect::<Vec<_>>();
        let [old, new, _] = paths;
        assert_eq!(find("claude"), [new.clone(), old.clone()]);
        assert_eq!(find("codex"), Vec::<PathBuf>::new());
        let installed = bin.join(&file_names("claude")[0]);
        install(&installed);
        assert_eq!(find("claude"), [installed, new, old]);
    }

    #[cfg(unix)]
    #[test]
    fn the_same_program_is_offered_once() {
        let root = tempfile::tempdir().unwrap();
        let [first, second] = ["a", "b"].map(|dir| root.path().join(dir));
        install(&first.join("codex"));
        fs::create_dir(&second).unwrap();
        std::os::unix::fs::symlink(first.join("codex"), second.join("codex")).unwrap();
        let locator = Locator {
            dirs: vec![first.clone(), first.clone(), second],
            bundled: Vec::new(),
            runnable: Arc::default(),
        };
        let found: Vec<_> = locator.candidates("codex").collect();
        assert_eq!(found, [first.join("codex")]);
    }

    /// 경로는 사용자들이 이슈에 남긴 실제 위치다. 근거는 `docs/providers.md`에 있다.
    #[test]
    fn finds_the_cli_inside_windows_desktop_apps() {
        for (name, path) in [
            (
                "claude",
                "Local/Claude-Data/claude_pzs8sxrjxfjjc/claude-code/2.1.308/0a1b2c/claude.exe",
            ),
            (
                "claude",
                "Local/Packages/Claude_pzs8sxrjxfjjc/LocalCache/Roaming/Claude/claude-code/2.1.295/0a1b2c/claude.exe",
            ),
            ("claude", "Roaming/Claude/claude-code/2.1.142/claude.exe"),
            ("codex", "Local/OpenAI/Codex/bin/d0097be4feba73d0/codex.exe"),
        ] {
            let root = tempfile::tempdir().unwrap();
            let program = root.path().join(path);
            install(&program);
            let locator = Locator {
                dirs: Vec::new(),
                bundled: windows_bundled(&root.path().join("Roaming"), &root.path().join("Local")),
                runnable: Arc::default(),
            };
            assert_eq!(locator.candidates(name).next(), Some(program), "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn store_app_cli_is_used_only_if_it_runs() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locator = Locator::only(dir.path());
        let program = dir.path().join("codex");
        assert!(!locator.runs(&program));
        let write = |script: &str, mode| {
            // 쓰는 중인 파일은 실행할 수 없으므로 셸이 만들게 한다.
            let script = format!("printf '#!/bin/sh\\n{script}\\n' > \"$0\"");
            let mut shell = std::process::Command::new("/bin/sh");
            assert!(
                shell
                    .args(["-c", &script])
                    .arg(&program)
                    .status()
                    .unwrap()
                    .success()
            );
            fs::set_permissions(&program, fs::Permissions::from_mode(mode)).unwrap();
        };
        write("exit 0", 0o644);
        assert!(!locator.runs(&program));
        write("exit 1", 0o755);
        assert!(!locator.runs(&program));
        write("exit 0", 0o755);
        assert!(locator.runs(&program));
        // 확인한 뒤에는 다시 실행하지 않는다.
        write("exit 1", 0o755);
        assert!(locator.runs(&program));
    }

    /// Windows에 항상 들어 있는 앱으로, 위치를 물어보는 방법이 통하는지 본다.
    #[cfg(windows)]
    #[test]
    fn windows_tells_where_a_store_app_is() {
        let dir = store_app_dir("Microsoft.Windows.ShellExperienceHost_cw5n1h2txyewy").unwrap();
        assert!(dir.join("AppxManifest.xml").is_file(), "{dir:?}");
        assert_eq!(store_app_dir("No.Such.App_cw5n1h2txyewy"), None);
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
