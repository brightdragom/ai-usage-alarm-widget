//! 도구의 statusline 명령으로 실행되어 사용량만 골라 저장한다.
//!
//! ```text
//! usage-bridge claude-code
//! usage-bridge claude-code --then "원래 쓰던 statusline 명령"
//! ```
//!
//! 저장에 실패해도 원래 명령은 그대로 실행하고 그 출력과 종료 코드를 돌려준다.

use std::io::{self, Read, Write};
use std::process::{Command, ExitCode, Stdio};

use usage_core::{Provider, Status, data_dir, parse_statusline, record_statusline, unix_now};

const MAX_INPUT_BYTES: u64 = 1024 * 1024;
const USAGE: &str = "사용법: usage-bridge <claude-code|antigravity> [--then <명령>]";

struct Args {
    provider: Provider,
    then: Option<String>,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Option<Args> {
    let mut args = args.into_iter();
    let provider = Provider::from_id(&args.next()?).filter(|p| *p != Provider::Codex)?;
    let then = match args.next().as_deref() {
        None => None,
        Some("--then") => Some(args.next()?),
        Some(_) => return None,
    };
    args.next().is_none().then_some(Args { provider, then })
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--version") {
        println!("usage-bridge {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let Some(args) = parse_args(args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

    let mut input = Vec::new();
    if let Err(error) = io::stdin().take(MAX_INPUT_BYTES).read_to_end(&mut input) {
        eprintln!("usage-bridge: 입력을 읽지 못함: {error}");
    }
    if let Err(error) = save(args.provider, &input) {
        eprintln!("usage-bridge: 사용량을 저장하지 못함: {error}");
    }
    match args.then {
        Some(command) => run_original(&command, &input).unwrap_or_else(|error| {
            eprintln!("usage-bridge: 원래 statusline 명령을 실행하지 못함: {error}");
            ExitCode::FAILURE
        }),
        None => ExitCode::SUCCESS,
    }
}

fn save(provider: Provider, input: &[u8]) -> io::Result<()> {
    let snapshot = parse_statusline(provider, &String::from_utf8_lossy(input), unix_now());
    // 세션의 첫 응답 전에는 사용량이 없다. 이때 저장하면 마지막 값을 지우게 된다.
    if snapshot.status != Status::Ok {
        return Ok(());
    }
    let dir = data_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "데이터 폴더를 찾을 수 없음"))?;
    record_statusline(&dir, provider, snapshot)
}

fn run_original(command: &str, input: &[u8]) -> io::Result<ExitCode> {
    let mut child = shell(command).stdin(Stdio::piped()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // 입력을 읽지 않는 명령이면 파이프가 먼저 닫힐 수 있다. 오류가 아니다.
        let _ = stdin.write_all(input);
    }
    let code = child
        .wait()?
        .code()
        .and_then(|code| u8::try_from(code).ok());
    Ok(code.map_or(ExitCode::FAILURE, ExitCode::from))
}

#[cfg(not(windows))]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]);
    shell
}

/// Claude Code는 Windows에서 Git Bash가 있으면 Git Bash로, 없으면 PowerShell로 statusline을 실행한다.
/// Git Bash 안에서 실행됐다면 `MSYSTEM`이 있으므로 같은 셸을 쓴다.
#[cfg(windows)]
fn shell(command: &str) -> Command {
    if std::env::var_os("MSYSTEM").is_some() {
        let mut shell = Command::new(git_bash().unwrap_or_else(|| "bash".into()));
        shell.args(["-c", command]);
        shell
    } else {
        let mut shell = Command::new("powershell");
        shell.args(["-NoProfile", "-Command", command]);
        shell
    }
}

/// 이름만 주면 Windows는 `PATH`보다 시스템 폴더를 먼저 찾아 WSL의 `bash.exe`를 실행한다.
/// Git Bash는 자기 폴더를 `PATH`의 맨 앞에 둔다.
#[cfg(windows)]
fn git_bash() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("bash.exe"))
        .find(|bash| bash.is_file())
}
