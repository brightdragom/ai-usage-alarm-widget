'use strict';
// Stop: 턴이 끝날 때 빠른 검증을 돌리고, 실패하면 고치도록 한 번 되돌린다.
const path = require('path');
const spawnSync = require('child_process').spawnSync;

let raw = '';
process.stdin.setEncoding('utf8');
process.stdin.on('data', function (d) { raw += d; });
process.stdin.on('end', function () {
  const event = JSON.parse(raw);
  // 이미 한 번 되돌린 턴이면 끝내게 둔다. 고칠 수 없는 실패에서 무한 반복하지 않기 위해서다.
  if (event.stop_hook_active) return;
  // 백그라운드 에이전트가 작업 중이면 코드가 중간 상태다. 끝난 뒤의 턴에서 검사한다.
  if (Array.isArray(event.background_tasks) && event.background_tasks.length > 0) return;

  const root = path.resolve(__dirname, '..', '..');
  const r = spawnSync(process.execPath, [path.join(root, 'scripts', 'check.cjs'), '--fast'], { cwd: root, encoding: 'utf8' });
  if (r.status !== 0) {
    process.stderr.write('빠른 검증이 실패했습니다. 고치거나, 고칠 수 없으면 이유를 사용자에게 알리세요.\n' + r.stdout + r.stderr);
    process.exitCode = 2;
  }
});
