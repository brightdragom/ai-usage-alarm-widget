//! 설치된 CLI를 실행해 현재 사용량을 가져온다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, fs, io, iter};

use crate::api;
use crate::locate::Locator;
use crate::log;
use crate::process::{Cleanup, Output, Process, ProcessError};
use crate::provider::{Provider, claude_code, codex};
use crate::secret::{self, ApiKey};
use crate::settings::Settings;
use crate::snapshot::{Reason, Source, UsageSnapshot};

/// `src-tauri/tauri.conf.json`의 identifier와 같아야 한다.
const APP_ID: &str = "dev.ai-usage-widget.desktop";
const DATA_DIR_ENV: &str = "AI_USAGE_WIDGET_DATA_DIR";
/// 앱 시험에서 휴대폰 알림을 외부로 보내지 않고 받아 보기 위한 주소.
const PHONE_BASE_ENV: &str = "AI_USAGE_WIDGET_PHONE_URL";
const CLIENT_NAME: &str = "ai-usage-widget";

/// 스냅샷과 이력을 두는 폴더. 앱과 `usage-bridge`가 함께 쓴다.
pub fn data_dir() -> Option<PathBuf> {
    env::var_os(DATA_DIR_ENV)
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|dir| dir.join(APP_ID)))
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs().cast_signed())
}

#[derive(Clone)]
pub struct Config {
    /// 사용자가 지정한 실행 파일. 없으면 자동으로 찾는다.
    pub programs: Vec<(Provider, PathBuf)>,
    pub data_dir: PathBuf,
    pub timeout: Duration,
    pub now: fn() -> i64,
    /// 키를 등록한 API와 월 예산.
    budgets: Vec<(Provider, Option<f64>)>,
    /// 보안 저장소에서 읽는다. API는 도구의 ID를 이름으로 쓴다.
    pub(crate) secret: fn(&str) -> Option<ApiKey>,
    pub(crate) api_base: Option<String>,
    pub(crate) installer_url: Option<String>,
    pub(crate) phone_base: Option<String>,
    pub(crate) locator: Locator,
}

impl Config {
    pub fn from_env() -> io::Result<Self> {
        let data_dir = data_dir()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "데이터 폴더를 찾을 수 없음"))?;
        Ok(Self {
            programs: Vec::new(),
            data_dir,
            // 도구가 시작할 때 네트워크를 여러 번 거쳐 느릴 수 있다.
            timeout: Duration::from_secs(60),
            now: unix_now,
            budgets: Vec::new(),
            secret: secret::read,
            api_base: None,
            installer_url: None,
            phone_base: env::var(PHONE_BASE_ENV).ok(),
            locator: Locator::from_env(),
        })
    }

    /// 조회에 영향을 주는 설정을 반영하고, 조회 방법이 달라진 도구를 돌려준다.
    pub(crate) fn apply(&mut self, settings: &Settings) -> Vec<Provider> {
        let before = Provider::ALL.map(|provider| self.source(provider));
        self.programs = by_provider(&settings.programs);
        self.budgets = by_provider(&settings.api_budgets);
        Provider::ALL
            .into_iter()
            .zip(before)
            .filter(|(provider, before)| self.source(*provider) != *before)
            .map(|(provider, _)| provider)
            .collect()
    }

    fn source(&self, provider: Provider) -> (Option<PathBuf>, Option<Option<f64>>) {
        let program = self.programs.iter().find(|(id, _)| *id == provider);
        let budget = self.budgets.iter().find(|(id, _)| *id == provider);
        (
            program.map(|(_, path)| path.clone()),
            budget.map(|(_, budget)| *budget),
        )
    }

    /// 사용자가 직접 지정한 실행 파일.
    pub(crate) fn chosen_program(&self, provider: Provider) -> Option<&Path> {
        self.programs
            .iter()
            .find(|(configured, _)| *configured == provider)
            .map(|(_, path)| path.as_path())
    }

    /// 조회해 볼 실행 파일. 사용자가 지정했으면 그것만 쓴다.
    fn candidates(&self, provider: Provider) -> Box<dyn Iterator<Item = PathBuf> + '_> {
        if let Some(path) = self.chosen_program(provider) {
            return Box::new(iter::once(path.to_owned()));
        }
        match provider {
            Provider::ClaudeCode => Box::new(self.locator.candidates("claude")),
            Provider::Codex => Box::new(self.locator.candidates("codex")),
            Provider::OpenAiApi | Provider::ClaudeApi => Box::new(iter::empty()),
        }
    }

    fn spawn(
        &self,
        program: &Path,
        configure: impl FnOnce(&mut Command),
    ) -> Result<Process, ProcessError> {
        self.spawn_for(program, self.timeout, Cleanup::Descendants, configure)
    }

    pub(crate) fn spawn_for(
        &self,
        program: &Path,
        timeout: Duration,
        cleanup: Cleanup,
        configure: impl FnOnce(&mut Command),
    ) -> Result<Process, ProcessError> {
        // 빈 폴더에서 실행한다. 사용자의 프로젝트 설정을 읽지 않고, 실행할 때마다 새 폴더가 생기지도 않는다.
        let work_dir = self.data_dir.join("workdir");
        fs::create_dir_all(&work_dir)?;
        let search_path = self.locator.search_path(program);
        Process::spawn(
            program,
            &search_path,
            &work_dir,
            timeout,
            cleanup,
            configure,
        )
    }
}

/// 설치된 도구를 동시에 조회한다. 한 도구가 느리거나 실패해도 다른 결과에 영향을 주지 않는다.
pub fn collect_all(config: &Config) -> Vec<UsageSnapshot> {
    thread::scope(|scope| {
        Provider::TOOLS
            .map(|provider| (provider, scope.spawn(move || poll(config, provider))))
            .into_iter()
            .map(|(provider, task)| task.join().unwrap_or_else(|_| crashed(provider)))
            .collect()
    })
}

/// 도구 하나를 조회한다. 해석 중에 패닉이 나도 호출한 쪽까지 번지지 않는다.
pub fn collect(config: &Config, provider: Provider) -> UsageSnapshot {
    thread::scope(|scope| scope.spawn(|| poll(config, provider)).join())
        .unwrap_or_else(|_| crashed(provider))
}

/// 조회에 쓴 실행 파일도 함께 돌려준다. 설치하지 않았으면 없다.
pub(crate) fn collect_with_program(
    config: &Config,
    provider: Provider,
) -> (Option<PathBuf>, UsageSnapshot) {
    thread::scope(|scope| scope.spawn(|| poll_tool(config, provider)).join())
        .unwrap_or_else(|_| (None, crashed(provider)))
}

fn crashed(provider: Provider) -> UsageSnapshot {
    failed(provider, Reason::PollFailed)
}

fn poll(config: &Config, provider: Provider) -> UsageSnapshot {
    if provider.is_api() {
        let snapshot = poll_api(config, provider);
        log::change(provider.id(), outcome(&snapshot));
        return snapshot;
    }
    poll_tool(config, provider).1
}

/// 먼저 찾은 것이 너무 오래된 버전이거나 실행되지 않으면 다음 것으로 조회한다.
/// 공식 설치 프로그램은 npm이나 Homebrew로 설치한 예전 것을 지우지 않아, 새로 설치해도 예전 것이 먼저 잡힐 수 있다.
fn poll_tool(config: &Config, provider: Provider) -> (Option<PathBuf>, UsageSnapshot) {
    let mut unusable = None;
    for (index, program) in config.candidates(provider).enumerate() {
        let result = match provider {
            Provider::ClaudeCode => poll_claude_code(config, &program),
            Provider::Codex => poll_codex(config, &program),
            Provider::OpenAiApi | Provider::ClaudeApi => break,
        };
        // 경로 대신 몇 번째로 찾은 것인지 적는다.
        let subject = format!("{} 프로그램 {}", provider.id(), index + 1);
        let snapshot = match result {
            Ok(snapshot) => {
                log::change(&subject, outcome(&snapshot));
                snapshot
            }
            Err(error) => {
                log::change(&subject, format_args!("실행 실패 {error:?}"));
                failed(provider, reason(error))
            }
        };
        let usable = !snapshot
            .reason
            .is_some_and(|reason| reason.needs_install() || reason == Reason::PermissionDenied);
        if !usable {
            unusable.get_or_insert((Some(program), snapshot));
        } else {
            return (Some(program), snapshot);
        }
    }
    unusable.unwrap_or_else(|| {
        log::change(&format!("{} 프로그램", provider.id()), "찾지 못함");
        (None, failed(provider, Reason::NotInstalled))
    })
}

fn outcome(snapshot: &UsageSnapshot) -> String {
    match snapshot.reason {
        Some(reason) => format!("{:?} {reason:?}", snapshot.status),
        None => "읽음".to_owned(),
    }
}

fn failed(provider: Provider, reason: Reason) -> UsageSnapshot {
    UsageSnapshot::failed(provider, Source::Cli, reason)
}

fn reason(error: ProcessError) -> Reason {
    match error {
        ProcessError::NotFound => Reason::NotInstalled,
        ProcessError::PermissionDenied => Reason::PermissionDenied,
        ProcessError::OutputTooLarge => Reason::ParseFailed,
        ProcessError::TimedOut | ProcessError::Cancelled | ProcessError::Io => Reason::PollFailed,
    }
}

fn poll_claude_code(config: &Config, program: &Path) -> Result<UsageSnapshot, ProcessError> {
    let run = |args: &[&str]| -> Result<Output, ProcessError> {
        config
            .spawn(program, |command| {
                // API 키가 있으면 Claude Code가 구독 대신 키를 써서 플랜 한도가 나오지 않는다.
                command
                    .args(args)
                    .env_remove("ANTHROPIC_API_KEY")
                    .env_remove("ANTHROPIC_AUTH_TOKEN");
            })?
            .finish()
    };

    // 로그아웃 상태면 종료 코드가 1이지만 JSON은 그대로 나온다.
    let output = run(&["auth", "status", "--json"])?;
    let Some(auth) = claude_code::Auth::parse(&output.stdout) else {
        return Ok(failed(Provider::ClaudeCode, unparsed_reason(&output)));
    };
    if !auth.is_logged_in() {
        return Ok(claude_code::signed_out());
    }

    // 모델을 부르지 않는 명령이라 사용량이 늘지 않는다. 사용자의 훅, 플러그인, MCP 서버는 켜지 않는다.
    let output = run(&[
        "-p",
        "/usage",
        "--output-format",
        "stream-json",
        "--verbose",
        "--no-session-persistence",
        "--safe-mode",
        "--strict-mcp-config",
    ])?;
    if !output.success {
        return Ok(failed(Provider::ClaudeCode, unparsed_reason(&output)));
    }
    Ok(claude_code::parse_usage(
        &auth,
        &output.stdout,
        (config.now)(),
    ))
}

/// 새로 설치하면 해결되는 실패와 그 밖의 실패를 구분한다.
fn unparsed_reason(output: &Output) -> Reason {
    let stderr = output.stderr.to_lowercase();
    if output.not_started || stderr.contains("unknown option") || stderr.contains("unknown command")
    {
        Reason::CliOutdated
    } else if output.success {
        Reason::ParseFailed
    } else {
        Reason::PollFailed
    }
}

fn poll_codex(config: &Config, program: &Path) -> Result<UsageSnapshot, ProcessError> {
    let mut server = config.spawn(program, |command| {
        command.arg("app-server");
    })?;
    server.write_line(&format!(
        r#"{{"id":1,"method":"initialize","params":{{"clientInfo":{{"name":"{CLIENT_NAME}","title":null,"version":"{}"}},"capabilities":null}}}}"#,
        env!("CARGO_PKG_VERSION")
    ))?;
    if wait_for_response(&server, 1)?.is_none() {
        return Ok(failed(Provider::Codex, Reason::CliOutdated));
    }
    server.write_line(r#"{"method":"initialized"}"#)?;
    server.write_line(r#"{"id":2,"method":"account/rateLimits/read"}"#)?;
    Ok(match wait_for_response(&server, 2)? {
        Some(line) => codex::parse_response(&line, (config.now)()),
        None => failed(Provider::Codex, Reason::PollFailed),
    })
}

/// 서버는 요청하지 않은 알림도 보내므로 ID가 맞는 응답만 고른다.
fn wait_for_response(server: &Process, id: u64) -> Result<Option<String>, ProcessError> {
    while let Some(line) = server.next_line()? {
        let matches = serde_json::from_str::<serde_json::Value>(&line)
            .is_ok_and(|message| message.get("id") == Some(&id.into()));
        if matches {
            return Ok(Some(line));
        }
    }
    Ok(None)
}

/// 이 버전이 모르는 도구는 무시한다.
fn by_provider<T: Clone>(settings: &BTreeMap<String, T>) -> Vec<(Provider, T)> {
    let known = |(id, value): (&String, &T)| Some((Provider::from_id(id)?, value.clone()));
    settings.iter().filter_map(known).collect()
}

fn poll_api(config: &Config, provider: Provider) -> UsageSnapshot {
    let Some(key) = (config.secret)(provider.id()) else {
        return UsageSnapshot::failed(provider, Source::AdminApi, Reason::NotSignedIn);
    };
    let base = config.api_base.as_deref();
    api::poll(
        provider,
        base.unwrap_or(api::default_base(provider)),
        &key,
        config.source(provider).1.flatten(),
        (config.now)(),
        config.timeout,
    )
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use crate::snapshot::Status;
    use std::os::unix::fs::PermissionsExt;

    const NOW: i64 = 1_738_420_000;

    struct Bench {
        dir: tempfile::TempDir,
        config: Config,
    }

    impl Bench {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let config = Config {
                programs: Vec::new(),
                data_dir: dir.path().join("data"),
                timeout: Duration::from_secs(10),
                now: || NOW,
                budgets: Vec::new(),
                secret: |_| None,
                api_base: None,
                installer_url: None,
                phone_base: None,
                locator: Locator::only(dir.path()),
            };
            Self { dir, config }
        }

        fn install(&self, name: &str, script: &str) {
            let path = self.dir.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }

        fn reason(&self, provider: Provider) -> Option<Reason> {
            collect(&self.config, provider).reason
        }
    }

    const SIGNED_IN: &str = r#"{"loggedIn":true,"authMethod":"claude.ai","email":"developer@example.com","subscriptionType":"pro"}"#;
    const USAGE: &str = r#"{"type":"assistant","usage_report":{"rate_limits":{"limits":[{"kind":"session","group":"session","percent":21,"resets_at":"2025-02-01T16:00:00+00:00","scope":null}]}}}"#;

    #[test]
    fn missing_tools_are_not_installed() {
        let bench = Bench::new();
        let reasons: Vec<_> = collect_all(&bench.config)
            .into_iter()
            .map(|s| s.reason)
            .collect();
        assert_eq!(reasons, [Some(Reason::NotInstalled); 2]);
    }

    #[test]
    fn claude_code_reads_plan_and_usage_without_the_api_key() {
        let bench = Bench::new();
        bench.install(
            "claude",
            &format!(
                r#"[ -z "$ANTHROPIC_API_KEY" ] || exit 9
               case "$1" in auth) echo '{SIGNED_IN}';; -p) echo '{USAGE}';; esac"#
            ),
        );
        let snapshot = collect(&bench.config, Provider::ClaudeCode);
        assert_eq!(snapshot.status, Status::Ok);
        assert_eq!(snapshot.plan.as_deref(), Some("pro"));
        assert_eq!(snapshot.windows[0].used_percent, Some(21.0));
        assert!(
            !serde_json::to_string(&snapshot)
                .unwrap()
                .contains("example.com")
        );
    }

    #[test]
    fn claude_code_does_not_ask_for_usage_when_signed_out() {
        let bench = Bench::new();
        bench.install(
            "claude",
            r#"[ "$1" = auth ] || { echo called > ../../usage-called; exit 1; }
               echo '{"loggedIn":false}'; exit 1"#,
        );
        assert_eq!(
            bench.reason(Provider::ClaudeCode),
            Some(Reason::NotSignedIn)
        );
        assert!(!bench.dir.path().join("usage-called").exists());
    }

    #[test]
    fn claude_code_without_the_needed_options_is_outdated() {
        let bench = Bench::new();
        bench.install(
            "claude",
            &format!(
                r#"[ "$1" = auth ] && {{ echo '{SIGNED_IN}'; exit 0; }}
               echo "error: unknown option '--safe-mode'" >&2; exit 1"#
            ),
        );
        assert_eq!(
            bench.reason(Provider::ClaudeCode),
            Some(Reason::CliOutdated)
        );
    }

    #[test]
    fn a_newer_copy_is_used_when_the_first_one_is_outdated() {
        let mut bench = Bench::new();
        bench.install(
            "claude",
            r#"touch old-called; echo "error: unknown command 'auth'" >&2; exit 1"#,
        );
        let old = bench.dir.path().join("claude");
        let newer = tempfile::tempdir().unwrap();
        let path = newer.path().join("claude");
        fs::write(&path, "#!/bin/sh\necho '{\"loggedIn\":false}'; exit 1\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        bench.config.locator = Locator::with_dirs(&[bench.dir.path(), newer.path()]);

        let (program, snapshot) = collect_with_program(&bench.config, Provider::ClaudeCode);
        assert_eq!(snapshot.reason, Some(Reason::NotSignedIn));
        assert_eq!(program, Some(path));

        // npm으로 설치한 뒤 Node를 지웠거나, 실행할 권한이 없는 경우.
        let bash = |script: &str| fs::write(&old, script).unwrap();
        for broken in ["#!/usr/bin/env no-such-node\n", "#!/etc/hosts\n"] {
            bash(broken);
            assert_eq!(
                bench.reason(Provider::ClaudeCode),
                Some(Reason::NotSignedIn),
                "{broken}"
            );
        }
        bash("#!/usr/bin/env no-such-node\n");
        fs::remove_file(newer.path().join("claude")).unwrap();
        assert_eq!(
            bench.reason(Provider::ClaudeCode),
            Some(Reason::CliOutdated),
            "새로 설치하면 해결된다"
        );

        // 사용자가 지정한 것은 오래됐어도 다른 것으로 바꾸지 않는다.
        bench.config.programs = vec![(Provider::ClaudeCode, old)];
        assert_eq!(
            bench.reason(Provider::ClaudeCode),
            Some(Reason::CliOutdated)
        );
    }

    #[test]
    fn codex_completes_the_handshake_and_skips_notifications() {
        let bench = Bench::new();
        bench.install("codex", r#"
            [ "$1" = app-server ] || exit 9
            read -r line; case "$line" in *'"initialize"'*) ;; *) exit 9;; esac
            echo '{"id":1,"result":{}}'
            echo '{"method":"remoteControl/status/changed","params":{"serverName":"host"}}'
            read -r line; [ "$line" = '{"method":"initialized"}' ] || exit 9
            read -r line; case "$line" in *rateLimits/read*) ;; *) exit 9;; esac
            echo '{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":34,"windowDurationMins":300,"resetsAt":1738425600}}}}'
            sleep 30"#);
        let snapshot = collect(&bench.config, Provider::Codex);
        assert_eq!(snapshot.status, Status::Ok);
        assert_eq!(snapshot.windows[0].id, "codex:300");
    }

    #[test]
    fn a_hanging_tool_does_not_hold_back_the_others() {
        let mut bench = Bench::new();
        bench.install("codex", "sleep 30");
        bench.install("claude", r#"echo '{"loggedIn":false}'; exit 1"#);
        // macOS는 새 스크립트를 처음 실행할 때 검사하느라 몇 초씩 늦게 시작하기도 한다. 짧은 제한 시간에 걸리지 않게 미리 실행한다.
        assert_eq!(
            bench.reason(Provider::ClaudeCode),
            Some(Reason::NotSignedIn)
        );
        bench.config.timeout = Duration::from_secs(2);
        let started = std::time::Instant::now();
        let reasons: Vec<_> = collect_all(&bench.config)
            .into_iter()
            .map(|s| s.reason)
            .collect();
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(
            reasons,
            [Some(Reason::NotSignedIn), Some(Reason::PollFailed)]
        );
    }
}
