# Shoots the launcher's page in each of its states: ui\index.html with ui\preview.js standing in for larpslop.exe, in
# headless Microsoft Edge (or Google Chrome), software drawing only (--disable-gpu: the graphics card is left alone).
# Starts no game, no larp.exe and no larpslop.exe; nothing is built.
#
#   .\launcher\shoot-page.ps1 -Out <folder>                          every state at 1280 x 800; the small list also at
#                                                                    1024 x 700, 1152 x 624 and 1024 x 582
#   .\launcher\shoot-page.ps1 -Out <folder> -States ready,crash      only those (each at 1280 x 800)
#   .\launcher\shoot-page.ps1 -Out <folder> -States ready -Narrow    those at 1280 x 800 and at 1024 x 700
#   .\launcher\shoot-page.ps1 -Out <folder> -States ready -Small     those at 1280 x 800 and the three smaller sizes
#   .\launcher\shoot-page.ps1 -Out <folder> -States ready -Sizes 960x500,1366x768    those at these sizes only
#   .\launcher\shoot-page.ps1 -Out <folder> -Sizes 960x500           every state at that size
#   -Jobs 4                                                          four browsers at a time (each its own profile)
#   -Text 130                                                        at that Text size (Settings, Game: 115 or 130)
#
# Each picture is <state>.png at 1280 x 800, <state>-1024.png at 1024 x 700, <state>-<w>x<h>.png at any other size
# (CSS px: the window's client area; 1152 x 624 is a 1080p laptop at 150 %, 1024 x 582 a 1366 x 768 one at 125 %);
# at another Text size its name ends in -t115 or -t130. The page is opened as index.html#<state>,still (",text=130"
# added for -Text): the states are preview.js's list, ",still" stops the motion so a picture is the same each time.
param([Parameter(Mandatory)][string]$Out, [string[]]$States, [int]$Wait = 2500, [switch]$Narrow, [switch]$Small,
      [string[]]$Sizes, [int]$Jobs = 1, [ValidateSet('100', '115', '130')][string]$Text = '100')
$ErrorActionPreference = 'Stop'
$page = Join-Path $PSScriptRoot 'ui\index.html'

$all = @(
    'first-start', 'first-wrong', 'first-found', 'first-offered', 'checking', 'rechecking', 'cant-run', 'cant-fixable', 'cant-vcrt',
    'cant-sm66', 'cant-sm66-other', 'cant-three', 'should', 'should-warn', 'ready', 'ready-notes', 'norelease', 'nofiles', 'larptree', 'clearing', 'moving', 'host-error',
    'starting', 'starting-first', 'compiling-early', 'compiling', 'second-batch', 'running', 'ended', 'failed', 'failed-backup',
    'failed-backup-details', 'failed-backup-settings', 'crash', 'crash-details',
    'crash-cpu', 'crash-vcrt', 'crash-os', 'crash-commit', 'crash-version', 'crash-files', 'crash-driver', 'crash-title',
    'crash-self', 'crash-panic', 'crash-abort', 'crash-oldgpu', 'crash-nodevice', 'crash-nomesh', 'crash-error', 'crash-code',
    'pc-should', 'pc-tested', 'pc-cant', 'pc-fixable', 'pc-checking', 'pc-unknown', 'pc-extras', 'pc-more', 'pc-win10',
    'pc-fixable-two', 'pc-rechecking', 'pc-files', 'pc-rdna2', 'pc-rdna4', 'pc-laptop', 'pc-laptop-s', 'pc-laptop-nos', 'pc-1909',
    'pc-over-settings', 'pc-over-settings-closed',
    'settings', 'settings-earlier', 'settings-game-backup-error', 'settings-game-moving',
    'settings-display', 'settings-display-s', 'settings-display-nos', 'settings-display-extra', 'settings-display-more',
    'settings-display-fsr4', 'settings-display-fg', 'settings-display-fg-dlss', 'settings-display-fg-xess', 'settings-controls',
    'settings-controls-pad', 'settings-controls-capture', 'settings-controls-refused', 'settings-controls-conflict', 'settings-controls-nomouse',
    'settings-controls-running', 'settings-controls-error', 'settings-caches', 'settings-caches-max', 'settings-caches-memory', 'settings-caches-extra',
    'settings-caches-running', 'settings-caches-zero', 'settings-caches-moving', 'settings-caches-elsewhere',
    'move-confirm', 'move-unfinished', 'move-stopped', 'move-refused', 'old-caches', 'old-caches-keep', 'old-caches-failed',
    'settings-advanced', 'settings-advanced-xt', 'settings-advanced-note', 'settings-advanced-updating', 'settings-advanced-safe', 'settings-about',
    'update-ready', 'update-dialog', 'update-notes', 'update-running', 'update-out', 'updated', 'settings-about-ready', 'settings-about-downloading',
    'settings-about-error', 'settings-about-out', 'settings-about-source', 'settings-about-off',
    'log', 'log-crash', 'log-cap60', 'log-filtered', 'log-following', 'log-compiling', 'log-empty', 'log-copy-failed', 'log-compare',
    'export', 'export-wait', 'export-stopped', 'export-done', 'export-failed', 'export-gone', 'clear', 'clear-pipelines', 'stop',
    'import', 'import-wait', 'import-found', 'import-none', 'import-error', 'import-done', 'import-failed',
    'saves-manage', 'saves-manage-empty', 'saves-read-wait', 'saves-read-stopped', 'saves-backup-wait', 'saves-backup-stopped', 'saves-backup-done', 'saves-backup-failed', 'saves-backup-moving', 'saves-manage-moving'
)
# (the states a small window is hardest on: home with long words, the drawers' first screens, the tallest dialogs)
$smallList = @('first-start', 'first-offered', 'ready', 'ready-notes', 'cant-run', 'cant-fixable', 'cant-sm66', 'cant-three', 'compiling', 'running', 'crash', 'crash-vcrt',
           'crash-cpu', 'crash-error', 'failed', 'larptree', 'pc-should', 'pc-tested', 'pc-cant', 'pc-more',
           'settings', 'settings-display', 'settings-display-more', 'settings-caches', 'settings-caches-elsewhere', 'settings-advanced',
           'settings-about', 'settings-controls', 'settings-controls-pad', 'settings-controls-capture', 'settings-controls-running',
           'settings-controls-error', 'log', 'log-filtered', 'log-crash', 'log-compare',
           'export', 'import-found', 'import-none', 'import-failed', 'update-dialog', 'update-notes', 'crash-details',
           'failed-backup-details', 'failed-backup-settings', 'saves-manage', 'move-confirm', 'old-caches')
$smallSizes = @('1024x700', '1152x624', '1024x582')

$browser = @(
    (Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application\msedge.exe'),
    (Join-Path $env:ProgramFiles 'Microsoft\Edge\Application\msedge.exe'),
    (Join-Path $env:ProgramFiles 'Google\Chrome\Application\chrome.exe'),
    (Join-Path $env:LOCALAPPDATA 'Google\Chrome\Application\chrome.exe')
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $browser) { throw 'Neither Microsoft Edge nor Google Chrome was found.' }

New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$profileDir = Join-Path $env:TEMP 'larpslop-shoot-profile'
$base = ([Uri](Resolve-Path $page).Path).AbsoluteUri
$hashTail = if ($Text -ne '100') { ",still,text=$Text" } else { ',still' }

# (-States a,b and -Sizes a,b from pwsh -File arrive as one string)
function Split-List($x) { @($x | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }
function Size-Of([string]$s) {
    if ($s -notmatch '^(\d{3,4})x(\d{3,4})$') { throw "Not a size: $s (write it as 1280x800)" }
    @([int]$Matches[1], [int]$Matches[2])
}
function File-Of([string]$state, [int]$w, [int]$h) {
    $tail = if ($w -eq 1280 -and $h -eq 800) { '' } elseif ($w -eq 1024 -and $h -eq 700) { '-1024' } else { "-${w}x${h}" }
    if ($Text -ne '100') { $tail += "-t$Text" }
    Join-Path $Out "$state$tail.png"
}

# what to shoot: [state, w, h, file]
$shots = New-Object System.Collections.Generic.List[object]
function Add-Shot([string]$state, [string]$size) { $wh = Size-Of $size; $shots.Add(@($state, $wh[0], $wh[1], (File-Of $state $wh[0] $wh[1]))) }
$list = if ($States) { Split-List $States } else { $all }
if ($Sizes) {
    $sz = Split-List $Sizes
    foreach ($s in $list) { foreach ($z in $sz) { Add-Shot $s $z } }
} else {
    foreach ($s in $list) { Add-Shot $s '1280x800' }
    if (-not $States) { foreach ($z in $smallSizes) { foreach ($s in $smallList) { Add-Shot $s $z } } }
    elseif ($Small) { foreach ($z in $smallSizes) { foreach ($s in $list) { Add-Shot $s $z } } }
    elseif ($Narrow) { foreach ($s in $list) { Add-Shot $s '1024x700' } }
}

# Up to $Jobs browsers at once, each with its own profile folder (one profile can't be shared by two browsers).
function Start-Shot($shot, [int]$slot) {
    $file = $shot[3]
    if (Test-Path $file) { Remove-Item $file }
    $prof = if ($slot -eq 0) { $profileDir } else { "$profileDir-$slot" }
    $a = @('--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run', '--no-default-browser-check',
           '--disable-extensions', '--force-device-scale-factor=1', "--user-data-dir=`"$prof`"",
           "--window-size=$($shot[1]),$($shot[2])", "--virtual-time-budget=$Wait", "--screenshot=`"$file`"", "$base#$($shot[0])$hashTail")
    @{ p = (Start-Process -FilePath $browser -ArgumentList $a -PassThru -WindowStyle Hidden); shot = $shot; slot = $slot; at = [DateTime]::UtcNow }
}
function Report($shot) {
    if (Test-Path $shot[3]) { Write-Host ("{0,-28} {1} x {2}  {3}" -f $shot[0], $shot[1], $shot[2], $shot[3]) }
    else { Write-Host ("{0,-28} {1} x {2}  no picture" -f $shot[0], $shot[1], $shot[2]) }
}
$Jobs = [Math]::Max(1, $Jobs)
$free = New-Object System.Collections.Generic.Queue[int]
for ($i = 0; $i -lt $Jobs; $i++) { $free.Enqueue($i) }
$running = New-Object System.Collections.Generic.List[object]
$next = 0
while ($next -lt $shots.Count -or $running.Count) {
    while ($next -lt $shots.Count -and $free.Count) { $running.Add((Start-Shot $shots[$next] $free.Dequeue())); $next++ }
    Start-Sleep -Milliseconds 100
    foreach ($r in $running.ToArray()) {
        $late = ([DateTime]::UtcNow - $r.at).TotalSeconds -gt 60
        if (-not $r.p.HasExited -and $late) { try { $r.p.Kill() } catch { } }
        if ($r.p.HasExited -or $late) { Report $r.shot; $free.Enqueue($r.slot); [void]$running.Remove($r) }
    }
}
