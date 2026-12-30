//! 외부 CLI를 시간과 출력 크기를 제한해서 실행한다.

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
use process_wrap::std::ProcessGroup;
use process_wrap::std::{ChildWrapper, CommandWrap, KillOnDrop};
#[cfg(windows)]
use process_wrap::std::{CreationFlags, JobObject};

const MAX_OUTPUT_BYTES: u64 = 4 * 1024 * 1024;
const EXIT_POLL: Duration = Duration::from_millis(10);
/// 몇 분씩 걸리는 설치와 로그인을 기다리는 간격.
pub(crate) const WAIT_POLL: Duration = Duration::from_millis(100);
/// 프로그램은 한 번에 하나씩 시작한다. macOS에서 동시에 시작하면 한쪽의 출력 파이프를 다른 쪽이 물려받아,
/// 이미 끝난 도구를 다른 도구가 끝날 때까지 기다리다 시간 초과로 처리하기도 한다.
static STARTING: Mutex<()> = Mutex::new(());
/// 콘솔 프로그램을 실행할 때 창이 깜빡이지 않게 한다.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProcessError {
    NotFound,
    PermissionDenied,
    TimedOut,
    Cancelled,
    OutputTooLarge,
    Io,
}

impl From<std::io::Error> for ProcessError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            ErrorKind::NotFound => Self::NotFound,
            ErrorKind::PermissionDenied => Self::PermissionDenied,
            _ => Self::Io,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Output {
    pub success: bool,
    /// 스크립트를 실행할 프로그램(예: Node)이 없거나 실행할 수 없었다. Unix에서만 알 수 있다.
    pub not_started: bool,
    pub stdout: String,
    pub stderr: String,
}

/// 실행을 끝내거나 멈출 때 함께 종료할 범위.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cleanup {
    Descendants,
    /// 로그인 명령이 연 브라우저는 사용자의 것이므로 함께 종료하면 안 된다.
    ProgramOnly,
}

/// 실행 중인 CLI. 버려지면 `Cleanup`에 정한 범위까지 종료한다.
pub(crate) struct Process {
    child: Box<dyn ChildWrapper>,
    stdin: Option<ChildStdin>,
    stdout: Receiver<Result<String, ProcessError>>,
    stderr: Receiver<Result<String, ProcessError>>,
    deadline: Instant,
}

impl Process {
    pub fn spawn(
        program: &Path,
        search_path: &OsStr,
        work_dir: &Path,
        timeout: Duration,
        cleanup: Cleanup,
        configure: impl FnOnce(&mut Command),
    ) -> Result<Self, ProcessError> {
        let mut command = CommandWrap::with_new(program, |command| {
            command
                .env("PATH", search_path)
                .current_dir(work_dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            configure(command);
        });
        #[cfg(windows)]
        command.wrap(CreationFlags(CREATE_NO_WINDOW));
        if cleanup == Cleanup::Descendants {
            #[cfg(unix)]
            command.wrap(ProcessGroup::leader());
            #[cfg(windows)]
            command.wrap(JobObject);
        }
        command.wrap(KillOnDrop);

        let mut child = {
            let _one_at_a_time = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
            command.spawn()?
        };
        let stdout = child.stdout().take().ok_or(ProcessError::Io)?;
        let stderr = child.stderr().take().ok_or(ProcessError::Io)?;
        Ok(Self {
            stdin: child.stdin().take(),
            stdout: read_lines(stdout),
            stderr: read_lines(stderr),
            child,
            deadline: Instant::now() + timeout,
        })
    }

    pub fn write_line(&mut self, line: &str) -> Result<(), ProcessError> {
        let stdin = self.stdin.as_mut().ok_or(ProcessError::Io)?;
        writeln!(stdin, "{line}")?;
        stdin.flush()?;
        Ok(())
    }

    /// 다음 stdout 한 줄. 출력이 끝났으면 `None`.
    pub fn next_line(&self) -> Result<Option<String>, ProcessError> {
        next(&self.stdout, self.deadline)
    }

    /// 입력을 기다리는 프로그램이 멈추지 않게 한다.
    pub fn close_input(&mut self) {
        self.stdin = None;
    }

    /// 출력은 보지 않고 끝날 때까지 기다린다. 성공했는지 돌려준다.
    pub fn wait(mut self, cancelled: &AtomicBool) -> Result<bool, ProcessError> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status.success());
            }
            if cancelled.load(Ordering::Relaxed) {
                return Err(ProcessError::Cancelled);
            }
            if Instant::now() >= self.deadline {
                return Err(ProcessError::TimedOut);
            }
            thread::sleep(WAIT_POLL);
        }
    }

    /// 더 보낼 입력 없이 끝날 때까지 기다린다.
    pub fn finish(mut self) -> Result<Output, ProcessError> {
        self.close_input();
        let stdout = collect(&self.stdout, self.deadline)?;
        let stderr = collect(&self.stderr, self.deadline)?;
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(Output {
                    success: status.success(),
                    not_started: cfg!(unix) && matches!(status.code(), Some(126 | 127)),
                    stdout,
                    stderr,
                });
            }
            if Instant::now() >= self.deadline {
                return Err(ProcessError::TimedOut);
            }
            thread::sleep(EXIT_POLL);
        }
    }
}

fn read_lines(source: impl Read + Send + 'static) -> Receiver<Result<String, ProcessError>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(source.take(MAX_OUTPUT_BYTES + 1));
        let mut total = 0;
        loop {
            let mut line = Vec::new();
            let item = match reader.read_until(b'\n', &mut line) {
                Ok(0) => return,
                Ok(read) => {
                    total += read as u64;
                    if total > MAX_OUTPUT_BYTES {
                        Err(ProcessError::OutputTooLarge)
                    } else {
                        Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
                    }
                }
                Err(error) => Err(error.into()),
            };
            let failed = item.is_err();
            if sender.send(item).is_err() || failed {
                return;
            }
        }
    });
    receiver
}

fn next(
    lines: &Receiver<Result<String, ProcessError>>,
    deadline: Instant,
) -> Result<Option<String>, ProcessError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    match lines.recv_timeout(remaining) {
        Ok(line) => line.map(Some),
        Err(RecvTimeoutError::Disconnected) => Ok(None),
        Err(RecvTimeoutError::Timeout) => Err(ProcessError::TimedOut),
    }
}

fn collect(
    lines: &Receiver<Result<String, ProcessError>>,
    deadline: Instant,
) -> Result<String, ProcessError> {
    let mut text = String::new();
    while let Some(line) = next(lines, deadline)? {
        text.push_str(&line);
        text.push('\n');
    }
    Ok(text)
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Barrier;

    fn start(script: &str, timeout: Duration) -> Result<Process, ProcessError> {
        let path = std::env::var_os("PATH").unwrap();
        let dir = std::env::temp_dir();
        let cleanup = Cleanup::Descendants;
        Process::spawn(
            Path::new("/bin/sh"),
            &path,
            &dir,
            timeout,
            cleanup,
            |command| {
                command.args(["-c", script]);
            },
        )
    }

    fn sh(script: &str, timeout: Duration) -> Result<Output, ProcessError> {
        start(script, timeout)?.finish()
    }

    #[test]
    fn captures_both_streams_and_exit_status() {
        let output = sh("echo out; echo err >&2; exit 3", Duration::from_secs(5)).unwrap();
        assert!(!output.success);
        assert_eq!(
            (output.stdout.as_str(), output.stderr.as_str()),
            ("out\n", "err\n")
        );
    }

    #[test]
    fn closes_stdin_so_prompts_do_not_hang() {
        let output = sh("read answer || echo no-input", Duration::from_secs(5)).unwrap();
        assert_eq!(output.stdout, "no-input\n");
    }

    #[test]
    fn stops_reading_oversized_output() {
        let error = sh("yes", Duration::from_secs(10)).unwrap_err();
        assert_eq!(error, ProcessError::OutputTooLarge);
    }

    #[test]
    fn timeout_also_kills_grandchildren() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("survived");
        let script = format!("(sleep 1; touch '{}') & sleep 30", marker.display());
        let error = sh(&script, Duration::from_millis(200)).unwrap_err();
        assert_eq!(error, ProcessError::TimedOut);
        thread::sleep(Duration::from_millis(1300));
        assert!(!fs::exists(&marker).unwrap());
    }

    /// 파이프를 물려받는 일은 같은 순간에 시작한 약 50번 중 한 번꼴이라 여러 번 되풀이한다.
    #[test]
    fn tools_started_together_do_not_wait_for_each_other() {
        for round in 0..300 {
            let together = Barrier::new(2);
            thread::scope(|scope| {
                let slow = scope.spawn(|| {
                    together.wait();
                    start("exec sleep 30", Duration::from_secs(30))
                });
                together.wait();
                let quick = start("exit 0", Duration::from_secs(5));
                let slow = slow.join().unwrap().unwrap();
                let finished = quick.unwrap().finish();
                assert!(finished.is_ok(), "{round}번째: {finished:?}");
                drop(slow);
            });
        }
    }
}
