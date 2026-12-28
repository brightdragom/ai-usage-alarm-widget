'use strict';
// PreToolUse: 자격증명 읽기와 비공개 엔드포인트 사용을 도구 실행 전에 막는다.
const path = require('path');
const policy = require('../../scripts/policy.cjs');

let raw = '';
process.stdin.setEncoding('utf8');
process.stdin.on('data', function (d) { raw += d; });
process.stdin.on('end', function () {
  const event = JSON.parse(raw);
  const input = event.tool_input || {};
  const file = input.file_path || input.notebook_path || '';
  let found = null;

  if (typeof input.command === 'string') {
    found = policy.inCommand(input.command);
  } else if (file) {
    found = policy.inCommand(file);
    const root = path.resolve(__dirname, '..', '..');
    const top = path.relative(root, path.resolve(event.cwd || root, file)).split(path.sep)[0];
    if (!found && policy.SOURCE_DIRS.indexOf(top) !== -1) {
      // 새로 쓰는 내용만 본다. 금지된 코드를 지우는 편집은 막지 않는다.
      found = policy.inSource([input.content, input.new_string, input.new_source].filter(Boolean).join('\n'));
    }
  }

  if (found) {
    process.stderr.write(
      '차단: ' + found + ' 접근은 이 프로젝트에서 금지되어 있습니다. ' +
      '공식 CLI 출력이나 statusline을 사용하세요. 근거와 대안: docs/providers.md\n');
    process.exitCode = 2;
  }
});
