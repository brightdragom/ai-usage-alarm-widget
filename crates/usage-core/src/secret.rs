//! API 키와 텔레그램 봇의 토큰을 OS 보안 저장소(macOS 키체인, Windows 자격 증명 관리자)에만 둔다.
//!
//! 여기서 다루는 것은 사용자가 이 앱에 직접 입력한 키뿐이다. 다른 도구가 저장한 항목은 읽지 않는다.

use std::fmt;

/// 로그나 오류 메시지에 섞여 나가지 않도록 내용을 숨긴다.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// HTTP 헤더에 그대로 넣을 수 있는 글자만 받는다.
    pub fn parse(text: &str) -> Option<Self> {
        let key = text.trim();
        let valid = !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic());
        valid.then(|| Self(key.to_owned()))
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

pub use store::{delete, read, save};

#[cfg(any(windows, target_os = "macos"))]
mod store {
    use keyring::{Entry, Error};

    use super::ApiKey;

    const SERVICE: &str = "dev.ai-usage-widget.desktop";

    fn entry(name: &str) -> Result<Entry, String> {
        Entry::new(SERVICE, name).map_err(|error| error.to_string())
    }

    /// 저장된 키가 없거나 읽을 수 없으면 `None`.
    pub fn read(name: &str) -> Option<ApiKey> {
        ApiKey::parse(&entry(name).ok()?.get_password().ok()?)
    }

    pub fn save(name: &str, key: &ApiKey) -> Result<(), String> {
        entry(name)?
            .set_password(key.expose())
            .map_err(|error| error.to_string())
    }

    pub fn delete(name: &str) -> Result<(), String> {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// Linux는 개발용이라 보안 저장소를 연결하지 않는다. 파일에 적는 대신 앱이 켜져 있는 동안만 기억한다.
#[cfg(not(any(windows, target_os = "macos")))]
mod store {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use super::ApiKey;

    static KEYS: Mutex<BTreeMap<String, ApiKey>> = Mutex::new(BTreeMap::new());

    fn keys() -> MutexGuard<'static, BTreeMap<String, ApiKey>> {
        KEYS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn read(name: &str) -> Option<ApiKey> {
        keys().get(name).cloned()
    }

    pub fn save(name: &str, key: &ApiKey) -> Result<(), String> {
        keys().insert(name.to_owned(), key.clone());
        Ok(())
    }

    pub fn delete(name: &str) -> Result<(), String> {
        keys().remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_trimmed_validated_and_never_printed() {
        let key = ApiKey::parse("  test-key\n").unwrap();
        assert_eq!(key.expose(), "test-key");
        assert!(!format!("{key:?}").contains("test"));
        for bad in ["", "  ", "two words", "line\r\nx-injected: 1", "한글"] {
            assert_eq!(ApiKey::parse(bad), None, "{bad:?}");
        }
    }
}
