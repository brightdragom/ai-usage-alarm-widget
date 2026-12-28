'use strict';
// 프로젝트의 단일 검증 관문. 사용법은 CLAUDE.md의 "검증" 참고.
// 설치 전에도 돌아야 하므로 외부 패키지를 쓰지 않는다.
const fs = require('fs');
const path = require('path');
const childProcess = require('child_process');
const spawn = childProcess.spawn;
const spawnSync = childProcess.spawnSync;
const policy = require('./policy.cjs');
const validate = require('./json-schema.cjs');

const ROOT = path.resolve(__dirname, '..');
const FAST = process.argv.indexOf('--fast') !== -1;
const STRICT = process.argv.indexOf('--strict') !== -1;
const WIN = process.platform === 'win32';
const results = [];

const at = function (p) { return path.join(ROOT, p); };
const rel = function (p) { return path.relative(ROOT, p).split(path.sep).join('/'); };
const readJson = function (p) { return JSON.parse(fs.readFileSync(p, 'utf8')); };

function walk(dir, skip) {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir).reduce(function (out, name) {
    const p = path.join(dir, name);
    if (skip && skip.indexOf(name) !== -1) return out;
    return out.concat(fs.statSync(p).isDirectory() ? walk(p, skip) : [p]);
  }, []);
}

function step(name, fn) {
  let r;
  try { r = fn(); } catch (e) { r = { status: 'FAIL', detail: [e.message] }; }
  results.push({ name: name, status: r.status, detail: r.detail || [] });
}
const verdict = function (errors, note) { return errors.length ? { status: 'FAIL', detail: errors } : { status: 'PASS', detail: note ? [note] : [] }; };

// 시스템 도구가 오래된 기기에서는 .toolchain/bin에 둔 도구를 먼저 쓴다. 없으면 PATH 그대로다.
const env = Object.assign({}, process.env);
const pathKey = Object.keys(env).filter(function (k) { return k.toUpperCase() === 'PATH'; })[0] || 'PATH';
env[pathKey] = [at('.toolchain/bin'), env[pathKey]].join(path.delimiter);

// 서로 독립된 명령을 동시에 돌리므로 비동기로 실행한다.
function run(cmd, args) {
  return new Promise(function (resolve) {
    let out = '';
    const child = spawn(cmd, args, { cwd: ROOT, env: env, shell: WIN });
    const collect = function (d) { out += d; };
    child.stdout.on('data', collect);
    child.stderr.on('data', collect);
    child.on('error', function (e) {
      resolve(e.code === 'ENOENT' ? { status: 'SKIP', detail: [cmd + ' 가 설치되어 있지 않음'] } : { status: 'FAIL', detail: [e.message] });
    });
    child.on('close', function (code) {
      resolve(code === 0 ? { status: 'PASS' } : { status: 'FAIL', detail: out.trim().split('\n').slice(-60) });
    });
  });
}
const hasTool = function (cmd) { const r = spawnSync(cmd, ['--version'], { env: env, shell: WIN }); return !r.error && r.status === 0; };
const record = function (name, promise) { return promise.then(function (r) { results.push({ name: name, status: r.status, detail: r.detail || [] }); return r; }); };

const schema = readJson(at('contracts/usage-snapshot.schema.json'));

step('계약 예시', function () {
  const errors = [];
  const valid = walk(at('contracts/examples/valid'));
  const invalid = walk(at('contracts/examples/invalid'));
  valid.forEach(function (f) { validate(schema, readJson(f)).forEach(function (e) { errors.push(rel(f) + ': ' + e); }); });
  invalid.forEach(function (f) { if (!validate(schema, readJson(f)).length) errors.push(rel(f) + ': 거부되어야 하는데 통과함'); });
  if (!valid.length || !invalid.length) errors.push('contracts/examples에 valid와 invalid 예시가 모두 있어야 함');
  return verdict(errors, valid.length + '개 통과, ' + invalid.length + '개 거부');
});

step('픽스처', function () {
  const errors = [];
  const files = walk(at('fixtures'));
  let captured = 0;
  files.forEach(function (f) {
    const c = readJson(f);
    const bad = function (m) { errors.push(rel(f) + ': ' + m); };
    ['description', 'provenance', 'now', 'observedAt', 'input', 'expected'].forEach(function (k) { if (!(k in c)) bad(k + ' 없음'); });
    if (['docs-derived', 'captured'].indexOf(c.provenance) === -1) bad('provenance는 docs-derived 또는 captured');
    if (c.provenance === 'captured') captured++;
    validate(schema, c.expected).forEach(function (e) { bad('expected' + e); });
    if (c.expected && c.expected.provider !== path.basename(path.dirname(f))) bad('provider가 폴더 이름과 다름');
    const text = JSON.stringify(c);
    (text.match(/[\w.+-]+@[\w-]+\.[\w.-]+/g) || []).forEach(function (m) { if (!/@example\.(com|org)$/.test(m)) bad('실제 이메일로 보이는 값이 있음'); });
    if (/\b(sk-|sess-|ya29\.|eyJ[\w-]{10,})/.test(text)) bad('토큰으로 보이는 값이 있음');
    if (/(\/Users\/|\/home\/|[A-Z]:\\\\Users\\\\)/.test(text)) bad('실제 홈 폴더 경로로 보이는 값이 있음');
  });
  if (!files.length) errors.push('픽스처가 없음');
  return verdict(errors, files.length + '개 (실제 출력 ' + captured + '개, 문서 기반 ' + (files.length - captured) + '개)');
});

step('자격증명 정책', function () {
  const errors = [];
  policy.SOURCE_DIRS.forEach(function (d) {
    walk(at(d), ['node_modules', 'target', 'dist', 'gen', 'icons']).forEach(function (f) {
      fs.readFileSync(f, 'utf8').split('\n').forEach(function (line, i) {
        const hit = policy.inSource(line);
        if (hit) errors.push(rel(f) + ':' + (i + 1) + ': ' + hit);
      });
    });
  });
  return verdict(errors);
});

async function runTools() {
  const npm = function (script) {
    const ready = fs.existsSync(at('node_modules'));
    return record('npm run ' + script, ready ? run('npm', ['run', '--silent', script]) : Promise.resolve({ status: 'SKIP', detail: ['npm install을 먼저 실행해야 함'] }));
  };
  if (FAST) return npm('typecheck');

  const hasCargo = hasTool('cargo');
  const cargo = function (label, args) {
    return record(label, hasCargo ? run('cargo', args) : Promise.resolve({ status: 'SKIP', detail: ['cargo가 설치되어 있지 않음'] }));
  };
  await Promise.all(['typecheck', 'lint', 'test', 'build'].map(npm).concat(cargo('cargo fmt', ['fmt', '--all', '--check'])));

  // src-tauri는 OS의 웹뷰 라이브러리와 위에서 만든 dist/가 있어야 빌드된다.
  // 없으면 나머지 크레이트만 검사하고 그 사실을 알린다. clippy와 test는 빌드 잠금을 공유해 차례로 돌린다.
  const webview = process.platform !== 'linux' || spawnSync('pkg-config', ['--exists', 'webkit2gtk-4.1']).status === 0;
  const scope = ['--workspace'].concat(webview ? [] : ['--exclude', 'ai-usage-widget']);
  await cargo('cargo clippy', ['clippy'].concat(scope, ['--all-targets', '--', '-D', 'warnings']));
  await cargo('cargo test', ['test'].concat(scope));
  if (!webview) results.push({ name: 'src-tauri', status: 'SKIP', detail: ['webkit2gtk-4.1이 없음. scripts/linux-shell/run.sh check 또는 CI에서 확인'] });
}

function report() {
  results.forEach(function (r) {
    console.log('[' + r.status + '] ' + r.name + (r.detail.length === 1 ? ' - ' + r.detail[0] : ''));
    if (r.detail.length > 1) r.detail.forEach(function (d) { console.log('    ' + d); });
  });
  const count = function (s) { return results.filter(function (r) { return r.status === s; }).length; };
  const failed = count('FAIL') + (STRICT ? count('SKIP') : 0);
  console.log('\n결과: ' + (failed ? '실패' : '통과') + ' (PASS ' + count('PASS') + ', FAIL ' + count('FAIL') + ', SKIP ' + count('SKIP') + ')' +
    (!failed && count('SKIP') ? '. SKIP 항목은 검증되지 않았음' : ''));
  process.exitCode = failed ? 1 : 0;
}

runTools().then(report, function (e) { console.error(e); process.exitCode = 1; });
