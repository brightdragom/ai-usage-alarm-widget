# 설치 파일을 설치하고 가짜 CLI로 앱 전체를 돌려 본다. 새로 만든 Windows(CI)에서만 실행한다.
# 사용자 폴더의 .claude/settings.json과 레지스트리의 자동 시작 항목을 실제로 바꾸기 때문이다.
param([Parameter(Mandatory)][string]$Installer, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'CI가 아닌 곳에서는 실행하지 않는다' }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
public static class Win {
    public delegate bool EnumProc(IntPtr window, IntPtr data);
    public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int max);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out RECT rect);
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr window, int index);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, int data, UIntPtr extra);

    static string Text(IntPtr window) { var text = new StringBuilder(256); GetWindowText(window, text, 256); return text.ToString(); }
    static string Class(IntPtr window) { var text = new StringBuilder(256); GetClassName(window, text, 256); return text.ToString(); }
    public static RECT Rect(IntPtr window) { RECT rect; GetWindowRect(window, out rect); return rect; }
    public static uint Foreground() { uint process; GetWindowThreadProcessId(GetForegroundWindow(), out process); return process; }
    public static string ForegroundName() { var window = GetForegroundWindow(); return Class(window) + " '" + Text(window) + "'"; }
    public static IntPtr Find(string title) {
        var found = IntPtr.Zero;
        EnumWindows((window, data) => {
            if (IsWindowVisible(window) && Text(window) == title) { found = window; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    // 조회할 때 콘솔 창이 잠깐이라도 나타나는지 지켜본다.
    static readonly ConcurrentDictionary<IntPtr, string> seen = new ConcurrentDictionary<IntPtr, string>();
    static volatile bool watching;
    static void Look(Action<IntPtr, string> found) {
        EnumWindows((window, data) => {
            var name = Class(window);
            if (IsWindowVisible(window) && (name == "ConsoleWindowClass" || name == "CASCADIA_HOSTING_WINDOW_CLASS")) found(window, Text(window));
            return true;
        }, IntPtr.Zero);
    }
    public static void WatchConsoles() {
        var before = new ConcurrentDictionary<IntPtr, string>();
        Look((window, title) => before[window] = title);
        seen.Clear();
        watching = true;
        new Thread(() => {
            while (watching) { Look((window, title) => { if (!before.ContainsKey(window)) seen[window] = title; }); Thread.Sleep(10); }
        }) { IsBackground = true }.Start();
    }
    [StructLayout(LayoutKind.Sequential)] struct ICON { public int Size; public IntPtr Window; public uint Id; public Guid Guid; }
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref ICON icon, out RECT rect);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string name, string title);
    // 앱이 만든 트레이 아이콘의 자리. 찾지 못하면 비어 있다.
    public static RECT TrayIcon(uint process) {
        var rect = new RECT();
        for (var window = FindWindowEx(IntPtr.Zero, IntPtr.Zero, "tray_icon_app", null); window != IntPtr.Zero; window = FindWindowEx(IntPtr.Zero, window, "tray_icon_app", null)) {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process) continue;
            for (uint id = 0; id < 8; id++) {
                var icon = new ICON { Size = Marshal.SizeOf(typeof(ICON)), Window = window, Id = id };
                if (Shell_NotifyIconGetRect(ref icon, out rect) == 0) return rect;
            }
        }
        return new RECT();
    }
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    // SetCursorPos로 옮기면 작업 표시줄이 마우스를 올린 것으로 알아채지 못할 수 있어 실제 입력으로 넣는다.
    public static void Move(int x, int y) {
        mouse_event(0x8001, (int)Math.Round(x * 65535.0 / (GetSystemMetrics(0) - 1)), (int)Math.Round(y * 65535.0 / (GetSystemMetrics(1) - 1)), 0, UIntPtr.Zero);
    }
    public static string[] Consoles() { watching = false; var titles = new string[seen.Count]; seen.Values.CopyTo(titles, 0); return titles; }
}
'@

$widgetTitle = 'AI Usage Widget'
$settingsTitle = 'AI Usage Widget 설정'
$work = Join-Path $env:RUNNER_TEMP 'smoke'
$data = "$work\data"
$installed = "$env:LOCALAPPDATA\AI Usage Widget"
$app = "$installed\ai-usage-widget.exe"
$claudeSettings = "$env:USERPROFILE\.claude\settings.json"
$env:AI_USAGE_WIDGET_DATA_DIR = $data
New-Item -ItemType Directory -Force $Out, $data, "$env:USERPROFILE\.claude" | Out-Null
$Out = (Resolve-Path $Out).Path
$results = [Collections.Generic.List[object]]::new()

function Capture($name) {
    $area = [Windows.Forms.SystemInformation]::VirtualScreen
    $image = [Drawing.Bitmap]::new($area.Width, $area.Height)
    $graphics = [Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
    $image.Save("$Out\$name.png")
    $graphics.Dispose()
    $image
}
function Check($name, [scriptblock]$body) {
    try { $status = '통과'; $detail = (& $body) -join ' ' }
    catch {
        $status = '실패'; $detail = $_.Exception.Message
        (Capture "failed-$($results.Count + 1)").Dispose()
        # 앱이 꺼진 채로 두면 뒤의 항목이 모두 따라 실패해 원인이 묻힌다.
        if ($script:process.HasExited -and (Test-Path $app)) { $script:process = Start-App }
    }
    $results.Add([pscustomobject]@{ 결과 = $status; 항목 = $name; 내용 = $detail })
    Write-Host "[$status] $name - $detail"
}
function Wait-For($seconds, $what, [scriptblock]$ready) {
    $until = (Get-Date).AddSeconds($seconds)
    do {
        try { $value = & $ready } catch { $value = $null }
        if ($value -is [IntPtr]) { $value = if ($value -ne [IntPtr]::Zero) { $value } }
        if ($value) { return $value }
        Start-Sleep -Milliseconds 200
    } while ((Get-Date) -lt $until)
    throw "${seconds}초 안에 되지 않음: $what"
}
function Window($title, $seconds = 15) { Wait-For $seconds "$title 창이 보임" { [Win]::Find($title) } }
function Elements($title) {
    $root = [Windows.Automation.AutomationElement]::FromHandle((Window $title))
    $root.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition)
}
function Element($title, $name, $type) {
    Wait-For 20 "'$name' 찾기" {
        Elements $title | Where-Object { $_.Current.Name -eq $name -and $_.Current.IsEnabled -and $_.Current.ControlType.ProgrammaticName -eq "ControlType.$type" } | Select-Object -First 1
    }
}
function Text($title) { (Elements $title | ForEach-Object { $_.Current.Name }) -join '|' }
function Wait-Text($title, $pattern, $seconds = 20) { Wait-For $seconds "화면에 '$pattern' 표시" { (Text $title) -match $pattern } | Out-Null }
function Press($title, $name) { (Element $title $name 'Button').GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
function Expand($title, $name) {
    $pattern = [Windows.Automation.ExpandCollapsePattern]::Pattern
    $element = Wait-For 20 "'$name' 찾기" { Elements $title | Where-Object { $_.Current.Name -eq $name -and $_.GetSupportedPatterns() -contains $pattern } | Select-Object -First 1 }
    $element.GetCurrentPattern($pattern).Expand()
}
function Choose($name, $key) {
    if ([Win]::Find($settingsTitle) -eq [IntPtr]::Zero) { Press $widgetTitle '설정' }
    (Element $settingsTitle $name 'ComboBox').SetFocus()
    [Windows.Forms.SendKeys]::SendWait($key)
}
function Enter-Secret($name, $value) { (Element $settingsTitle $name 'Edit').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($value) }
function Stored-Secret($name) { cmdkey /list | Select-String "$name\.dev\.ai-usage-widget" | Select-Object -First 1 }
# 앱이 쓰는 폴더의 파일에 비밀 값이 남았으면 멈춘다.
function Assert-NotInFiles($value) {
    $leaks = Get-ChildItem $data, "$env:LOCALAPPDATA\dev.ai-usage-widget.desktop" -Recurse -File -ErrorAction SilentlyContinue | Where-Object {
        try {
            $stream = [IO.File]::Open($_.FullName, 'Open', 'Read', 'ReadWrite, Delete')
            $bytes = [IO.MemoryStream]::new(); $stream.CopyTo($bytes); $stream.Dispose()
            $raw = $bytes.ToArray()
            [Text.Encoding]::Latin1.GetString($raw).Contains($value) -or [Text.Encoding]::Unicode.GetString($raw).Contains($value)
        } catch { $false }
    }
    if ($leaks) { throw "파일에 비밀 값이 남음: $($leaks.FullName -join ', ')" }
}
function Phone-Log { @(Get-Content $phoneLog -Encoding utf8) }
function Switch-Box($title, $name) { (Element $title $name 'CheckBox').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle() }
function Start-App { Start-Process $app -PassThru }
function Stop-App {
    $family = Family
    # 끝난 뒤에는 읽을 수 없으므로 무엇이었는지 먼저 적어 둔다.
    $names = @{}
    $family | ForEach-Object { $names[$_.Id] = "$($_.Name) $([regex]::Match("$($_.CommandLine)", '--type=\S+').Value) $($_.Id)" }
    Stop-Process $script:process -Force
    $left = { $family | Where-Object { -not $_.HasExited } | ForEach-Object { $names[$_.Id] } }
    try { Wait-For 15 '웹뷰 프로세스까지 종료' { -not (& $left) } | Out-Null }
    catch { throw "$($_.Exception.Message): $((& $left) -join ', ')" }
}
# CI는 관리자 권한이라 모든 사용자(HKLM)에 등록된다. 보통 사용자는 HKCU에 등록된다.
$runKey = 'Software\Microsoft\Windows\CurrentVersion\Run'
function Autostart-Entry { 'HKLM', 'HKCU' | ForEach-Object { (Get-ItemProperty "${_}:\$runKey" -ErrorAction SilentlyContinue).PSObject.Properties } | Where-Object { "$($_.Value)" -match 'ai-usage-widget\.exe' } }
function Settings { Get-Content "$data\settings.json" -Raw | ConvertFrom-Json }
# 앱과 그 아래의 프로세스. Windows는 끝난 프로세스의 번호를 다시 쓰므로, 부모보다 먼저 시작한 것은 번호가 맞아도 자식이 아니다.
function Family {
    if ($script:process.HasExited) { throw '앱이 실행 중이 아님' }
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CreationDate
    $found = @($all | Where-Object ProcessId -EQ $script:process.Id)
    for ($i = 0; $i -lt $found.Count; $i++) {
        $parent = $found[$i]
        $found += @($all | Where-Object { $_.ParentProcessId -eq $parent.ProcessId -and $_.CreationDate -ge $parent.CreationDate })
    }
    Get-Process -Id $found.ProcessId -ErrorAction SilentlyContinue
}

# 투명한 부분을 알아볼 수 있도록 자홍색 화면을 뒤에 깐다.
$backdrop = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList '-NoProfile', '-Command', @'
"Add-Type -AssemblyName System.Windows.Forms, System.Drawing; $f = [Windows.Forms.Form]@{ FormBorderStyle = 'None'; WindowState = 'Maximized'; BackColor = [Drawing.Color]::Magenta; Text = 'backdrop' }; [Windows.Forms.Application]::Run($f)"
'@
Window 'backdrop' 30 | Out-Null

New-Item -ItemType Directory -Force "$work\bin" | Out-Null
$soon = [DateTimeOffset]::UtcNow.AddMinutes(80)
$later = [DateTimeOffset]::UtcNow.AddHours(20)
# ntfy와 텔레그램 서버를 대신해 받은 것을 한 줄씩 적는다. 시험할 때마다 외부로 보내지 않는다.
# 봇에게 말을 건 것처럼 하려면 $botStarted 파일을 만든다.
$env:AI_USAGE_WIDGET_PHONE_URL = 'http://127.0.0.1:18080'
$phoneLog = "$work\phone.txt"
New-Item -ItemType File -Force $phoneLog | Out-Null
$botStarted = "$work\bot-started"
$botToken = '123456:test-token_test-token_test-token'
$phoneServer = Start-Job -ArgumentList $phoneLog, $botStarted {
    param($log, $started)
    $listener = [Net.HttpListener]::new()
    $listener.Prefixes.Add('http://127.0.0.1:18080/')
    $listener.Start()
    while ($true) {
        $context = $listener.GetContext()
        $body = [IO.StreamReader]::new($context.Request.InputStream, [Text.Encoding]::UTF8).ReadToEnd()
        $path = $context.Request.Url.AbsolutePath
        $result = '{}'
        if ($path.EndsWith('/getMe')) { $result = '{"username":"my_usage_bot"}' }
        elseif ($path.EndsWith('/getUpdates')) {
            $result = if (Test-Path $started) { '[{"update_id":1,"message":{"from":{"id":42,"is_bot":false},"chat":{"id":42,"type":"private"}}}]' } else { '[]' }
        }
        # Add-Content는 읽는 쪽과 겹치면 실패할 수 있다.
        else { [IO.File]::AppendAllText($log, "$path $($context.Request.Headers['At'] ?? 'now') $([Net.WebUtility]::UrlDecode($body))`n") }
        $context.Response.Close([Text.Encoding]::UTF8.GetBytes("{`"ok`":true,`"result`":$result}"), $false)
    }
}
# 공식 설치 폴더에 두고 경로를 지정하지 않아 자동으로 찾는지 본다. npm으로 설치한 CLI처럼 .cmd 래퍼가 node를 부르게 한다.
$folders = @{ claude = "$env:USERPROFILE\.local\bin"; codex = "$env:LOCALAPPDATA\Programs\OpenAI\Codex\bin" }
$folders.GetEnumerator() | ForEach-Object {
    New-Item -ItemType Directory -Force $_.Value | Out-Null
    "@echo off`r`nnode `"$work\bin\$($_.Key).js`" %*" | Set-Content "$($_.Value)\$($_.Key).cmd" -Encoding ascii
}
@"
const limit = (kind, group, percent, resets_at) => ({ kind, group, percent, resets_at, scope: null });
console.log(JSON.stringify(process.argv[2] === 'auth'
  ? { loggedIn: true, authMethod: 'claude.ai', subscriptionType: 'max' }
  : { type: 'assistant', usage_report: { rate_limits: { limits: [
      limit('session', 'session', 84, '$($soon.ToString('yyyy-MM-ddTHH:mm:ssZ'))'),
      limit('weekly_all', 'weekly', 31, '$($later.ToString('yyyy-MM-ddTHH:mm:ssZ'))')] } } }));
"@ | Set-Content "$work\bin\claude.js"
@'
const fs = require('fs');
const signedIn = `${__dirname}/signed-in`;
if (process.argv[2] === 'login') {
  // 브라우저 역할. 로그인이 끝나도 닫히면 안 된다.
  const browser = require('child_process').spawn(process.execPath, ['-e', 'setTimeout(() => {}, 120000)'], { detached: true, stdio: 'ignore', windowsHide: true });
  fs.writeFileSync(`${__dirname}/browser.pid`, `${browser.pid}`);
  setTimeout(() => { fs.writeFileSync(signedIn, ''); process.exit(0); }, 3000);
} else {
  require('readline').createInterface({ input: process.stdin }).on('line', (line) => {
    const { id } = JSON.parse(line);
    if (id === 1) console.log('{"id":1,"result":{}}');
    if (id !== 2) return;
    const primary = { usedPercent: 47, windowDurationMins: 300, resetsAt: Math.floor(Date.now() / 1000) + 7200 };
    console.log(JSON.stringify(fs.existsSync(signedIn)
      ? { id, result: { rateLimits: { primary } } }
      : { id, error: { code: -32600, message: 'codex account authentication required to read rate limits' } }));
  });
}
'@ | Set-Content "$work\bin\codex.js"
@{ theme = 'light' } | ConvertTo-Json | Set-Content "$data\settings.json"
'{"model":"opus","statusLine":{"type":"command","command":"echo mine"}}' | Set-Content $claudeSettings

Check '설치' {
    $setup = Start-Process $Installer '/S' -Wait -PassThru
    if ($setup.ExitCode -ne 0) { throw "종료 코드 $($setup.ExitCode)" }
    if (-not (Test-Path $app)) { throw "$app 이 없음" }
    $version = & "$installed\usage-bridge.exe" --version
    "$version, $([math]::Round((Get-ChildItem $installed -Recurse | Measure-Object Length -Sum).Sum / 1MB, 1))MB"
}
Check '실행하면 위젯이 뜸' {
    [Win]::WatchConsoles()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $script:process = Start-App
    Window $widgetTitle 40 | Out-Null
    "$([math]::Round($clock.Elapsed.TotalSeconds, 1))초"
}

function Old-Family {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
    $ids = @($script:process.Id)
    for ($i = 0; $i -lt $ids.Count; $i++) { $ids += @($all | Where-Object ParentProcessId -EQ $ids[$i] | ForEach-Object ProcessId) }
    Get-Process -Id $ids -ErrorAction SilentlyContinue
}
$rounds = [Collections.Generic.List[object]]::new()
foreach ($round in 1..40) {
    try {
        if ($round -gt 1) { $script:process = Start-App; Window $widgetTitle 40 | Out-Null }
        Start-Sleep 3
        if ([Win]::Find($settingsTitle) -eq [IntPtr]::Zero) { Press $widgetTitle '설정' }
        Switch-Box $settingsTitle '로그인할 때 자동으로 시작'
        Start-Sleep -Milliseconds 500
        $new = @(Family); $old = @(Old-Family)
        $extra = @($old | Where-Object { $_.Id -notin $new.Id } | ForEach-Object { "$($_.Name) $($_.Id)" })
        $label = @{}
        # 핸들을 미리 열어 두어야 끝난 뒤에 끝난 시각을 읽을 수 있다.
        $new | ForEach-Object { $null = $_.Handle; $label[$_.Id] = "$($_.Name) $([regex]::Match("$($_.CommandLine)", '--type=\S+( --utility-sub-type=\S+)?').Value)" }
        $start = Get-Date
        $problem = ''
        try { Stop-App } catch { $problem = $_.Exception.Message }
        $until = $start.AddSeconds(75)
        while ((Get-Date) -lt $until -and ($new | Where-Object { -not $_.HasExited })) { Start-Sleep -Milliseconds 100 }
        $times = $new | ForEach-Object { [pscustomobject]@{ name = $label[$_.Id]; seconds = if ($_.HasExited) { [math]::Round(($_.ExitTime - $start).TotalSeconds, 2) } else { 999 } } } | Sort-Object seconds -Descending
        $rounds.Add([pscustomobject]@{ round = $round; count = $new.Count; extra = $extra; problem = $problem; times = @($times) })
        Write-Host "[$round] $($new.Count)개, 가장 늦은 것 $($times[0].seconds)초 $($times[0].name)$(if ($extra) { " | 예전 방식만 고른 것: $($extra -join ', ')" })$(if ($problem) { " | $problem" })"
    }
    catch {
        Write-Host "[$round] 시험 자체가 실패: $($_.Exception.Message)"
        Get-Process ai-usage-widget -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep 3
    }
}
ConvertTo-Json @($rounds) -Depth 5 | Set-Content "$Out\rounds.json"

# 고친 함수가 말한 대로 동작하는지 본다.
$script:process = Start-App; Window $widgetTitle 40 | Out-Null; Start-Sleep 2
Check '번호가 다시 쓰인 프로세스는 고르지 않음' {
    # 이 앱보다 먼저 시작한 프로세스가 앱을 부모로 가리키는 것처럼 꾸민다.
    $older = Get-Process -Id $backdrop.Id
    if ($older.StartTime -ge $script:process.StartTime) { throw '먼저 시작한 프로세스가 아님' }
    $realCim = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CreationDate
    ($realCim | Where-Object ProcessId -EQ $older.Id).ParentProcessId = $script:process.Id
    function Get-CimInstance { $realCim }
    $picked = @(Family).Id; $before = @(Old-Family).Id
    if ($older.Id -in $picked) { throw '여전히 고름' }
    if ($older.Id -notin $before) { throw '예전 방식도 고르지 않아 비교가 되지 않음' }
    "새 방식 $($picked.Count)개, 예전 방식 $($before.Count)개"
}
Check '남은 프로세스의 이름을 보여줌' {
    $ping = Start-Process ping -ArgumentList '-n 60 127.0.0.1' -PassThru -WindowStyle Hidden
    $realFamily = ${function:Family}
    function Family { @(& $realFamily) + (Get-Process -Id $ping.Id) }
    $message = ''
    try { Stop-App } catch { $message = $_.Exception.Message } finally { Stop-Process $ping -Force }
    if ($message -notmatch "ping .*$($ping.Id)") { throw "이름이 없음: $message" }
    $message
}
Check '앱이 꺼져 있으면 실패로 처리 (일부러 실패)' { Family }
Check '실패한 뒤 앱을 다시 켬' { Window $widgetTitle 40 | Out-Null; "프로세스 $(@(Family).Count)개" }
Stop-Process $script:process -Force
Stop-Job $phoneServer
exit 0
