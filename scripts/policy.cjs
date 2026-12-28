'use strict';
// 자격증명 접근 규칙의 단일 정의. 훅(.claude/hooks/guard.cjs)과 check.cjs가 함께 쓴다.
// 실수를 막는 장치이지 보안 경계가 아니다. 우회할 방법은 있다.

const PRIVATE_ENDPOINTS = [
  [/api\.anthropic\.com\/api\/oauth/i, 'Claude OAuth 비공개 엔드포인트'],
  [/claude\.ai\/api\//i, 'claude.ai 비공개 API'],
  [/chatgpt\.com\/backend-api/i, 'ChatGPT 비공개 API'],
  [/cloudcode-pa\.googleapis\.com/i, 'Gemini Code Assist 비공개 API'],
];

// 앱 소스에서는 파일 이름만 나와도 막는다. 경로를 조각내어 조합하는 코드까지 잡기 위해서다.
const CREDENTIALS_IN_SOURCE = [
  [/\.credentials\.json/i, 'Claude 자격증명 파일'],
  [/\bauth\.json\b/i, 'Codex 자격증명 파일'],
  [/\boauth_creds\.json/i, 'Gemini 자격증명 파일'],
  [/Claude Code-credentials/i, 'Claude 키체인 항목'],
];

// 셸 명령과 파일 경로에서는 실제 자격증명 위치를 가리킬 때만 막는다.
const CREDENTIALS_IN_COMMAND = [
  [/\.claude[\\/]+\.credentials\.json/i, 'Claude 자격증명 파일'],
  [/\.codex\b[\s\S]*\bauth\.json\b/i, 'Codex 자격증명 파일'],
  [/\.gemini\b[\s\S]*\boauth_creds\.json/i, 'Gemini 자격증명 파일'],
  [/Claude Code-credentials/i, 'Claude 키체인 항목'],
];

const SOURCE_DIRS = ['src', 'src-tauri', 'crates'];

function firstMatch(rules, text) {
  const hit = rules.find(function (r) { return r[0].test(text); });
  return hit ? hit[1] : null;
}

module.exports = {
  SOURCE_DIRS: SOURCE_DIRS,
  inSource: function (text) { return firstMatch(PRIVATE_ENDPOINTS.concat(CREDENTIALS_IN_SOURCE), text); },
  inCommand: function (text) { return firstMatch(PRIVATE_ENDPOINTS.concat(CREDENTIALS_IN_COMMAND), text); },
};
