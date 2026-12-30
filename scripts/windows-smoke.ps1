# 설치 파일을 설치하고 가짜 CLI로 앱 전체를 돌려 본다. 새로 만든 Windows(CI)에서만 실행한다.
# 사용자 폴더의 .claude/settings.json과 레지스트리의 자동 시작 항목을 실제로 바꾸기 때문이다.
param([Parameter(Mandatory)][string]$Previous, [Parameter(Mandatory)][string]$Installer, [Parameter(Mandatory)][string]$Out)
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
    Stop-Process $script:process -Force
    Wait-For 15 '웹뷰 프로세스까지 종료' { -not ($family | Where-Object { -not $_.HasExited }) } | Out-Null
}
# CI는 관리자 권한이라 모든 사용자(HKLM)에 등록된다. 보통 사용자는 HKCU에 등록된다.
$runKey = 'Software\Microsoft\Windows\CurrentVersion\Run'
function Autostart-Entry { 'HKLM', 'HKCU' | ForEach-Object { (Get-ItemProperty "${_}:\$runKey" -ErrorAction SilentlyContinue).PSObject.Properties } | Where-Object { "$($_.Value)" -match 'ai-usage-widget\.exe' } }
function Settings { Get-Content "$data\settings.json" -Raw | ConvertFrom-Json }
function Family {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
    $ids = @($script:process.Id)
    for ($i = 0; $i -lt $ids.Count; $i++) { $ids += @($all | Where-Object ParentProcessId -EQ $ids[$i] | ForEach-Object ProcessId) }
    Get-Process -Id $ids -ErrorAction SilentlyContinue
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
# 봇에게 말을 건 것처럼 하려면 $botStarted 파일에 화면의 연결 번호를 적고, 사용량을 물은 것처럼 하려면 $botAsked 파일을 만든다.
$env:AI_USAGE_WIDGET_PHONE_URL = 'http://127.0.0.1:18080'
$phoneLog = "$work\phone.txt"
New-Item -ItemType File -Force $phoneLog | Out-Null
$botStarted = "$work\bot-started"
$botAsked = "$work\bot-asked"
$botToken = '123456:test-token_test-token_test-token'
$phoneServer = Start-Job -ArgumentList $phoneLog, $botStarted, $botAsked {
    param($log, $started, $asked)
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
            $message = '{"update_id":ID,"message":{"from":{"id":42,"is_bot":false},"chat":{"id":42,"type":"private"},"date":DATE,"text":"TEXT"}}'.Replace('DATE', [DateTimeOffset]::UtcNow.ToUnixTimeSeconds())
            $next = if ($body -match 'offset=(\d+)') { [int]$Matches[1] } else { 0 }
            $messages = @(
                if ($next -le 1 -and (Test-Path $started)) { $message.Replace('ID', '1').Replace('TEXT', "/start $(Get-Content $started)") }
                if ($next -le 2 -and (Test-Path $asked)) { $message.Replace('ID', '2').Replace('TEXT', '/usage') }
            )
            $result = "[$($messages -join ',')]"
        }
        elseif ($path.EndsWith('/setMyCommands')) { $result = 'true' }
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

Check '앞 버전을 켜 둔 채 설명서의 명령으로 업데이트' {
    $env:AI_USAGE_WIDGET_DATA_DIR = $null
    $stored = "$env:LOCALAPPDATA\dev.ai-usage-widget.desktop\settings.json"
    try {
        New-Item -ItemType Directory -Force (Split-Path $stored) | Out-Null
        # antigravity는 0.5.3에서 없앤 도구다. 앞 버전의 설정에 남아 있어도 읽을 수 있어야 한다.
        @{ theme = 'dark'; hiddenProviders = @('claude-code', 'codex', 'antigravity') } | ConvertTo-Json | Set-Content $stored
        Start-Process $Previous '/S' -Wait
        $before = (Get-Item $app).VersionInfo.ProductVersion
        $old = Start-App
        Window $widgetTitle 40 | Out-Null
        & $Installer /S /R
        Wait-For 90 '새 버전으로 다시 켜짐' { $old.HasExited -and (Get-Process ai-usage-widget -ErrorAction SilentlyContinue) } | Out-Null
        Window $widgetTitle 40 | Out-Null
        $after = (Get-Item $app).VersionInfo.ProductVersion
        if ($after -ne (Get-Item $Installer).VersionInfo.ProductVersion) { throw "버전이 바뀌지 않음: $after" }
        $kept = Get-Content $stored -Raw | ConvertFrom-Json
        if ($kept.theme -ne 'dark' -or $kept.hiddenProviders.Count -ne 3) { throw '설정이 남지 않음' }
        "$before -> $after"
    }
    finally {
        $env:AI_USAGE_WIDGET_DATA_DIR = $data
        Get-Process ai-usage-widget -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep 3
        & "$installed\uninstall.exe" /S
        Wait-For 30 '설치 폴더 삭제' { -not (Test-Path $app) } | Out-Null
    }
}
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
Check '입력 중이던 창의 포커스를 뺏지 않음' {
    Start-Sleep 1
    if ([Win]::Foreground() -eq $script:process.Id) { throw '위젯이 포커스를 가져감' }
}
Check '도구를 자동으로 찾아 값을 표시' {
    Wait-Text $widgetTitle '사용 84%' 40
    Wait-Text $widgetTitle '사용 31%'
    Wait-Text $widgetTitle '로그인이 필요합니다'
    '84%, 31%, ChatGPT · Codex 로그인 안내'
}
Check '80% 알림 기록' { Wait-For 10 'alerts.json 기록' { (Get-Content "$data\alerts.json" -Raw) -match '"threshold":\s*80' } }
Check '문제 기록에 알림은 있고 계정 이름은 없음' {
    $log = Wait-For 10 '기록' { $text = Get-Content "$data\log.txt" -Raw -Encoding utf8; if ($text -match '앱 시작: 버전' -and $text -match '알림 claude-code/') { $text } }
    if ($log -match [regex]::Escape($env:USERNAME)) { throw '계정 이름이 남음' }
}
Check '조회할 때 콘솔 창이 깜빡이지 않음' {
    Press $widgetTitle '지금 새로고침'
    Start-Sleep 4
    $seen = [Win]::Consoles()
    if ($seen) { throw "나타난 창: $($seen -join ', ')" }
}
Check '창 크기와 항상 위' {
    $window = Window $widgetTitle
    $rect = [Win]::Rect($window)
    $size = "$($rect.R - $rect.L)x$($rect.B - $rect.T), 위치 $($rect.L),$($rect.T)"
    if ($rect.R - $rect.L -ne 320) { throw "너비가 320이 아님: $size" }
    if (-not ([Win]::GetWindowLong($window, -20) -band 8)) { throw '항상 위가 아님' }
    $size
}
# 둥근 모서리 네 곳은 완전히 비치고 안쪽은 반투명해야 한다.
# 웹뷰 내부 창에는 스크롤 막대 속성이 있어, Windows가 오른쪽 아래에 막대 모서리를 그린 적이 있다.
function Test-Transparency($name) {
    $rect = [Win]::Rect((Window $widgetTitle))
    $image = Capture $name
    $points = [ordered]@{
        왼쪽위 = $image.GetPixel($rect.L, $rect.T); 오른쪽위 = $image.GetPixel($rect.R - 1, $rect.T)
        왼쪽아래 = $image.GetPixel($rect.L, $rect.B - 1); 오른쪽아래 = $image.GetPixel($rect.R - 1, $rect.B - 1)
    }
    $inside = $image.GetPixel($rect.L + 160, $rect.T + 5)
    $image.Dispose()
    $opaque = @($points.Keys | Where-Object { $points[$_].G -gt 40 })
    if ($opaque) { throw "비치지 않는 모서리: $($opaque -join ', ')" }
    if ($inside.G -lt 215 -or $inside.G -gt 250) { throw "바탕이 반투명이 아님: $inside" }
}
# Windows는 창을 열 때마다 조금씩 오른쪽 아래에 놓는다. 위젯의 모서리와 겹치지 않게 설정 창을 왼쪽 끝으로 옮긴다.
function Move-SettingsAside { [Win]::SetWindowPos((Window $settingsTitle), [IntPtr]::Zero, 0, 0, 0, 0, 0x15) | Out-Null }
Check '투명 배경' { Test-Transparency 'widget' }
Check '마우스로 끌어 옮기고 위치 저장' {
    $window = Window $widgetTitle
    $before = [Win]::Rect($window)
    $x = $before.L + 60; $y = $before.T + 20
    [Win]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 300
    [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 500
    foreach ($step in 1..20) { [Win]::SetCursorPos($x - 4 * $step, $y + 5 * $step) | Out-Null; Start-Sleep -Milliseconds 20 }
    [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Wait-For 5 '위치 저장' { (Settings).position } | Out-Null
    $script:moved = [Win]::Rect($window)
    if ($before.L - $moved.L -lt 60) { throw "움직이지 않음: $($before.L),$($before.T) -> $($moved.L),$($moved.T)" }
    "$($before.L),$($before.T) -> $($moved.L),$($moved.T)"
}
Check '두 번 실행해도 하나만 유지' {
    $second = Start-App
    if (-not $second.WaitForExit(10000)) { throw '두 번째 실행이 끝나지 않음' }
    if ($script:process.HasExited) { throw '원래 앱이 끝남' }
}
Check '설정 창' {
    Press $widgetTitle '설정'
    Wait-Text $settingsTitle '고급'
    if ((Text $settingsTitle) -match 'Claude Code에 연결') { throw '고급 항목이 접혀 있지 않음' }
    $version = (Get-Item $app).VersionInfo.ProductVersion
    Wait-Text $settingsTitle "버전 $([regex]::Escape($version))"
    Move-SettingsAside
    Start-Sleep 1
    Test-Transparency 'settings'
}
Check '설정에서 로그인하면 값이 나오고 브라우저는 남음' {
    Press $settingsTitle 'ChatGPT · Codex 로그인'
    Wait-Text $settingsTitle '브라우저에서 로그인을 마쳐'
    Wait-Text $widgetTitle '사용 47%'
    Start-Sleep 1
    $browser = Get-Process -Id (Get-Content "$work\bin\browser.pid") -ErrorAction SilentlyContinue
    if (-not $browser) { throw '로그인이 끝나면서 브라우저까지 닫힘' }
    Stop-Process $browser -Force
}
Check '자동 시작 등록과 해제' {
    Switch-Box $settingsTitle '로그인할 때 자동으로 시작'
    $entry = Wait-For 5 '레지스트리 등록' { Autostart-Entry }
    Switch-Box $settingsTitle '로그인할 때 자동으로 시작'
    Wait-For 5 '레지스트리 해제' { -not (Autostart-Entry) } | Out-Null
    "$($entry.Name) = $($entry.Value)"
}
Check '도구의 순서를 바꾸면 위젯에 바로 반영' {
    $first = { $text = Text $widgetTitle; if ($text.IndexOf('ChatGPT · Codex') -lt $text.IndexOf('Claude Code')) { 'codex' } else { 'claude-code' } }
    if ((& $first) -ne 'claude-code') { throw '처음 순서가 다름' }
    Press $settingsTitle 'ChatGPT · Codex 위로'
    Wait-For 5 'Codex가 먼저 나옴' { (& $first) -eq 'codex' } | Out-Null
    if ((Settings).providerOrder[0] -ne 'codex') { throw '순서가 저장되지 않음' }
    Press $settingsTitle 'Claude Code 위로'
    Wait-For 5 '되돌림' { (& $first) -eq 'claude-code' } | Out-Null
}
Check 'ntfy로 받으면 초기화 시각에 맞춰 맡기고, 시험 알림을 보냄' {
    if (Phone-Log) { throw '켜지 않았는데 보냄' }
    Switch-Box $settingsTitle '초기화를 휴대폰으로도 알림'
    Choose '휴대폰에서 받을 앱' 'n'
    Wait-For 15 '예약' { Phone-Log } | Out-Null
    $topic = (Settings).phoneTopic
    if ($topic -notmatch '^ai(-[a-z1-9]{4}){3}$') { throw "채널 이름이 다름: $topic" }
    Wait-Text $settingsTitle $topic 5
    # 도구 이름과 사용률은 보내지 않는다.
    $expected = "/$topic $($soon.ToUnixTimeSeconds()) AI 사용 한도가 초기화됐습니다"
    $first = @(Phone-Log)[0]
    if ($first -ne $expected) { throw "보낸 내용이 다름: $first" }
    Capture 'phone' | ForEach-Object Dispose
    Press $settingsTitle '시험 알림 보내기'
    Wait-Text $settingsTitle '보냈습니다' 15
    $last = @(Phone-Log)[-1]
    if ($last -notmatch "^/$topic now 시험 알림입니다") { throw "시험 알림이 다름: $last" }
}
Check '텔레그램 봇에게 말을 걸면 연결되고, 토큰은 자격 증명 관리자에만 저장' {
    Choose '휴대폰에서 받을 앱' '텔'
    Press $settingsTitle 'BotFather 열기'
    Wait-For 30 '브라우저에서 BotFather가 열림' { Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(msedge|chrome|firefox)\.exe$' -and $_.CommandLine -match 'https://t\.me/BotFather' } } | Out-Null
    Stop-Process -Name msedge, chrome, firefox -Force -ErrorAction SilentlyContinue
    Enter-Secret '텔레그램 봇 토큰' $botToken
    Press $settingsTitle '텔레그램 연결'
    Wait-Text $settingsTitle '@my_usage_bot을 열고 시작을 누르세요'
    if ((Settings).telegramBot) { throw '봇에게 말을 걸기 전에 연결함' }
    Capture 'telegram' | ForEach-Object Dispose
    $code = [regex]::Match((Text $settingsTitle), '(?<!\d)\d{6}(?!\d)').Value
    if (-not $code) { throw '연결 번호가 보이지 않음' }
    # 번호를 모르는 사람이 먼저 말을 걸면 연결하지 않는다.
    Set-Content $botStarted ($code -eq '111111' ? '222222' : '111111')
    Start-Sleep 5
    if ((Settings).telegramBot) { throw '번호가 다른데 연결함' }
    Set-Content $botStarted $code
    Wait-Text $settingsTitle '@my_usage_bot에 연결되어 있습니다'
    $stored = Stored-Secret 'telegram'
    if (-not $stored) { throw '자격 증명 관리자에 없음' }
    Assert-NotInFiles $botToken
    Press $settingsTitle '시험 알림 보내기'
    Wait-Text $settingsTitle '보냈습니다' 15
    $hello, $test = @(Phone-Log)[-2, -1]
    $prefix = "/bot$botToken/sendMessage now chat_id=42&text="
    if ($hello -ne "${prefix}AI Usage Widget과 연결했습니다. 한도가 초기화되면 여기로 알려 드립니다. /usage를 보내면 지금 사용량을 답합니다") { throw "인사가 다름: $hello" }
    if (-not $test.StartsWith("${prefix}시험 알림입니다")) { throw "시험 알림이 다름: $test" }
    $stored.Line.Trim()
}
Check 'API 키를 자격 증명 관리자에만 저장하고 지움' {
    $key = 'not-a-real-key-2f9c'
    Enter-Secret 'OpenAI API Admin 키' $key
    Press $settingsTitle '등록'
    Wait-Text $settingsTitle '키 삭제'
    $stored = Stored-Secret 'openai-api'
    if (-not $stored) { throw '자격 증명 관리자에 없음' }
    Wait-Text $settingsTitle '비용을 볼 권한이 없습니다' 40
    Assert-NotInFiles $key
    Press $settingsTitle '키 삭제'
    Wait-For 10 '자격 증명 삭제' { -not (Stored-Secret 'openai-api') } | Out-Null
    $stored.Line.Trim()
}
Check 'Claude Code statusline 연결과 해제' {
    Expand $settingsTitle '고급'
    Press $settingsTitle 'Claude Code에 연결'
    $command = try { Wait-For 5 '연결' { (Get-Content $claudeSettings -Raw | ConvertFrom-Json).statusLine.command | Where-Object { $_ -match 'usage-bridge' } } }
    catch { throw "연결되지 않음: $((Text $settingsTitle) -split '\|' | Where-Object { $_ -match '없습니다|못했습니다' -and $_ -match '경로|설정' } | Select-Object -First 1)" }
    foreach ($case in @(95, 'Git Bash'), @(97, 'PowerShell')) {
        $percent, $shell = $case
        $json = '{"rate_limits":{"five_hour":{"used_percentage":' + $percent + ',"resets_at":' + $soon.ToUnixTimeSeconds() + '}}}'
        $output = if ($shell -eq 'Git Bash') { $json | & "$env:ProgramFiles\Git\bin\bash.exe" -c $command } else { $json | powershell -NoProfile -Command $command }
        if ("$output".Trim() -ne 'mine') { throw "${shell}에서 원래 statusline이 나오지 않음: $output" }
        Wait-Text $widgetTitle "사용 $percent%" 5
        Start-Sleep 1
    }
    # 한도를 다 쓴 뒤 다음 기간이 시작된 것처럼 보낸다. 알림은 아래에서 확인한다.
    foreach ($case in @(100, 0), @(3, 5)) {
        $percent, $hours = $case
        '{"rate_limits":{"five_hour":{"used_percentage":' + $percent + ',"resets_at":' + $soon.AddHours($hours).ToUnixTimeSeconds() + '}}}' | powershell -NoProfile -Command $command | Out-Null
        Wait-Text $widgetTitle "사용 $percent%" 5
        Start-Sleep 1
    }
    if ($command -match ' .*usage-bridge') { throw "경로에 공백이 있음: $command" }
    Press $settingsTitle '연결 해제'
    Wait-For 5 '원래 명령으로 복원' { (Get-Content $claudeSettings -Raw | ConvertFrom-Json).statusLine.command -eq 'echo mine' } | Out-Null
    Wait-For 5 'usage-bridge 사본 삭제' { -not (Test-Path "$data\usage-bridge.exe") } | Out-Null
    $command
}
Check '사용률, 초기화, 7일 한도 하루 전 알림이 Windows 알림 센터에 도착' {
    # 알림 목록은 Windows PowerShell에서만 바로 읽을 수 있다.
    $read = {
        powershell -NoProfile -Command @'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('dev.ai-usage-widget.desktop') | ForEach-Object { $_.Content.InnerText }
'@ 2>&1 | Out-String
    }
    try { Wait-For 10 '알림 세 가지' { $toasts = & $read; $toasts -match 'Claude Code 사용률' -and $toasts -match '5시간 한도 · 사용 100% → 3%' -and $toasts -match 'Claude Code 7일 한도가 하루 안에 초기화됩니다' } | Out-Null }
    catch { throw "$($_.Exception.Message): $((& $read) -replace '\s+', ' ')" }
}
Check '초기화되면 텔레그램으로 한 번 알리고, 해제하면 토큰을 지움' {
    $reset = { @(Phone-Log | Where-Object { $_ -eq "/bot$botToken/sendMessage now chat_id=42&text=Claude Code 5시간 한도가 초기화됐습니다" }).Count }
    Wait-For 10 '초기화 소식' { (& $reset) -gt 0 } | Out-Null
    Start-Sleep 2
    if ((& $reset) -ne 1) { throw "$(& $reset)번 보냄" }
    Expand $settingsTitle '최근 알림'
    Wait-Text $settingsTitle '5시간 한도 · 사용 100% → 3%'
    Wait-Text $settingsTitle '휴대폰으로도 보냄'
    New-Item -ItemType File $botAsked | Out-Null
    Wait-For 10 '사용량 답장' { Phone-Log | Where-Object { $_.StartsWith("/bot$botToken/sendMessage now chat_id=42&text=Claude Code · ") } } | Out-Null
    if (-not (Phone-Log | Where-Object { $_ -match '^- 5시간: 사용 \d+%' })) { throw "답한 사용량이 다름: $(Phone-Log)" }
    Assert-NotInFiles $botToken
    Press $settingsTitle '텔레그램 연결 해제'
    Wait-For 10 '자격 증명 삭제' { -not (Stored-Secret 'telegram') } | Out-Null
    Wait-For 5 '연결 해제 저장' { -not (Settings).telegramBot } | Out-Null
    Switch-Box $settingsTitle '초기화를 휴대폰으로도 알림'
    Wait-For 5 '끄기 저장' { -not (Settings).phoneAlerts } | Out-Null
}
Check '닫으면 숨고, 다시 실행하면 나타남' {
    [Win]::PostMessage((Window $widgetTitle), 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Wait-For 5 '위젯 숨김' { [Win]::Find($widgetTitle) -eq [IntPtr]::Zero } | Out-Null
    if ($script:process.HasExited) { throw '앱이 끝남' }
    (Start-App).WaitForExit(10000) | Out-Null
    Window $widgetTitle | Out-Null
}
Check '다시 켜도 옮긴 자리' {
    Stop-App
    $script:process = Start-App
    $window = Window $widgetTitle 30
    Start-Sleep 3
    $rect = [Win]::Rect($window)
    if ($rect.L -ne $moved.L -or $rect.T -ne $moved.T) { throw "$($moved.L),$($moved.T) 대신 $($rect.L),$($rect.T)" }
    "$($rect.L),$($rect.T)"
}
Check '이전 버전을 제거하고 설치해도 자동 시작이 유지됨' {
    $label = '로그인할 때 자동으로 시작'
    Press $widgetTitle '설정'
    Switch-Box $settingsTitle $label
    $entry = Wait-For 5 '레지스트리 등록' { Autostart-Entry }
    # 관리자 권한이 없는 보통 사용자의 등록으로 바꾼다. 제거 프로그램은 이것만 지운다.
    Set-ItemProperty "HKCU:\$runKey" $entry.Name $entry.Value
    Remove-ItemProperty "HKLM:\$runKey" $entry.Name
    Stop-App
    # 설치 프로그램이 "설치하기 전에 제거하기"를 골랐을 때 하는 일이다.
    Start-Process "$installed\uninstall.exe" "/S _?=$installed" -Wait
    if (Test-Path $app) { throw '제거되지 않음' }
    if (Autostart-Entry) { throw '제거해도 등록이 남아 있어 되살리는지 볼 수 없음' }
    Start-Process $Installer '/S' -Wait
    $script:process = Start-App
    Window $widgetTitle 40 | Out-Null
    Wait-For 10 '등록을 되살림' { Autostart-Entry } | Out-Null

    # 사용자가 끈 것은 되살리지 않는다.
    Press $widgetTitle '설정'
    Switch-Box $settingsTitle $label
    Wait-For 5 '레지스트리 해제' { -not (Autostart-Entry) } | Out-Null
    Stop-App
    $script:process = Start-App
    Window $widgetTitle 40 | Out-Null
    Start-Sleep 2
    if (Autostart-Entry) { throw '끈 자동 시작을 되살림' }
}
Check '크기가 여러 번 바뀐 뒤의 모서리' {
    foreach ($size in '크게', '작게', '보통') {
        if ([Win]::Find($settingsTitle) -eq [IntPtr]::Zero) { Press $widgetTitle '설정' }
        Move-SettingsAside
        $choice = Element $settingsTitle '크기' 'ComboBox'
        $choice.SetFocus()
        [Windows.Forms.SendKeys]::SendWait($size.Substring(0, 1))
        Start-Sleep 2
        Test-Transparency "size-$size"
    }
}
function Close-Settings {
    $window = [Win]::Find($settingsTitle)
    if ($window -eq [IntPtr]::Zero) { return }
    [Win]::PostMessage($window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Wait-For 5 '설정 창 닫힘' { [Win]::Find($settingsTitle) -eq [IntPtr]::Zero } | Out-Null
}
Check '그래프를 접으면 창이 줄고 펼치면 돌아옴' {
    $height = { $rect = [Win]::Rect((Window $widgetTitle)); $rect.B - $rect.T }
    $full = & $height
    $trend = { (Element $widgetTitle 'Claude Code 그래프' 'Button').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern) }
    (& $trend).Collapse()
    Wait-For 10 '창이 줄어듦' { (& $height) -lt $full } | Out-Null
    $folded = & $height
    if ((Settings).collapsedTrends -notcontains 'claude-code') { throw '접은 상태가 저장되지 않음' }
    (& $trend).Expand()
    Wait-For 10 '창이 돌아옴' { (& $height) -eq $full } | Out-Null
    "$full -> $folded -> $full"
}
Check '가로 배치는 화면 안에서 펼쳐지고, 세로로 바꾸면 원래 자리' {
    $before = [Win]::Rect((Window $widgetTitle))
    Choose '배치' '가'
    Wait-For 10 '너비가 늘어남' { $rect = [Win]::Rect((Window $widgetTitle)); $rect.R - $rect.L -ge 640 } | Out-Null
    # 위젯이 설정 창 위로 펼쳐지면 모서리에 자홍색 대신 설정 창이 비친다.
    Close-Settings
    Start-Sleep 1
    Test-Transparency 'layout-horizontal'
    $wide = [Win]::Rect((Window $widgetTitle))
    $area = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    if ($wide.L -lt $area.Left -or $wide.R -gt $area.Right) { throw "화면 밖으로 나감: $($wide.L)~$($wide.R)" }
    Choose '배치' '세'
    Wait-For 10 '원래 크기와 자리' { $rect = [Win]::Rect((Window $widgetTitle)); "$($rect.L),$($rect.T),$($rect.R)" -eq "$($before.L),$($before.T),$($before.R)" } | Out-Null
    "$($before.L)~$($before.R) -> $($wide.L)~$($wide.R) -> $($before.L)~$($before.R)"
}
# 자홍색 화면이 작업 표시줄까지 덮고 있으므로 먼저 치운다.
Stop-Process $backdrop -Force -ErrorAction SilentlyContinue
Check '최소화하면 숨고, 트레이 아이콘에 마우스를 올린 동안만 보임' {
    # 새 아이콘은 ^ 안에 숨어 있다. 사용자가 작업 표시줄로 끌어낸 것과 같은 상태로 만든다.
    Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' -ErrorAction SilentlyContinue |
        Where-Object { (Get-ItemProperty $_.PSPath).ExecutablePath -match 'ai-usage-widget' } |
        ForEach-Object { Set-ItemProperty $_.PSPath IsPromoted 1 }
    # 숨은 아이콘의 자리를 물으면 ^의 자리가 나온다. 작업 표시줄로 나올 때까지 기다린다.
    Start-Sleep 4
    [Win]::Move(10, 10)
    $before = [Win]::Rect((Window $widgetTitle))
    $hidden = { [Win]::Find($widgetTitle) -eq [IntPtr]::Zero }
    Press $widgetTitle '최소화'
    Wait-For 5 '위젯 숨김' $hidden | Out-Null
    if ((Settings).visible) { throw '최소화한 상태가 저장되지 않음' }
    Close-Settings
    # 다른 창에 글을 쓰던 중에 위젯이 포커스를 뺏는지 본다.
    $typing = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList '-NoProfile', '-Command', @'
"Add-Type -AssemblyName System.Windows.Forms; $f = [Windows.Forms.Form]@{ Text = 'typing'; TopMost = $true; StartPosition = 'Manual'; Left = 60; Top = 60 }; $f.Controls.Add([Windows.Forms.TextBox]@{ Dock = 'Top' }); [Windows.Forms.Application]::Run($f)"
'@
    $form = [Win]::Rect((Window 'typing' 30))
    [Win]::Move([int](($form.L + $form.R) / 2), $form.T + 45); Start-Sleep -Milliseconds 200
    [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Wait-For 5 '글 쓰는 창이 포커스를 받음' { [Win]::Foreground() -eq $typing.Id } | Out-Null
    $icon = Wait-For 10 '트레이 아이콘' { $rect = [Win]::TrayIcon($script:process.Id); if ($rect.R -gt $rect.L) { $rect } }
    $x = [int](($icon.L + $icon.R) / 2); $y = [int](($icon.T + $icon.B) / 2)
    $hover = { foreach ($step in -2..2) { [Win]::Move($x + $step, $y); Start-Sleep -Milliseconds 40 } }
    & $hover
    try { Wait-For 5 '마우스를 올리면 위젯이 나타남' { [Win]::Find($widgetTitle) } | Out-Null }
    catch {
        # 아래의 시험은 위젯이 떠 있어야 할 수 있다. 두 번째로 실행하면 다시 나타난다.
        $reason = $_.Exception.Message
        (Capture 'peek-failed').Dispose()
        (Start-App).WaitForExit(10000) | Out-Null
        throw "$reason (아이콘 $($icon.L),$($icon.T)~$($icon.R),$($icon.B))"
    }
    Start-Sleep 1
    (Capture 'peek').Dispose()
    $peek = [Win]::Rect((Window $widgetTitle))
    if ($peek.B -gt $icon.T -or $peek.R -lt $icon.L) { throw "아이콘 옆이 아님: $($peek.L),$($peek.T)~$($peek.R),$($peek.B)" }
    if ([Win]::Foreground() -ne $typing.Id) { throw "글 쓰던 창이 포커스를 잃음: $([Win]::ForegroundName())" }
    Stop-Process $typing -Force
    # 위젯으로 마우스를 옮겨도 남아 있고, 치우면 숨는다.
    [Win]::Move($peek.L + 100, $peek.B - 30)
    Start-Sleep 2
    if (& $hidden) { throw '위젯 위에 마우스가 있는데 숨음' }
    [Win]::Move(10, 10)
    Wait-For 5 '마우스를 치우면 숨음' $hidden | Out-Null
    & $hover
    Press $widgetTitle '계속 보이기'
    [Win]::Move(10, 10)
    Start-Sleep 2
    $after = [Win]::Rect((Window $widgetTitle))
    if ($after.L -ne $before.L -or $after.T -ne $before.T) { throw "원래 자리 $($before.L),$($before.T) 대신 $($after.L),$($after.T)" }
    "아이콘 $($icon.L),$($icon.T), 잠깐 뜬 자리 $($peek.L),$($peek.T)"
}
Check '메모리와 유휴 CPU' {
    Start-Sleep 5
    $before = (Family | Measure-Object CPU -Sum).Sum
    Start-Sleep 15
    $family = Family
    $cpu = ((Family | Measure-Object CPU -Sum).Sum - $before) / 15 * 100
    "프로세스 $($family.Count)개, 전용 메모리 $([math]::Round(($family | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB))MB, CPU $([math]::Round($cpu, 1))%"
}
# 가짜 CLI를 치우고 실제 설치 프로그램을 내려받아 설치한다. 로그인은 브라우저를 여는 데까지만 하고 취소한다.
Check '공식 프로그램을 설치하고 로그인 창을 연 뒤 취소' {
    $folders.GetEnumerator() | ForEach-Object { Remove-Item "$($_.Value)\$($_.Key).cmd" }
    # 앞에서 statusline으로 보낸 값이 남아 있으면 CLI가 없어도 그 값을 보여준다.
    Remove-Item "$data\statusline\*.json" -ErrorAction SilentlyContinue
    if ([Win]::Find($settingsTitle) -eq [IntPtr]::Zero) { Press $widgetTitle '설정' }
    Press $widgetTitle '지금 새로고침'
    $count = { param($name) @(Elements $settingsTitle | Where-Object { $_.Current.Name -match $name -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' }).Count }
    $tools = [ordered]@{ 'Claude Code' = "$env:USERPROFILE\.local\bin\claude.exe"; 'ChatGPT · Codex' = "$env:LOCALAPPDATA\Programs\OpenAI\Codex\bin\codex.exe" }
    try { Wait-For 30 '설치 단추 두 개' { (& $count '설치하고 로그인$') -eq 2 } | Out-Null }
    catch { throw "$($_.Exception.Message): $(Text $settingsTitle)" }
    (Capture 'connect-before').Dispose()
    [Win]::WatchConsoles()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    # 설정을 거치지 않고 위젯에서 바로 연결한다. 진행 상태는 설정에서도 보인다.
    $tools.Keys | ForEach-Object { Press $widgetTitle "$_ 설치하고 로그인" }
    try { Wait-For 240 '두 도구의 로그인 안내' { (& $count '취소$') -eq 2 -and (Text $settingsTitle) -notmatch '확인하는 중|설치하는 중' } | Out-Null }
    catch { throw "$($_.Exception.Message): $(Text $settingsTitle)" }
    $seconds = [math]::Round($clock.Elapsed.TotalSeconds)
    $missing = $tools.Values | Where-Object { -not (Test-Path $_) }
    if ($missing) { throw "없는 파일: $($missing -join ', ')" }
    Start-Sleep 3
    (Capture 'connect-sign-in').Dispose()
    $seen = [Win]::Consoles()
    if ($seen) { throw "나타난 창: $($seen -join ', ')" }
    $tools.Keys | ForEach-Object { Press $settingsTitle "$_ 취소" }
    Wait-For 40 '취소한 뒤 로그인 단추 두 개' { (& $count '^(Claude Code|ChatGPT · Codex) 로그인$') -eq 2 } | Out-Null
    Wait-For 20 '로그인 명령 종료' { -not (Get-Process claude, codex -ErrorAction SilentlyContinue) } | Out-Null
    "${seconds}초"
}
# 방금 설치한 진짜 claude.exe를 데스크톱 앱이 두는 자리로 옮겨 본다.
Check '데스크톱 앱에 든 프로그램을 찾음' {
    $installedCli = "$env:USERPROFILE\.local\bin\claude.exe"
    $away = "$Out\claude-away.exe"
    $inApp = "$env:LOCALAPPDATA\Claude-Data\claude_smoke\claude-code\9.9.9\0a1b2c\claude.exe"
    New-Item -ItemType Directory -Force (Split-Path $inApp) | Out-Null
    try {
        Move-Item $installedCli $away
        Press $widgetTitle '지금 새로고침'
        Wait-For 30 'Claude 설치 단추' { Elements $settingsTitle | Where-Object { $_.Current.Name -eq 'Claude Code 설치하고 로그인' } } | Out-Null
        Move-Item $away $inApp
        Press $widgetTitle '지금 새로고침'
        Wait-For 30 'Claude 로그인 단추' { Elements $settingsTitle | Where-Object { $_.Current.Name -eq 'Claude Code 로그인' } } | Out-Null
    }
    finally {
        Remove-Item $away -ErrorAction SilentlyContinue
        Remove-Item "$env:LOCALAPPDATA\Claude-Data\claude_smoke" -Recurse -Force -ErrorAction SilentlyContinue
    }
}
Check '제거' {
    Stop-Process $script:process -Force
    Start-Sleep 2
    Start-Process "$installed\uninstall.exe" '/S' -Wait
    Wait-For 20 '설치 폴더 삭제' { -not (Test-Path $app) } | Out-Null
}

Stop-Job $phoneServer
$table = @('| 결과 | 항목 | 내용 |', '|---|---|---|') + ($results | ForEach-Object { "| $($_.결과) | $($_.항목) | $($_.내용) |" })
$table | Set-Content "$Out\result.md"
if ($env:GITHUB_STEP_SUMMARY) { $table | Add-Content $env:GITHUB_STEP_SUMMARY }
$failed = @($results | Where-Object 결과 -EQ '실패').Count
Write-Host "결과: 통과 $($results.Count - $failed), 실패 $failed"
exit [int]($failed -gt 0)
