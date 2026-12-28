'use strict';
// usage-bridge를 빌드해 Tauri가 설치 파일에 넣을 위치에 둔다. tauri.conf.json의 beforeBuildCommand가 실행한다.
const fs = require('fs');
const path = require('path');
const execFileSync = require('child_process').execFileSync;

const ROOT = path.resolve(__dirname, '..');
const host = /^host: (.+)$/m.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1];
// `tauri build --target`으로 다른 대상을 빌드하면 Tauri가 이 변수로 알려준다.
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || host;
const exe = triple.indexOf('windows') === -1 ? '' : '.exe';

const targets = triple === 'universal-apple-darwin' ? ['aarch64-apple-darwin', 'x86_64-apple-darwin'] : [triple];
const built = targets.map(function (target) {
  execFileSync('cargo', ['build', '--release', '-p', 'usage-bridge', '--target', target], { cwd: ROOT, stdio: 'inherit' });
  const targetDir = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd: ROOT, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })).target_directory;
  return path.join(targetDir, target, 'release', 'usage-bridge' + exe);
});

const output = function (name) { return path.join(ROOT, 'src-tauri', 'binaries', 'usage-bridge-' + name + exe); };
fs.mkdirSync(path.dirname(output(triple)), { recursive: true });
// universal 빌드에서도 Tauri는 아키텍처마다 한 번씩 컴파일하면서 각각의 파일을 찾는다.
targets.forEach(function (target, i) { fs.copyFileSync(built[i], output(target)); });
if (built.length > 1) execFileSync('lipo', ['-create', '-output', output(triple)].concat(built), { stdio: 'inherit' });
console.log('usage-bridge: ' + path.relative(ROOT, output(triple)));
