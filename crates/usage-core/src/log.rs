//! 문제가 생겼을 때 원인을 찾기 위한 기록. 이 컴퓨터에만 남고, 사용자가 설정 화면에서 직접 복사할 때만 밖으로 나간다.
//!
//! 이메일, 계정, 작업 경로, 키는 적지 않는다. 적는 쪽에서 넣지 않는 것이 먼저이고, `clean`은 실수에 대비한 두 번째 장치다.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::io::{self, Write};
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::{fs, mem};

use jiff::{Timestamp, tz::TimeZone};

use crate::file;

/// 이보다 커지면 오래된 앞부분을 버린다. 달라진 것만 적으므로 몇 주 치가 들어간다.
const MAX_BYTES: usize = 128 * 1024;
const KEPT_BYTES: usize = 64 * 1024;
/// 이만큼 길고 글자와 숫자가 섞였으면 키나 계정 번호로 본다. UUID는 36자다.
const SECRET_LENGTH: usize = 32;
const REMOVED: &str = "(지움)";

/// 열기 전에는 표준 오류로만 나간다. 시험과 `usage-bridge`가 그렇다.
static LOG: Mutex<Option<Log>> = Mutex::new(None);

struct Log {
    path: PathBuf,
    /// 대상마다 마지막으로 적은 내용.
    last: BTreeMap<String, String>,
}

/// 데이터 폴더에 적기 시작한다.
pub fn open(data_dir: &Path) {
    let log = Log::new(data_dir);
    *LOG.lock().unwrap_or_else(PoisonError::into_inner) = Some(log);
}

pub fn write(text: impl Display) {
    let text = text.to_string();
    eprintln!("{text}");
    if let Some(log) = &*LOG.lock().unwrap_or_else(PoisonError::into_inner) {
        log.add(&text);
    }
}

/// 되풀이해 확인하는 것은 지난번과 달라졌을 때만 적는다.
pub fn change(subject: &str, text: impl Display) {
    let text = text.to_string();
    let mut log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    if log.as_mut().is_none_or(|log| log.is_new(subject, &text)) {
        drop(log);
        write(format_args!("{subject}: {text}"));
    }
}

/// 지금까지 적은 것 전부. 오래된 것이 앞에 온다.
pub fn read() -> io::Result<String> {
    match &*LOG.lock().unwrap_or_else(PoisonError::into_inner) {
        Some(log) => log.read(),
        None => Ok(String::new()),
    }
}

/// 패닉이 난 자리를 적는다. 메시지에는 해석하던 내용이 들어 있을 수 있어 적지 않는다.
pub fn catch_panics() {
    let print = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        print(info);
        // 적는 도중에 난 패닉이면 잠겨 있다.
        if let (Some(at), Ok(log)) = (info.location(), LOG.try_lock())
            && let Some(log) = &*log
        {
            let file = Path::new(at.file()).file_name().unwrap_or_default();
            log.add(&format!("패닉: {}:{}", file.display(), at.line()));
        }
    }));
}

/// 기록에 적을 현지 시각.
pub(crate) fn time(at: Option<i64>) -> String {
    at.and_then(|at| Timestamp::from_second(at).ok())
        .map_or_else(|| "모름".to_owned(), local)
}

/// 시간대가 다른 컴퓨터의 기록을 견줄 수 있게 UTC와의 차이를 돌려준다. 예: `+09`
pub fn offset() -> String {
    let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
    now.offset().to_string()
}

fn local(at: Timestamp) -> String {
    let at = at.to_zoned_datetime(TimeZone::system());
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        at.year(),
        at.month(),
        at.day(),
        at.hour(),
        at.minute(),
        at.second()
    )
}

impl Log {
    fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("log.txt"),
            last: BTreeMap::new(),
        }
    }

    fn is_new(&mut self, subject: &str, text: &str) -> bool {
        let last = self.last.entry(subject.to_owned()).or_default();
        mem::replace(last, text.to_owned()) != text
    }

    /// 기록하지 못해도 앱은 그대로 동작해야 한다.
    fn add(&self, text: &str) {
        if let Err(error) = self.append(text) {
            eprintln!("기록하지 못함: {error}");
        }
    }

    fn append(&self, text: &str) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let user = dirs::home_dir();
        let user = user.as_deref().and_then(Path::file_name);
        let user = user.and_then(|name| name.to_str()).unwrap_or_default();
        let line = format!("{} {}\n", local(Timestamp::now()), clean(text, user));
        let mut options = fs::File::options();
        let mut file = options.create(true).append(true).open(&self.path)?;
        file.write_all(line.as_bytes())?;
        let size = file.metadata()?.len();
        drop(file);
        if usize::try_from(size).is_ok_and(|size| size > MAX_BYTES) {
            self.trim()?;
        }
        Ok(())
    }

    fn trim(&self) -> io::Result<()> {
        let text = self.read()?;
        let cut = text.len().saturating_sub(KEPT_BYTES);
        let kept = text
            .match_indices('\n')
            .find(|(at, _)| *at >= cut)
            .map_or("", |(at, _)| &text[at + 1..]);
        file::replace(&self.path, kept.as_bytes())
    }

    fn read(&self) -> io::Result<String> {
        match fs::read(&self.path) {
            // 쓰다가 전원이 꺼지면 글자가 깨져 있을 수 있다.
            Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Err(error) => Err(error),
        }
    }
}

/// 이메일, 키, 계정 번호, 컴퓨터의 계정 이름처럼 생긴 것을 지우고 한 줄로 만든다.
fn clean(text: &str, user: &str) -> String {
    const BREAKS: &str = "/\\\"'`,;=&?<>()[]{}|";
    let mut text = text.replace(|c: char| c.is_control(), " ");
    if user.contains(|c: char| c.is_whitespace() || BREAKS.contains(c)) {
        // 아래에서는 이런 글자로 나눈 낱말만 본다.
        text = text.replace(user, REMOVED);
    }
    let text = without_home_names(&text);
    let mut cleaned = String::with_capacity(text.len());
    for piece in text.split_inclusive(|c: char| c.is_whitespace() || BREAKS.contains(c)) {
        let word = piece.trim_end_matches(|c: char| c.is_whitespace() || BREAKS.contains(c));
        let is_user = !word.is_empty() && word.eq_ignore_ascii_case(user);
        cleaned += if is_user || is_private(word) {
            REMOVED
        } else {
            word
        };
        cleaned += &piece[word.len()..];
    }
    cleaned
}

/// 홈 폴더의 이름을 지운다. 예: `/Users/이름/a`, `C:\Users\성 이름\a`
fn without_home_names(text: &str) -> String {
    const SLASHES: [char; 2] = ['/', '\\'];
    let mut cleaned = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(slash) = rest.find(SLASHES) {
        let (before, after) = rest.split_at(slash + 1);
        cleaned += before;
        rest = after;
        let folder = before[..slash].to_ascii_lowercase();
        if folder == "users" || folder == "home" {
            // 이름에 띄어쓰기가 있을 수 있어 다음 폴더까지 지운다. 경로가 여기서 끝나면 한 낱말만 지운다.
            let end = rest
                .find(SLASHES)
                .or_else(|| rest.find(char::is_whitespace));
            cleaned += REMOVED;
            rest = &rest[end.unwrap_or(rest.len())..];
        }
    }
    cleaned + rest
}

fn is_private(word: &str) -> bool {
    let is_email = word
        .split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && host.contains('.'));
    let is_key = ["sk-", "sess-", "eyJ"]
        .iter()
        .any(|start| word.starts_with(start));
    // 텔레그램의 토큰. 주소에서는 앞에 `bot`이 붙는다.
    let is_bot = word.split_once(':').is_some_and(|(id, key)| {
        let id = id.strip_prefix("bot").unwrap_or(id);
        !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) && key.len() >= 20
    });
    let is_long = word.len() >= SECRET_LENGTH
        && word
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        && word.bytes().any(|byte| byte.is_ascii_digit())
        && word.bytes().any(|byte| byte.is_ascii_alphabetic());
    is_email || is_key || is_bot || is_long
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_spaces_or_quotes_is_removed_whole() {
        for (text, user, expected) in [
            (
                r"C:\Users\O'Example\AppData\a.db",
                "O'Example",
                r"C:\Users\(지움)\AppData\a.db",
            ),
            ("D:/O'Example/a.db", "O'Example", "D:/(지움)/a.db"),
            ("/Users/Kim Gildong", "Kim Gildong", "/Users/(지움)"),
        ] {
            assert_eq!(clean(text, user), expected);
        }
    }

    #[test]
    fn private_text_is_removed() {
        let clean = |text| clean(text, "gildong");
        for (text, expected) in [
            (
                "이력을 저장하지 못함: disk full",
                "이력을 저장하지 못함: disk full",
            ),
            ("보냄 someone@example.com!", "보냄 (지움)"),
            (
                "열지 못함: /Users/someone/Library/x.db",
                "열지 못함: /Users/(지움)/Library/x.db",
            ),
            (
                r"C:\Users\Kim Gildong\Work\a.db",
                r"C:\Users\(지움)\Work\a.db",
            ),
            ("/home/someone (os error 2)", "/home/(지움) (os error 2)"),
            ("D:\\Profiles\\gildong\\a", "D:\\Profiles\\(지움)\\a"),
            (
                "https://api.telegram.org/bot123456:ABCDEFGHIJKLMNOPQRSTUVWX/send",
                "https://api.telegram.org/(지움)/send",
            ),
            ("키 sk-admin-123", "키 (지움)"),
            ("id=550e8400-e29b-41d4-a716-446655440000", "id=(지움)"),
            ("한 줄\n두 줄", "한 줄 두 줄"),
            (
                "codex/primary: 84% → 2%, 리셋 2025-02-01 23:26:40",
                "codex/primary: 84% → 2%, 리셋 2025-02-01 23:26:40",
            ),
        ] {
            assert_eq!(clean(text), expected);
        }
        let path = r"C:\Users\Hong Gildong\AppData";
        let cleaned = super::clean(path, "Hong Gildong");
        assert_eq!(cleaned, r"C:\Users\(지움)\AppData");
    }

    #[test]
    fn keeps_recent_lines_within_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::new(&dir.path().join("new"));
        assert_eq!(log.read().unwrap(), "");
        let long = "가".repeat(100);
        for number in 0..1000 {
            log.add(&format!("{number}번째 {long}"));
        }
        let text = log.read().unwrap();
        assert!(text.len() <= MAX_BYTES, "{}", text.len());
        assert!(text.len() > KEPT_BYTES / 2, "{}", text.len());
        assert!(text.ends_with(&format!(" 999번째 {long}\n")));
        assert!(!text.contains(" 0번째 "));
        // 잘린 줄이 남지 않는다.
        assert!(text.lines().all(|line| line.ends_with(&long)));
    }

    #[test]
    fn a_repeated_state_is_new_only_when_it_changes() {
        let mut log = Log::new(Path::new(""));
        assert!(log.is_new("codex", "정상"));
        assert!(!log.is_new("codex", "정상"));
        assert!(log.is_new("claude-code", "정상"));
        assert!(log.is_new("codex", "실패"));
        assert!(log.is_new("codex", "정상"));
    }
}
