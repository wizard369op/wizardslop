# Shoots the launcher's page in each of its states: ui\index.html with ui\preview.js standing in for larpslop.exe, in
# headless Microsoft Edge (or Google Chrome), software drawing only (--disable-gpu: the graphics card is left alone).
# Starts no game, no larp.exe and no larpslop.exe; nothing is built.
#
#   .\launcher\shoot-page.ps1 -Out <folder>                          every state at 1280 x 800, a few at 1024 x 700
#   .\launcher\shoot-page.ps1 -Out <folder> -States ready,crash      only those (each at 1280 x 800)
#   .\launcher\shoot-page.ps1 -Out <folder> -States ready -Narrow    those at 1280 x 800 and at 1024 x 700
#
# Each picture is <state>.png (<state>-1024.png at 1024 x 700). The page is opened as index.html#<state>,still: the
# states are preview.js's list, ",still" stops the motion so a picture is the same each time.
param([Parameter(Mandatory)][string]$Out, [string[]]$States, [int]$Wait = 2500, [switch]$Narrow)
$ErrorActionPreference = 'Stop'
$page = Join-Path $PSScriptRoot 'ui\index.html'

$all = @(
    'first-start', 'first-wrong', 'first-found', 'first-offered', 'checking', 'rechecking', 'cant-run', 'cant-fixable', 'should',
    'should-warn', 'ready', 'norelease', 'nofiles', 'larptree', 'clearing',
    'starting', 'starting-first', 'compiling-early', 'compiling', 'second-batch', 'running', 'ended', 'failed', 'crash',
    'crash-cpu', 'crash-vcrt', 'crash-os', 'crash-commit', 'crash-version', 'crash-files', 'crash-driver', 'crash-title',
    'crash-self', 'crash-panic', 'crash-abort', 'crash-oldgpu', 'crash-nodevice', 'crash-nomesh', 'crash-error', 'crash-code',
    'pc-should', 'pc-tested', 'pc-cant', 'pc-fixable', 'pc-checking', 'pc-unknown', 'pc-extras', 'pc-more', 'pc-win10',
    'pc-fixable-two', 'pc-rechecking', 'pc-files', 'pc-rdna2', 'pc-rdna4', 'pc-laptop', 'pc-laptop-s', 'pc-laptop-nos',
    'settings', 'settings-earlier', 'settings-display', 'settings-display-s', 'settings-display-nos', 'settings-display-extra', 'settings-display-more', 'settings-controls',
    'settings-controls-pad', 'settings-controls-capture', 'settings-controls-refused', 'settings-controls-conflict', 'settings-controls-nomouse',
    'settings-controls-running', 'settings-controls-error', 'settings-caches', 'settings-caches-max', 'settings-caches-memory', 'settings-caches-extra',
    'settings-caches-running', 'settings-advanced', 'settings-advanced-xt', 'settings-advanced-note', 'settings-about',
    'update-ready', 'update-dialog', 'update-running', 'update-out', 'updated', 'settings-about-ready', 'settings-about-downloading',
    'settings-about-error', 'settings-about-out', 'settings-about-source', 'settings-about-off',
    'log', 'log-crash', 'log-cap60', 'log-filtered', 'log-following', 'log-compiling', 'log-empty',
    'export', 'export-wait', 'export-done', 'export-failed', 'clear', 'clear-pipelines', 'stop',
    'import', 'import-wait', 'import-found', 'import-none', 'import-error', 'import-done', 'import-failed'
)
$small = @('first-start', 'ready', 'cant-run', 'compiling', 'crash', 'pc-should', 'pc-tested', 'pc-cant',
           'settings', 'settings-display', 'settings-caches', 'settings-advanced', 'settings-controls', 'settings-controls-pad',
           'settings-controls-capture', 'settings-controls-running', 'log', 'log-filtered', 'log-crash', 'export')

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

function Shoot([string]$state, [int]$w, [int]$h, [string]$file) {
    if (Test-Path $file) { Remove-Item $file }
    $a = @('--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run', '--no-default-browser-check',
           '--disable-extensions', '--force-device-scale-factor=1', "--user-data-dir=`"$profileDir`"",
           "--window-size=$w,$h", "--virtual-time-budget=$Wait", "--screenshot=`"$file`"", "$base#$state,still")
    $p = Start-Process -FilePath $browser -ArgumentList $a -PassThru -WindowStyle Hidden
    if (-not $p.WaitForExit(60000)) { try { $p.Kill() } catch { } }
    if (Test-Path $file) { Write-Host ("{0,-22} {1} x {2}  {3}" -f $state, $w, $h, $file) }
    else { Write-Host ("{0,-22} no picture" -f $state) }
}

# (-States a,b from pwsh -File arrives as one string)
$list = if ($States) { @($States | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ }) } else { $all }
foreach ($s in $list) { Shoot $s 1280 800 (Join-Path $Out "$s.png") }
if (-not $States) { foreach ($s in $small) { Shoot $s 1024 700 (Join-Path $Out "$s-1024.png") } }
elseif ($Narrow) { foreach ($s in $list) { Shoot $s 1024 700 (Join-Path $Out "$s-1024.png") } }
