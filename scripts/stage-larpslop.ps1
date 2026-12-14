# Puts LARPSLOP in one folder that runs as it is: <out>\LARPSLOP\ with the launcher, larp.exe and what larp.exe needs
# beside it. Nothing is built or downloaded, and nothing is started; every file comes from a build already made.
#
#   .\scripts\stage-larpslop.ps1                                  ->  <target>\stage\LARPSLOP\
#   .\scripts\stage-larpslop.ps1 -Out <folder> -Saves <folder>    ->  <folder>\LARPSLOP\, a save placed with it
#
#   LARPSLOP\larpslop.exe                  <target>\launcher\larpslop.exe (launcher\build-launcher.ps1)
#   LARPSLOP\larp.exe                      <target>\release\larp.exe (cargo build --release)
#   LARPSLOP\D3D12\D3D12Core.dll           <target>\release\D3D12\: the D3D12 runtime larp.exe makes its device with
#   LARPSLOP\D3D12\d3d12SDKLayers.dll      (apps\larp\src\agility.rs: the package Microsoft.Direct3D.D3D12 1.620.2
#                                          on nuget.org, its build\native\bin\x64, put beside larp.exe by hand)
#   LARPSLOP\fsr\amd_fidelityfx_*_dx12.dll <target>\release\fsr\: AMD's FidelityFX runtime for FSR upscaling and frame
#   LARPSLOP\fsr\license.md                generation (crates\larp-gpu\src\ffx.rs looks in fsr\ beside larp.exe first):
#                                          the signed loader, upscaler and framegeneration DLLs of AMD's FidelityFX SDK
#                                          (github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK, Kits\FidelityFX\signedbin)
#                                          and its Kits\FidelityFX\docs\license.md, the notice they are passed on with;
#                                          put beside larp.exe by hand
#   LARPSLOP\xess\libxess.dll              <target>\release\xess\: Intel's XeSS runtime for XeSS upscaling
#   LARPSLOP\xess\libxess_fg.dll           (crates\larp-gpu\src\xess.rs looks in xess\ beside larp.exe first), and
#   LARPSLOP\xess\libxell.dll              for XeSS frame generation its swap chain library and the latency library
#   LARPSLOP\xess\LICENSE.txt              it needs (crates\larp-gpu\src\xefg.rs, the same folder): the signed DLLs
#   LARPSLOP\xess\third-party-programs.txt of Intel's XeSS SDK 3.0.2 (github.com/intel/xess, bin), unmodified, with
#                                          its LICENSE.txt, the Intel Simplified Software License they are passed on
#                                          with, and its third-party-programs.txt notices; put beside larp.exe by hand
#   LARPSLOP\SDL3.dll                      <target>\release\SDL3.dll: SDL 3.4.22, from which larp reads the pads
#   LARPSLOP\SDL3-LICENSE.txt              (crates\larp-hle\src\modules\gameinput\sdl.rs loads it from larp.exe's
#                                          folder; without it only XInput's pads, no DualShock 4 or DualSense): the
#                                          SDL3.dll of SDL3-3.4.22-win32-x64.zip (github.com/libsdl-org/SDL, release
#                                          release-3.4.22) and its LICENSE.txt, renamed, the zlib license it is passed
#                                          on with; put beside larp.exe by hand
#   LARPSLOP\shader-replace\             <repo>\target\shader-replace: larp's build writes it there whatever the
#                                          target folder is; larp.exe does not run without it
#   LARPSLOP\LICENSE, LARPSLOP\README.md   the repository's
#   LARPSLOP\saves\                        -Saves <folder>: a save the launcher places before the first start (only
#                                          when the player has no saves of their own)
#
# <target> is -Target, else $env:CARGO_TARGET_DIR when it is set, else <repo>\target. A file missing: nothing is
# staged, the script says which and ends with code 1. An earlier stage in <out>\LARPSLOP is replaced; a folder there
# that is not one (no larpslop.exe in it) is left alone, and the script ends with code 1.
param([string]$Target, [string]$ShaderReplace, [string]$Out, [string]$Saves)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
if (-not $Target) { $Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' } }
if (-not $ShaderReplace) { $ShaderReplace = Join-Path $repo 'target\shader-replace' }
if (-not $Out) { $Out = Join-Path $Target 'stage' }
$release = Join-Path $Target 'release'

# ---- what goes in: (where it comes from, where it goes in LARPSLOP\, what makes it) ----
$files = @(
    @((Join-Path $Target 'launcher\larpslop.exe'), 'larpslop.exe', 'launcher\build-launcher.ps1 makes it'),
    @((Join-Path $release 'larp.exe'), 'larp.exe', 'cargo build --release makes it'),
    @((Join-Path $release 'D3D12\D3D12Core.dll'), 'D3D12\D3D12Core.dll', 'from the package Microsoft.Direct3D.D3D12 1.620.2'),
    @((Join-Path $release 'D3D12\d3d12SDKLayers.dll'), 'D3D12\d3d12SDKLayers.dll', 'from the package Microsoft.Direct3D.D3D12 1.620.2'),
    @((Join-Path $release 'fsr\amd_fidelityfx_loader_dx12.dll'), 'fsr\amd_fidelityfx_loader_dx12.dll', 'from AMD''s FidelityFX SDK, Kits\FidelityFX\signedbin'),
    @((Join-Path $release 'fsr\amd_fidelityfx_upscaler_dx12.dll'), 'fsr\amd_fidelityfx_upscaler_dx12.dll', 'from AMD''s FidelityFX SDK, Kits\FidelityFX\signedbin'),
    @((Join-Path $release 'fsr\amd_fidelityfx_framegeneration_dx12.dll'), 'fsr\amd_fidelityfx_framegeneration_dx12.dll', 'from AMD''s FidelityFX SDK, Kits\FidelityFX\signedbin'),
    @((Join-Path $release 'fsr\license.md'), 'fsr\license.md', 'AMD''s FidelityFX SDK, Kits\FidelityFX\docs\license.md'),
    @((Join-Path $release 'xess\libxess.dll'), 'xess\libxess.dll', 'from Intel''s XeSS SDK 3.0.2, bin'),
    @((Join-Path $release 'xess\libxess_fg.dll'), 'xess\libxess_fg.dll', 'from Intel''s XeSS SDK 3.0.2, bin'),
    @((Join-Path $release 'xess\libxell.dll'), 'xess\libxell.dll', 'from Intel''s XeSS SDK 3.0.2, bin'),
    @((Join-Path $release 'xess\LICENSE.txt'), 'xess\LICENSE.txt', 'Intel''s XeSS SDK 3.0.2, LICENSE.txt'),
    @((Join-Path $release 'xess\third-party-programs.txt'), 'xess\third-party-programs.txt', 'Intel''s XeSS SDK 3.0.2, third-party-programs.txt'),
    @((Join-Path $release 'SDL3.dll'), 'SDL3.dll', 'from SDL''s SDL3-3.4.22-win32-x64.zip'),
    @((Join-Path $release 'SDL3-LICENSE.txt'), 'SDL3-LICENSE.txt', 'the LICENSE.txt of SDL''s SDL3-3.4.22-win32-x64.zip, renamed'),
    @((Join-Path $repo 'LICENSE'), 'LICENSE', 'the repository''s'),
    @((Join-Path $repo 'README.md'), 'README.md', 'the repository''s')
)
$missing = New-Object System.Collections.Generic.List[string]
foreach ($f in $files) { if (-not (Test-Path -LiteralPath $f[0] -PathType Leaf)) { $missing.Add("$($f[1]): not at $($f[0]) ($($f[2]))") } }
if (-not (Test-Path -LiteralPath $ShaderReplace -PathType Container)) { $missing.Add("shader-replace\: no folder at $ShaderReplace (larp's build writes it; -ShaderReplace names another)") }
elseif (@(Get-ChildItem -LiteralPath $ShaderReplace -Recurse -File).Count -eq 0) { $missing.Add("shader-replace\: $ShaderReplace has no files") }
if ($Saves) {
    if (-not (Test-Path -LiteralPath $Saves -PathType Container)) { $missing.Add("saves\: no folder at $Saves (-Saves)") }
    elseif (@(Get-ChildItem -LiteralPath $Saves -Recurse -File).Count -eq 0) { $missing.Add("saves\: $Saves has no files (-Saves)") }
}
if ($missing.Count -gt 0) {
    Write-Host 'Nothing staged. Missing:'
    foreach ($m in $missing) { Write-Host "  $m" }
    exit 1
}

# ---- the folder: a new one, or an earlier stage replaced ----
$stage = Join-Path $Out 'LARPSLOP'
if (Test-Path -LiteralPath $stage) {
    if (-not (Test-Path -LiteralPath (Join-Path $stage 'larpslop.exe') -PathType Leaf)) {
        Write-Host "Nothing staged: $stage is there and is not a staged LARPSLOP (no larpslop.exe in it). Move it, or name another -Out."
        exit 1
    }
    Remove-Item -LiteralPath $stage -Recurse -Force
}
New-Item -ItemType Directory -Force (Join-Path $stage 'D3D12') | Out-Null
New-Item -ItemType Directory -Force (Join-Path $stage 'fsr') | Out-Null
New-Item -ItemType Directory -Force (Join-Path $stage 'xess') | Out-Null
foreach ($f in $files) { Copy-Item -LiteralPath $f[0] -Destination (Join-Path $stage $f[1]) }
Copy-Item -LiteralPath $ShaderReplace -Destination (Join-Path $stage 'shader-replace') -Recurse
if ($Saves) { Copy-Item -LiteralPath $Saves -Destination (Join-Path $stage 'saves') -Recurse }

# ---- what it holds (numbers as 1,234,567 whatever the PC's own format) ----
$inv = [Globalization.CultureInfo]::InvariantCulture
$stageFull = (Resolve-Path -LiteralPath $stage).Path
$all = @(Get-ChildItem -LiteralPath $stageFull -Recurse -File)
$sum = ($all | Measure-Object -Property Length -Sum).Sum
Write-Host "Staged $stageFull"
foreach ($f in $files) {
    $item = Get-Item -LiteralPath (Join-Path $stageFull $f[1])
    Write-Host ([string]::Format($inv, '  {0,-44} {1,12:N0} bytes', $f[1], $item.Length))
}
$dirs = @('shader-replace')
if ($Saves) { $dirs += 'saves' }
foreach ($d in $dirs) {
    $in = @(Get-ChildItem -LiteralPath (Join-Path $stageFull $d) -Recurse -File)
    $word = if ($in.Count -eq 1) { 'file' } else { 'files' }
    Write-Host ([string]::Format($inv, '  {0,-44} {1,12:N0} bytes in {2} {3}', ($d + '\'), ($in | Measure-Object -Property Length -Sum).Sum, $in.Count, $word))
}
Write-Host ([string]::Format($inv, '  {0} files, {1:N1} MB in all', $all.Count, ($sum / 1MB)))
