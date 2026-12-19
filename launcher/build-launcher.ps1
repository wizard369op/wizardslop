# Builds larpslop.exe, the LARPSLOP launcher, with the C# compiler of the .NET Framework that every Windows 10
# and 11 has (C# 5). Nothing is downloaded, and nothing of Microsoft's WebView2 SDK is used (src\WebView2.cs).
#
#   .\launcher\build-launcher.ps1              ->  <target>\launcher\larpslop.exe
#   .\launcher\build-launcher.ps1 -SelfTest    and then: the window's page made in a window that is never shown, checked
#                                              that it answers (needs the WebView2 runtime; starts no game, no larp.exe)
#   .\launcher\build-launcher.ps1 -UpdateTest  ->  <target>\launcher-updatetest\larpslop.exe: a test build whose updater
#                                              reads its releases from LARPSLOP_TEST_FEED (a local http folder) and takes
#                                              LARPSLOP_TEST_KEY's signatures (src\Update.cs). Never a release's build.
#
# <target> is $env:CARGO_TARGET_DIR when it is set, else the repository's target folder, so a launcher built from the
# source sits beside <target>\release\larp.exe. The version is the first line of launcher\VERSION.
# scripts\stage-larpslop.ps1 puts larpslop.exe in one folder with larp.exe and the files larp needs.
#
# Fonts: the page is set in Windows' own Segoe UI Variable (Display for the large type, Text for the rest) and
# Cascadia Mono. A font of your own (an OFL .woff2 and its OFL.txt) goes in launcher\ui\fonts with a fonts.css
# that names it as url('<file>.woff2'), and it is built into the program.
# -PrivateTest builds an offline, portable test launcher. -CatalogPath can point to the
# matching engine source when testing a launcher with an already-built engine.
param([switch]$SelfTest, [string]$Version, [switch]$UpdateTest, [switch]$PrivateTest, [string]$CatalogPath)
$ErrorActionPreference = 'Stop'
if ($PrivateTest -and $UpdateTest) { throw 'A private build cannot run the test updater.' }
$here = $PSScriptRoot
$repo = Split-Path $here
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' }
$out = Join-Path $target $(if ($UpdateTest) { 'launcher-updatetest' } elseif ($PrivateTest) { 'launcher-private' } else { 'launcher' })
$obj = Join-Path $out 'obj'
New-Item -ItemType Directory -Force $obj | Out-Null
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path $csc)) { throw "No C# compiler at $csc (the .NET Framework 4.x of Windows)." }
if (-not $Version) {
    $file = Join-Path $here 'VERSION'
    $Version = if (Test-Path $file) { (Get-Content $file -TotalCount 1).Trim() } else { '0.0' }
}
# (the updater compares versions as numbers: 1.2 or 1.2.3)
if ($Version -notmatch '^\d{1,6}\.\d{1,6}(\.\d{1,6})?$') { throw "The version '$Version' is not 1.2 or 1.2.3." }
$utf8 = New-Object System.Text.UTF8Encoding $false

# ---- 1. The page: one file, both stylesheets and app.js inlined, the preview parts left out, a strict content policy ----
$ui = Join-Path $here 'ui'
$html = [IO.File]::ReadAllText((Join-Path $ui 'index.html'), $utf8)
$html = [regex]::Replace($html, '<!--preview-->.*?<!--/preview-->\r?\n?', '', 'Singleline')
$css = [IO.File]::ReadAllText((Join-Path $ui 'app.css'), $utf8)
$art = [IO.File]::ReadAllText((Join-Path $ui 'midnight.css'), $utf8)
$js = [IO.File]::ReadAllText((Join-Path $ui 'app.js'), $utf8)
$fontsCss = ''
$fontsDir = Join-Path $ui 'fonts'
if (Test-Path (Join-Path $fontsDir 'fonts.css')) {
    # fonts.css names its files as url('<file>.woff2'); each becomes a data: URL
    $fontsCss = [IO.File]::ReadAllText((Join-Path $fontsDir 'fonts.css'), $utf8)
    $fontsCss = [regex]::Replace($fontsCss, "url\('([^']+\.woff2)'\)", {
        param($f)
        $bytes = [IO.File]::ReadAllBytes((Join-Path $fontsDir $f.Groups[1].Value))
        "url('data:font/woff2;base64," + [Convert]::ToBase64String($bytes) + "')"
    })
}
# (the four tags below are replaced as written: each must be there, and no other stylesheet or script, or the page is
#  built without its script, its styles or its policy and nothing says so)
$tags = '<meta charset="utf-8">', '<link rel="stylesheet" href="app.css">', '<link rel="stylesheet" href="midnight.css">', '<script src="app.js"></script>'
foreach ($t in $tags) { if (-not $html.Contains($t)) { throw "index.html has no $t for the build to fill in." } }
$rest = $html
foreach ($t in $tags) { $rest = $rest.Replace($t, '') }
if ($rest -match '(?i)<link\b|<script\b[^>]*\bsrc\s*=') { throw 'index.html links a stylesheet or a script that the build does not inline.' }
# (every icon asked for by name is drawn: a name ICON lacks makes an empty box)
$icons = [regex]::Match($js, '(?s)const ICON = \{(.*?)\n  \};')
if (-not $icons.Success) { throw 'app.js: no ICON table.' }
$drawn = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::Ordinal)
foreach ($m in [regex]::Matches($icons.Groups[1].Value, '(?m)^\s*(\w+):')) { [void]$drawn.Add($m.Groups[1].Value) }
$asked = @([regex]::Matches($js, "\bicon\('(\w+)'|\bic: '(\w+)'") | ForEach-Object { if ($_.Groups[1].Success) { $_.Groups[1].Value } else { $_.Groups[2].Value } }) +
         @([regex]::Matches($html, 'data-icon="(\w+)"') | ForEach-Object { $_.Groups[1].Value })
$undrawn = @($asked | Where-Object { -not $drawn.Contains($_) } | Sort-Object -Unique)
if ($undrawn.Count) { throw ('app.js asks for icons its ICON table does not draw: ' + ($undrawn -join ', ')) }
$csp = '<meta http-equiv="Content-Security-Policy" content="default-src ''none''; style-src ''unsafe-inline''; script-src ''unsafe-inline''; img-src data:; font-src data:">'
$html = $html.Replace('<meta charset="utf-8">', "<meta charset=""utf-8"">`n$csp")
$html = $html.Replace('<link rel="stylesheet" href="app.css">', "<style>`n$fontsCss`n$css`n</style>")
$html = $html.Replace('<link rel="stylesheet" href="midnight.css">', "<style>`n$art`n</style>")
$html = $html.Replace('<script src="app.js"></script>', "<script>`n$js`n</script>")
if ($html.Contains('src="preview.js"') -or $html.Contains('fonts.googleapis')) { throw 'The page still loads a preview part.' }
[IO.File]::WriteAllText((Join-Path $obj 'page.html'), $html, $utf8)

# ---- 2. The version, from launcher\VERSION: in the program, and in its file's version (Windows' Properties show it;
#      the updater reads it from a release's larpslop.exe before it takes the release) ----
$four = (@($Version.Split('.')) + @('0', '0', '0'))[0..3] -join '.'
[IO.File]::WriteAllText((Join-Path $obj 'Version.cs'),
    "[assembly: System.Reflection.AssemblyInformationalVersion(""$Version"")]`n" +
    "[assembly: System.Reflection.AssemblyFileVersion(""$four"")]`n" +
    "namespace LarpSlop { static class Build { public const string Version = ""$Version""; } }`n", $utf8)

# ---- 3. The icon: the mark (app.js MARK: a square with rounded corners, its top filled peach to pink and dripping)
#      on the page's ground, 16 to 256 px. The mark is drawn on a 32-unit grid; its outline (2 units wide, round the
#      26-unit square at 3,3) fills the icon, so one unit is a 28th of the icon. ----
Add-Type -AssemblyName System.Drawing
$sizes = 16, 20, 24, 32, 40, 48, 64, 256
function Rounded([single]$x, [single]$y, [single]$size, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90); $p.AddArc($x + $size - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $size - $d, $y + $size - $d, $d, $d, 0, 90); $p.AddArc($x, $y + $size - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    , $p
}
$peach = [System.Drawing.Color]::FromArgb(255, 0xff, 0xc5, 0x8f)
$pink = [System.Drawing.Color]::FromArgb(255, 0xff, 0x5c, 0x9a)
$pngs = foreach ($s in $sizes) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'; $g.PixelOffsetMode = 'HighQuality'
    $u = [single]($s / 28.0)
    # grid units to pixels: the outline's outer edge (unit 2) at the icon's edge
    $at = { param($v) [single](($v - 2) * $u) }
    $g.FillPath((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 0x08, 0x09, 0x18))), (Rounded 0 0 ([single]$s) ([single](9 * $u))))
    $g.SetClip((Rounded (& $at 3) (& $at 3) ([single](26 * $u)) ([single](8 * $u))))
    # the top and its two drips, each with the mark's gradient across its own box (as the svg's does)
    foreach ($r in @(@(0, 0, 32, 12.5), @(9, 8, 5, 14.5), @(19, 8, 4.2, 9))) {
        $box = New-Object System.Drawing.RectangleF (& $at $r[0]), (& $at $r[1]), ([single]($r[2] * $u)), ([single]($r[3] * $u))
        $fill = New-Object System.Drawing.Drawing2D.LinearGradientBrush $box, $peach, $pink, ([System.Drawing.Drawing2D.LinearGradientMode]::ForwardDiagonal)
        if ($r[1] -eq 0) { $g.FillRectangle($fill, $box) }
        else {
            # a drip: a bar with round ends (rx = half its width)
            $w2 = [single]($r[2] * $u); $drip = New-Object System.Drawing.Drawing2D.GraphicsPath
            $drip.AddArc($box.X, $box.Y, $w2, $w2, 180, 180); $drip.AddArc($box.X, $box.Bottom - $w2, $w2, $w2, 0, 180); $drip.CloseFigure()
            $g.FillPath($fill, $drip)
        }
    }
    $g.ResetClip()
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 0xf4, 0xf1, 0xec)), ([single](2 * $u))
    $g.DrawPath($pen, (Rounded (& $at 3) (& $at 3) ([single](26 * $u)) ([single](8 * $u))))
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    , $ms.ToArray()
}
$ico = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $ico
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $b = if ($s -ge 256) { 0 } else { $s }
    $w.Write([byte]$b); $w.Write([byte]$b); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32); $w.Write([uint32]$pngs[$i].Length); $w.Write([uint32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($p in $pngs) { $w.Write($p) }
$w.Flush()
[IO.File]::WriteAllBytes((Join-Path $obj 'LarpSlop.ico'), $ico.ToArray())

# ---- 3b. larp's switches, from crates\larp-gpu\src\catalog.rs (every LARP_ variable larp reads, with how it reads it
#      and its default): the Extra switches' notes say which a line names. Read only; written to obj\Catalog.cs. ----
$catalogRs = if ($CatalogPath) { (Resolve-Path -LiteralPath $CatalogPath).Path } else { Join-Path $repo 'crates\larp-gpu\src\catalog.rs' }
if (-not (Test-Path $catalogRs)) { throw "No $catalogRs (larp's switch catalog): the launcher is built from larp's source tree." }
$rs = [IO.File]::ReadAllText($catalogRs, $utf8)
$at = $rs.IndexOf('const SWITCHES: &[(&str, About)] = &[')
if ($at -lt 0) { throw 'catalog.rs: no SWITCHES table.' }
$rs = $rs.Substring($at, $rs.IndexOf("`n];", $at) - $at)
$str = 'r?"((?:[^"\\]|\\.)*)"'
$entries = New-Object System.Collections.Generic.List[string]
$cs = { param($t, $raw) if (-not $raw) { $t = $t.Replace('\"', '"').Replace('\\', '\') }; '@"' + $t.Replace('"', '""') + '"' }
foreach ($line in $rs -split "`n") {
    $l = $line.Trim()
    if ($l -match ('^(off|on)\("([A-Z0-9_]+)",\s*(\w+),\s*(r?)' + $str.Substring(2) + '\),?$')) {
        $entries.Add(('new Entry("LARP_{0}", "{1}", "{2}", {3})' -f $Matches[2], $Matches[3], $Matches[1], (& $cs $Matches[5] ($Matches[4] -eq 'r'))))
    } elseif ($l -match ('^value\("([A-Z0-9_]+)",\s*(r?)' + $str.Substring(2) + ',\s*(r?)' + $str.Substring(2) + '\),?$')) {
        $entries.Add(('new Entry("LARP_{0}", "Value", {1}, {2})' -f $Matches[1], (& $cs $Matches[3] ($Matches[2] -eq 'r')), (& $cs $Matches[5] ($Matches[4] -eq 'r'))))
    } elseif ($l -match ('^tuned\("([A-Z0-9_]+)",\s*(\w+),\s*(?:Runtime|Adapter|Memory),\s*"[^"]+",\s*(r?)' + $str.Substring(2) + '\),?$')) {
        $entries.Add(('new Entry("LARP_{0}", "{1}", "auto", {2}, true)' -f $Matches[1], $Matches[2], (& $cs $Matches[4] ($Matches[3] -eq 'r'))))
    } elseif ($l -match '^(off|on|value|tuned)\(') { throw "catalog.rs: a switch line not read: $l" }
}
# (a change of catalog.rs's form must not ship an empty table)
if ($entries.Count -lt 100) { throw "catalog.rs: only $($entries.Count) switches read (over 100 expected)." }
[IO.File]::WriteAllText((Join-Path $obj 'Catalog.cs'),
    "// Made by build-launcher.ps1 from crates\larp-gpu\src\catalog.rs; not edited by hand.`nnamespace LarpSlop {`n" +
    "    static partial class Catalog {`n        public static readonly Entry[] All = {`n            " +
    ($entries -join ",`n            ") + "`n        };`n    }`n}`n", $utf8)

# ---- 4. The program ----
$exe = Join-Path $out 'larpslop.exe'
$sources = @(Get-ChildItem (Join-Path $here 'src') -Filter *.cs | ForEach-Object FullName) + (Join-Path $obj 'Version.cs') + (Join-Path $obj 'Catalog.cs')
$args_ = @('/nologo', '/target:winexe', '/platform:x64', '/optimize+', '/debug-', '/utf8output', '/warn:4',
    "/out:$exe", "/win32icon:$(Join-Path $obj 'LarpSlop.ico')", "/win32manifest:$(Join-Path $here 'app.manifest')",
    "/resource:$(Join-Path $obj 'page.html'),LarpSlop.page.html",
    '/r:System.dll', '/r:System.Core.dll', '/r:System.Drawing.dll', '/r:System.Windows.Forms.dll', '/r:System.Web.Extensions.dll',
    '/r:System.Management.dll', '/r:System.Xml.dll', '/r:System.IO.Compression.dll')
if ($UpdateTest) { $args_ += '/define:UPDATETEST' }
if ($PrivateTest) { $args_ += '/define:PRIVATETEST' }
$args_ += $sources
& $csc @args_
if ($LASTEXITCODE -ne 0) { throw "csc ended with code $LASTEXITCODE" }
Write-Host ("Built {0} ({1:F0} KB), LARPSLOP {2}" -f $exe, ((Get-Item $exe).Length / 1KB), $Version)
if ($UpdateTest) { Write-Host 'This is an update TEST build: its updater takes LARPSLOP_TEST_FEED and LARPSLOP_TEST_KEY. Never ship it.' }

# ---- 5. The self-test ----
if ($SelfTest) {
    $result = Join-Path $obj 'selftest.txt'
    Remove-Item $result -ErrorAction SilentlyContinue
    $p = Start-Process -FilePath $exe -ArgumentList '--selftest', "`"$result`"" -Wait -PassThru -WindowStyle Hidden
    $text = if (Test-Path $result) { (Get-Content $result -Raw).Trim() } else { '(no result written)' }
    Write-Host "Self-test (exit $($p.ExitCode)): $text"
    exit $p.ExitCode
}
