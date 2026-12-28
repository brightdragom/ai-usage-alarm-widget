//! Claude Code의 statusline을 `usage-bridge`에 연결하고 되돌린다.
//!
//! 사용자가 연결 버튼을 눌렀을 때만 설정 파일을 바꾼다. 바꾸기 전에 사본을 남기고,
//! 이미 쓰던 명령은 `--then`으로 이어서 실행한다.

use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::file;

const BRIDGE: &str = "usage-bridge";
const PROVIDER_ARG: &str = " claude-code";
const THEN: &str = " --then ";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    Connected,
    /// 연결하면 지금 쓰는 statusline 명령 뒤에 이어 붙는다.
    ReplacesCommand,
    NotConnected,
}

#[derive(Debug)]
pub enum ConnectionError {
    /// 설정 파일이 올바른 JSON이 아니거나 예상한 모양이 아니다.
    UnreadableSettings,
    /// Windows에서는 셸이 두 가지라 안전하게 옮길 수 없는 명령이 있다.
    UnsupportedCommand,
    Io(io::Error),
}

impl fmt::Display for ConnectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnreadableSettings => {
                f.write_str("Claude Code 설정 파일을 해석할 수 없어 바꾸지 않았습니다")
            }
            Self::UnsupportedCommand => {
                f.write_str("경로나 기존 명령에 특수 문자가 있어 자동으로 연결할 수 없습니다")
            }
            Self::Io(error) => write!(f, "설정 파일을 읽거나 쓰지 못했습니다: {error}"),
        }
    }
}

impl std::error::Error for ConnectionError {}

impl From<io::Error> for ConnectionError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct StatuslineConnector {
    settings: PathBuf,
    bridge: PathBuf,
}

impl StatuslineConnector {
    pub fn new(bridge: PathBuf) -> Option<Self> {
        let settings = dirs::home_dir()?.join(".claude/settings.json");
        Some(Self::with_settings(settings, bridge))
    }

    pub fn with_settings(settings: PathBuf, bridge: PathBuf) -> Self {
        Self { settings, bridge }
    }

    pub fn state(&self) -> Result<Connection, ConnectionError> {
        let settings = self.read()?;
        Ok(match command(&settings) {
            Some(command) if is_ours(command) => Connection::Connected,
            Some(_) => Connection::ReplacesCommand,
            None => Connection::NotConnected,
        })
    }

    pub fn connect(&self) -> Result<(), ConnectionError> {
        let mut settings = self.read()?;
        let current = command(&settings);
        if current.is_some_and(is_ours) {
            return Ok(());
        }
        let mut ours = quoted_path(&self.bridge)? + PROVIDER_ARG;
        if let Some(current) = current {
            ours = ours + THEN + &quote(current)?;
        }
        match settings
            .get_mut("statusLine")
            .and_then(Value::as_object_mut)
        {
            Some(status_line) => {
                status_line.insert("command".into(), ours.into());
            }
            None => {
                let status_line = json!({ "type": "command", "command": ours });
                settings.insert("statusLine".into(), status_line);
            }
        }
        self.write(&settings)
    }

    /// 연결하기 전의 명령으로 되돌린다. 그사이 사용자가 직접 바꿨다면 건드리지 않는다.
    pub fn disconnect(&self) -> Result<(), ConnectionError> {
        let mut settings = self.read()?;
        let Some(current) = command(&settings).filter(|command| is_ours(command)) else {
            return Ok(());
        };
        match current
            .split_once(THEN)
            .map(|(_, original)| unquote(original))
        {
            Some(original) => {
                if let Some(status_line) = settings
                    .get_mut("statusLine")
                    .and_then(Value::as_object_mut)
                {
                    status_line.insert("command".into(), original.into());
                }
            }
            None => {
                settings.shift_remove("statusLine");
            }
        }
        self.write(&settings)
    }

    fn read(&self) -> Result<Map<String, Value>, ConnectionError> {
        let text = match fs::read_to_string(&self.settings) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Map::new()),
            Err(error) => return Err(error.into()),
        };
        match serde_json::from_str(&text) {
            Ok(Value::Object(settings)) => Ok(settings),
            _ => Err(ConnectionError::UnreadableSettings),
        }
    }

    fn write(&self, settings: &Map<String, Value>) -> Result<(), ConnectionError> {
        if self.settings.exists() {
            fs::copy(&self.settings, self.unused_backup_path())?;
        }
        let mut text = serde_json::to_vec_pretty(settings).map_err(io::Error::from)?;
        text.push(b'\n');
        Ok(file::replace(&self.settings, &text)?)
    }

    /// 이전 사본을 덮어쓰지 않는다. 가장 오래된 사본이 사용자의 원본이다.
    fn unused_backup_path(&self) -> PathBuf {
        (1..)
            .map(|n| {
                self.settings
                    .with_extension(format!("json.ai-usage-widget-{n}.bak"))
            })
            .find(|path| !path.exists())
            .unwrap_or_else(|| self.settings.with_extension("json.bak"))
    }
}

fn command(settings: &Map<String, Value>) -> Option<&str> {
    settings.get("statusLine")?.get("command")?.as_str()
}

/// 앱을 옮기거나 업데이트해 경로가 달라져도 우리가 넣은 명령을 알아본다.
fn is_ours(command: &str) -> bool {
    let program = command.split_once(PROVIDER_ARG).map(|(program, _)| program);
    program.is_some_and(|program| {
        let name = program.trim_matches('\'').rsplit(['/', '\\']).next();
        name.is_some_and(|name| name.trim_end_matches(".exe") == BRIDGE)
    })
}

#[cfg(not(windows))]
fn quoted_path(path: &Path) -> Result<String, ConnectionError> {
    quote(path.to_str().ok_or(ConnectionError::UnsupportedCommand)?)
}

/// 따옴표로 감싼 경로를 실행하는 문법이 Git Bash와 PowerShell에서 다르다.
/// 어느 쪽이 쓰일지 알 수 없으므로 따옴표가 필요 없는 경로만 연결한다.
#[cfg(windows)]
fn quoted_path(path: &Path) -> Result<String, ConnectionError> {
    let path = path
        .to_str()
        .ok_or(ConnectionError::UnsupportedCommand)?
        .replace('\\', "/");
    let plain = |c: char| c.is_alphanumeric() || "/:._-".contains(c);
    if path.chars().all(plain) {
        Ok(path)
    } else {
        Err(ConnectionError::UnsupportedCommand)
    }
}

fn quote(text: &str) -> Result<String, ConnectionError> {
    // 작은따옴표를 넣는 방법이 셸마다 다르고, PowerShell 5는 인자 안의 큰따옴표를 없앤다.
    if cfg!(windows) && text.contains(['\'', '"']) {
        return Err(ConnectionError::UnsupportedCommand);
    }
    Ok(format!("'{}'", text.replace('\'', r"'\''")))
}

fn unquote(quoted: &str) -> String {
    let inner = quoted
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''));
    inner.unwrap_or(quoted).replace(r"'\''", "'")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        dir: tempfile::TempDir,
        connector: StatuslineConnector,
    }

    impl Bench {
        fn new(settings: Option<&str>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            if let Some(settings) = settings {
                fs::write(&path, settings).unwrap();
            }
            let connector = StatuslineConnector {
                settings: path,
                bridge: "/opt/widget/usage-bridge".into(),
            };
            Self { dir, connector }
        }

        fn text(&self) -> String {
            fs::read_to_string(self.dir.path().join("settings.json")).unwrap()
        }

        fn files(&self) -> usize {
            fs::read_dir(self.dir.path()).unwrap().count()
        }
    }

    const WITH_COMMAND: &str = r#"{
  "zeta": "한글",
  "statusLine": {
    "type": "command",
    "command": "~/.claude/line.sh --then x",
    "padding": 0
  },
  "alpha": 1
}
"#;

    #[test]
    fn existing_command_is_chained_and_restored_exactly() {
        let bench = Bench::new(Some(WITH_COMMAND));
        assert_eq!(
            bench.connector.state().unwrap(),
            Connection::ReplacesCommand
        );
        bench.connector.connect().unwrap();
        assert_eq!(bench.connector.state().unwrap(), Connection::Connected);
        assert!(
            bench
                .text()
                .contains("claude-code --then '~/.claude/line.sh --then x'")
        );

        bench.connector.connect().unwrap();
        assert_eq!(bench.files(), 2, "이미 연결됐으면 다시 쓰지 않는다");
        bench.connector.disconnect().unwrap();
        assert_eq!(bench.text(), WITH_COMMAND);
    }

    #[test]
    fn original_settings_stay_in_the_first_backup() {
        let bench = Bench::new(Some(WITH_COMMAND));
        for _ in 0..2 {
            bench.connector.connect().unwrap();
            bench.connector.disconnect().unwrap();
        }
        let backup = bench.dir.path().join("settings.json.ai-usage-widget-1.bak");
        assert_eq!(fs::read_to_string(backup).unwrap(), WITH_COMMAND);
        assert_eq!(bench.files(), 5);
    }

    #[test]
    fn works_without_a_settings_file() {
        let bench = Bench::new(None);
        assert_eq!(bench.connector.state().unwrap(), Connection::NotConnected);
        bench.connector.connect().unwrap();
        assert_eq!(bench.connector.state().unwrap(), Connection::Connected);
        bench.connector.disconnect().unwrap();
        assert_eq!(bench.text(), "{}\n");
    }

    #[test]
    fn unreadable_settings_are_left_untouched() {
        for text in ["{ // comment\n}", "[]", ""] {
            let bench = Bench::new(Some(text));
            assert!(bench.connector.connect().is_err());
            assert_eq!((bench.text().as_str(), bench.files()), (text, 1));
        }
    }

    #[test]
    fn a_command_the_user_changed_later_is_not_touched() {
        let bench = Bench::new(Some(WITH_COMMAND));
        bench.connector.disconnect().unwrap();
        assert_eq!((bench.text().as_str(), bench.files()), (WITH_COMMAND, 1));
    }

    #[cfg(unix)]
    #[test]
    fn quotes_survive_the_shell() {
        let original = r#"printf '%s' "it's $((1+1))""#;
        let output = std::process::Command::new("sh")
            .args(["-c", &format!("sh -c {}", quote(original).unwrap())])
            .output()
            .unwrap();
        assert_eq!(output.stdout, b"it's 2");
        assert_eq!(unquote(&quote(original).unwrap()), original);
    }
}
