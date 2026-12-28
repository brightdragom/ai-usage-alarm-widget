//! 도구별 출력 해석. 여기의 함수는 프로세스를 실행하지 않는다.

pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod spend;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    ClaudeCode,
    Codex,
    Antigravity,
    OpenAiApi,
    ClaudeApi,
}

impl Provider {
    pub const ALL: [Self; 5] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::Antigravity,
        Self::OpenAiApi,
        Self::ClaudeApi,
    ];
    /// 설치된 CLI로 조회하는 도구.
    pub const TOOLS: [Self; 3] = [Self::ClaudeCode, Self::Codex, Self::Antigravity];

    /// 계약과 픽스처 폴더에서 쓰는 이름.
    pub fn id(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::OpenAiApi => "openai-api",
            Self::ClaudeApi => "claude-api",
        }
    }

    /// 사용자가 키를 등록해야 조회하는 API 종량제.
    pub fn is_api(self) -> bool {
        matches!(self, Self::OpenAiApi | Self::ClaudeApi)
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.id() == id)
    }
}
