//! API 키를 OS 보안 저장소(macOS 키체인, Windows 자격 증명 관리자)에만 둔다.
//!
//! 여기서 다루는 것은 사용자가 이 앱에 직접 입력한 키뿐이다. 다른 도구가 저장한 항목은 읽지 않는다.

use std::fmt;

use crate::provider::Provider;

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

    use super::{ApiKey, Provider};

    const SERVICE: &str = "dev.ai-usage-widget.desktop";

    fn entry(provider: Provider) -> Result<Entry, String> {
        Entry::new(SERVICE, provider.id()).map_err(|error| error.to_string())
    }

    /// 저장된 키가 없거나 읽을 수 없으면 `None`.
    pub fn read(provider: Provider) -> Option<ApiKey> {
        ApiKey::parse(&entry(provider).ok()?.get_password().ok()?)
    }

    pub fn save(provider: Provider, key: &ApiKey) -> Result<(), String> {
        entry(provider)?
            .set_password(key.expose())
            .map_err(|error| error.to_string())
    }

    pub fn delete(provider: Provider) -> Result<(), String> {
        match entry(provider)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// Linux는 개발용이라 보안 저장소를 연결하지 않는다. 대신 파일에 적는 일은 없다.
#[cfg(not(any(windows, target_os = "macos")))]
mod store {
    use super::{ApiKey, Provider};

    const UNSUPPORTED: &str = "이 운영체제에서는 키를 저장할 수 없습니다";

    pub fn read(_: Provider) -> Option<ApiKey> {
        None
    }

    pub fn save(_: Provider, _: &ApiKey) -> Result<(), String> {
        Err(UNSUPPORTED.to_owned())
    }

    pub fn delete(_: Provider) -> Result<(), String> {
        Err(UNSUPPORTED.to_owned())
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
