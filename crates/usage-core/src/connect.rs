//! 터미널을 열지 않고 도구를 설치하고 로그인하게 한다.
//!
//! 설치는 각 회사의 공식 설치 스크립트가, 로그인은 공식 CLI가 브라우저를 열어 직접 처리한다.
//! 이 앱은 계정 정보를 받지 않는다. 출력에 이메일이나 로그인 주소가 섞여 나올 수 있어 읽지도 남기지도 않는다.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;

use crate::collect::{Config, collect_with_program};
use crate::process::{Cleanup, ProcessError};
use crate::provider::Provider;
use crate::snapshot::Reason;

/// 느린 회선에서 수백 MB를 내려받거나, 비밀번호를 찾아 로그인하는 시간까지 넉넉히 기다린다.
const TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectStep {
    Checking,
    Installing,
    SigningIn,
}

/// 사용자에게 그대로 보여줄 수 있는 실패 이유.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectError {
    Busy,
    WrongPath,
    OldPath,
    Install,
    StillOutdated,
    SignIn,
    TimedOut,
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Busy => "이미 연결하는 중입니다",
            Self::WrongPath => {
                "직접 지정한 경로에 실행 파일이 없습니다. 경로를 지우고 다시 시도하세요"
            }
            Self::OldPath => {
                "직접 지정한 실행 파일이 오래된 버전입니다. 경로를 지우고 다시 시도하세요"
            }
            Self::Install => "설치하지 못했습니다. 인터넷 연결을 확인하고 다시 시도하세요",
            Self::StillOutdated => {
                "업데이트했지만 사용량을 읽지 못했습니다. 위젯을 새 버전으로 바꿔 보세요"
            }
            Self::SignIn => "로그인을 마치지 못했습니다. 다시 시도하세요",
            Self::TimedOut => "너무 오래 걸려 멈췄습니다. 다시 시도하세요",
        })
    }
}

impl std::error::Error for ConnectError {}

/// 없거나 너무 오래됐으면 설치하고, 로그인하지 않았으면 로그인하게 한다. 사용자가 취소해도 `Ok`다.
pub(crate) fn connect(
    config: &Config,
    provider: Provider,
    cancelled: &AtomicBool,
    on_step: impl Fn(ConnectStep),
) -> Result<(), ConnectError> {
    on_step(ConnectStep::Checking);
    let mut found = collect_with_program(config, provider);
    if let Some(reason) = found.1.reason.filter(|reason| reason.needs_install()) {
        // 새로 설치해도 지정한 파일은 바뀌지 않는다.
        if config.chosen_program(provider).is_some() {
            return Err(match reason {
                Reason::CliOutdated => ConnectError::OldPath,
                _ => ConnectError::WrongPath,
            });
        }
        on_step(ConnectStep::Installing);
        if !install(config, provider, cancelled)? {
            return Ok(());
        }
        on_step(ConnectStep::Checking);
        found = collect_with_program(config, provider);
    }
    let (program, snapshot) = found;
    match (snapshot.reason, program) {
        (Some(Reason::NotSignedIn), Some(program)) => {
            on_step(ConnectStep::SigningIn);
            sign_in(config, provider, &program, cancelled)
        }
        (Some(Reason::NotInstalled), _) => Err(ConnectError::Install),
        (Some(Reason::CliOutdated), _) => Err(ConnectError::StillOutdated),
        _ => Ok(()),
    }
}

/// 확장자를 뺀 공식 설치 스크립트의 주소. 2026-12-28에 각 도구의 문서에서 확인했다.
fn installer(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::ClaudeCode => Some("https://claude.ai/install"),
        Provider::Codex => Some("https://chatgpt.com/codex/install"),
        Provider::OpenAiApi | Provider::ClaudeApi => None,
    }
}

#[cfg(windows)]
fn shell(url: &str) -> (PathBuf, Vec<String>) {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let program = Path::new(&windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let script = format!("$ProgressPreference = 'SilentlyContinue'; irm {url}.ps1 | iex");
    let args = [
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &script,
    ];
    (program, args.map(str::to_owned).to_vec())
}

#[cfg(not(windows))]
fn shell(url: &str) -> (PathBuf, Vec<String>) {
    let script = format!("curl -fsSL {url}.sh | bash");
    let args = ["-o", "pipefail", "-c", &script];
    ("/bin/bash".into(), args.map(str::to_owned).to_vec())
}

/// 취소했으면 `false`.
fn install(
    config: &Config,
    provider: Provider,
    cancelled: &AtomicBool,
) -> Result<bool, ConnectError> {
    let url = config.installer_url.as_deref().or(installer(provider));
    let (program, args) = shell(url.ok_or(ConnectError::Install)?);
    let mut process = config
        .spawn_for(&program, TIMEOUT, Cleanup::Descendants, |command| {
            command
                .args(args)
                // Codex 설치 스크립트가 질문 없이 진행하게 한다.
                .env("CODEX_NON_INTERACTIVE", "1")
                // PowerShell 7에서 시작된 앱이 물려주면 Windows PowerShell이 기본 모듈을 찾지 못한다.
                .env_remove("PSModulePath");
        })
        .map_err(|_| ConnectError::Install)?;
    process.close_input();
    match process.wait(cancelled) {
        Ok(true) => Ok(true),
        Err(ProcessError::Cancelled) => Ok(false),
        Err(ProcessError::TimedOut) => Err(ConnectError::TimedOut),
        Ok(false) | Err(_) => Err(ConnectError::Install),
    }
}

fn sign_in(
    config: &Config,
    provider: Provider,
    program: &Path,
    cancelled: &AtomicBool,
) -> Result<(), ConnectError> {
    let args: &[&str] = match provider {
        Provider::ClaudeCode => &["auth", "login"],
        Provider::Codex => &["login"],
        Provider::OpenAiApi | Provider::ClaudeApi => return Err(ConnectError::SignIn),
    };
    if cancelled.load(Ordering::Relaxed) {
        return Ok(());
    }
    // 입력은 닫지 않는다. 붙여 넣는 코드도 함께 기다리는 CLI는 입력이 닫히면 취소한 것으로 볼 수 있다.
    let process = config
        .spawn_for(program, TIMEOUT, Cleanup::ProgramOnly, |command| {
            command
                .args(args)
                .env_remove("ANTHROPIC_API_KEY")
                .env_remove("ANTHROPIC_AUTH_TOKEN");
        })
        .map_err(|_| ConnectError::SignIn)?;
    match process.wait(cancelled) {
        Ok(true) | Err(ProcessError::Cancelled) => Ok(()),
        Err(ProcessError::TimedOut) => Err(ConnectError::TimedOut),
        Ok(false) | Err(_) => Err(ConnectError::SignIn),
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use crate::collect::collect;
    use crate::locate::Locator;
    use std::cell::RefCell;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    const SIGNED_OUT: &str = r#"echo '{"loggedIn":false}'; exit 1"#;

    struct Bench {
        dir: tempfile::TempDir,
        config: Config,
        steps: RefCell<Vec<ConnectStep>>,
    }

    impl Bench {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut config = Config::from_env().unwrap();
            config.data_dir = dir.path().join("data");
            config.locator = Locator::only(dir.path());
            config.installer_url = Some(format!("file://{}/install", dir.path().display()));
            Self {
                dir,
                config,
                steps: RefCell::default(),
            }
        }

        /// 임시 폴더에서 실행되는 스크립트를 만든다.
        fn script(&self, name: &str, body: &str) {
            let path = self.dir.path().join(name);
            let script = format!("#!/bin/sh\ncd '{}'\n{body}\n", self.dir.path().display());
            fs::write(&path, script).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }

        fn has(&self, name: &str) -> bool {
            self.dir.path().join(name).exists()
        }

        fn connect(&self, cancelled: &AtomicBool) -> Result<(), ConnectError> {
            self.steps.borrow_mut().clear();
            connect(&self.config, Provider::ClaudeCode, cancelled, |step| {
                self.steps.borrow_mut().push(step);
            })
        }
    }

    #[test]
    fn installs_then_signs_in_without_closing_the_browser() {
        use ConnectStep::{Checking, Installing, SigningIn};
        let bench = Bench::new();
        bench.script(
            "install.sh",
            r#"[ "$CODEX_NON_INTERACTIVE" = 1 ] && mv download claude"#,
        );
        // 로그인 명령은 브라우저를 열고, 코드 입력도 함께 기다리다가, 로그인이 끝나면 종료한다.
        bench.script(
            "download",
            &format!(
                r#"[ "$2" = login ] || {{ [ -e signed-in ] && exit 0; {SIGNED_OUT}; }}
                   (sleep 1; touch browser-still-open) >/dev/null 2>&1 &
                   exec 3<&0; (read -r code <&3 || touch input-closed) &
                   sleep 0.3; [ -e input-closed ] || touch signed-in"#
            ),
        );
        let go = AtomicBool::new(false);
        assert_eq!(bench.connect(&go), Ok(()));
        let steps = [Checking, Installing, Checking, SigningIn];
        assert_eq!(*bench.steps.borrow(), steps);
        assert!(bench.has("signed-in"));
        std::thread::sleep(Duration::from_millis(1200));
        assert!(bench.has("browser-still-open"));

        assert_eq!(bench.connect(&go), Ok(()));
        assert_eq!(*bench.steps.borrow(), [Checking]);
    }

    #[test]
    fn updates_an_outdated_tool() {
        use ConnectStep::{Checking, Installing};
        const OUTDATED: &str = r#"echo "error: unknown command 'auth'" >&2; exit 1"#;
        let mut bench = Bench::new();
        let go = AtomicBool::new(false);
        bench.script("claude", OUTDATED);
        bench.script("install.sh", "exit 0");
        assert_eq!(bench.connect(&go), Err(ConnectError::StillOutdated));

        // npm으로 설치한 예전 것은 그대로 남고, 새것은 뒤에 찾는 폴더에 생긴다.
        fs::create_dir(bench.dir.path().join("new")).unwrap();
        bench.script("download", "exit 0");
        bench.script("install.sh", "mv download new/claude");
        let new = bench.dir.path().join("new");
        bench.config.locator = Locator::with_dirs(&[bench.dir.path(), &new]);
        assert_eq!(bench.connect(&go), Ok(()));
        assert_eq!(*bench.steps.borrow(), [Checking, Installing, Checking]);
        assert!(bench.has("claude") && bench.has("new/claude"));

        let old = bench.dir.path().join("claude");
        bench.config.programs = vec![(Provider::ClaudeCode, old)];
        assert_eq!(bench.connect(&go), Err(ConnectError::OldPath));
        assert_eq!(
            *bench.steps.borrow(),
            [Checking],
            "지정한 파일은 설치로 바뀌지 않음"
        );
    }

    #[test]
    fn failures_say_what_to_do() {
        let mut bench = Bench::new();
        let go = AtomicBool::new(false);
        assert_eq!(bench.connect(&go), Err(ConnectError::Install), "내려받기");
        bench.script("install.sh", "exit 1");
        assert_eq!(bench.connect(&go), Err(ConnectError::Install), "설치");
        bench.script("install.sh", "exit 0");
        assert_eq!(bench.connect(&go), Err(ConnectError::Install), "못 찾음");

        bench.config.programs = vec![(Provider::ClaudeCode, "/nowhere/claude".into())];
        assert_eq!(bench.connect(&go), Err(ConnectError::WrongPath));
        bench.config.programs.clear();
        bench.script("claude", SIGNED_OUT);
        assert_eq!(bench.connect(&go), Err(ConnectError::SignIn));
    }

    #[test]
    fn cancelling_stops_the_sign_in() {
        let bench = Bench::new();
        bench.script(
            "claude",
            &format!(r#"[ "$2" = login ] && {{ echo $$ > pid; exec sleep 30; }}; {SIGNED_OUT}"#),
        );
        let cancelled = AtomicBool::new(false);
        let path = bench.dir.path().join("pid");
        let started = || fs::read_to_string(&path).is_ok_and(|pid| pid.ends_with('\n'));
        let cancelled_at = std::thread::scope(|scope| {
            // 로그인 명령이 시작된 뒤에 취소한다. macOS는 새 스크립트를 처음 실행할 때 검사하느라 늦게 시작한다.
            let cancel = scope.spawn(|| {
                let waiting = Instant::now();
                while !started() && waiting.elapsed() < Duration::from_secs(20) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                cancelled.store(true, Ordering::Relaxed);
                Instant::now()
            });
            assert_eq!(bench.connect(&cancelled), Ok(()));
            cancel.join().unwrap()
        });
        assert!(cancelled_at.elapsed() < Duration::from_secs(5));
        assert!(started(), "로그인 명령이 시작되지 않음");
        let pid = fs::read_to_string(&path).unwrap();
        let alive = std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(std::process::Stdio::null())
            .status();
        assert!(!alive.unwrap().success(), "로그인 명령이 남아 있음");
    }

    /// 실제 설치 스크립트를 내려받아 실행한다. 진짜 홈 폴더를 건드리지 않도록 임시 `HOME`에서만 돌린다.
    /// `WIDGET_TEST_HOME=폴더 HOME=폴더 cargo test -p usage-core --lib official_installers -- --ignored`
    #[test]
    #[ignore = "수백 MB를 내려받아 HOME에 설치한다"]
    fn official_installers_put_the_tools_where_we_look() {
        let home = dirs::home_dir().unwrap();
        let expected = std::env::var_os("WIDGET_TEST_HOME").map(PathBuf::from);
        assert_eq!(Some(&home), expected.as_ref(), "임시 HOME이 아님");
        let mut config = Config::from_env().unwrap();
        config.data_dir = home.join("data");
        for provider in Provider::TOOLS {
            let (program, _) = collect_with_program(&config, provider);
            assert_eq!(program, None, "이미 설치되어 있음");
            let installed = install(&config, provider, &AtomicBool::new(false));
            assert_eq!(installed, Ok(true), "{provider:?}");
            let reason = collect(&config, provider).reason;
            assert_eq!(reason, Some(Reason::NotSignedIn), "{provider:?}");
        }
    }
}
