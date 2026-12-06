# Signs a LARPSLOP release for the launcher's updater (launcher\src\Update.cs): writes <zip>.sig beside the zip, the
# signature in base64 (RSA, PKCS#1 v1.5, SHA-256) over the text "LARPSLOP <version> <the zip's SHA-256 in lowercase
# hex>". The launcher installs a release only with a .sig that its public key accepts, so upload both to the release.
#
#   pwsh -File scripts\sign-release.ps1 -Zip <folder>\LARPSLOP-<version>.zip -Key <private key .pem>
#
# The version is the zip's name's, and the zip must be one the launcher takes: every name in its LARPSLOP folder and
# one the launcher accepts (Update.Inside), larp.exe and a larpslop.exe that says it is that version, and that
# launcher a release build (not build-launcher.ps1 -UpdateTest, whose feed and key come from the environment: the
# players who installed it could never update again). The signature is checked with the public key(s) in
# launcher\src\Update.cs before the .sig is written, so a .sig the launcher would refuse is never made.
#
# The key: RSA, 3072 bits, PKCS#8 PEM, plain ("-----BEGIN PRIVATE KEY-----") or encrypted with a password
# ("-----BEGIN ENCRYPTED PRIVATE KEY-----"; the password is asked for, or read from -PasswordFile). Only the
# release's maker holds it, in no repository; -Key names it, else $env:LARPSLOP_SIGNING_KEY. Needs PowerShell 7
# (.NET's PEM import). To put a password on a plain key:
#   $r = [Security.Cryptography.RSA]::Create(); $r.ImportFromPem((Get-Content -Raw key.pem))
#   $r.ExportEncryptedPkcs8PrivateKeyPem((Read-Host -AsSecureString | ConvertFrom-SecureString -AsPlainText),
#     [Security.Cryptography.PbeParameters]::new('Aes256Cbc', 'SHA256', 600000)) | Set-Content key.enc.pem
# Copyright (C) 2026 the LARPSLOP contributors. GPL-3.0-or-later.
param([Parameter(Mandatory)][string]$Zip, [string]$Key = $env:LARPSLOP_SIGNING_KEY, [string]$PasswordFile)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'PowerShell 7 is needed (pwsh).' }
if (-not $Key) { throw 'No key: pass -Key <private key .pem> or set LARPSLOP_SIGNING_KEY.' }
$Zip = (Resolve-Path -LiteralPath $Zip).Path
$name = Split-Path $Zip -Leaf
if ($name -cnotmatch '^LARPSLOP-([0-9]{1,6}\.[0-9]{1,6}(\.[0-9]{1,6})?)\.zip$') { throw "The zip's name is not LARPSLOP-<version>.zip: $name" }
$version = $Matches[1]

# a name in the zip the launcher takes (Update.Inside): in the LARPSLOP folder, no part empty, "." or "..", none with
# a character Windows refuses or a space or dot at its end, none of the updater's own folders at the top
function Test-Name([string]$n) {
    if (-not $n.StartsWith('LARPSLOP/', [StringComparison]::Ordinal)) { return $false }
    $rel = $n.Substring(9)
    if ($rel.Length -eq 0) { return $true }
    $parts = $rel.TrimEnd('/') -split '/'
    if ($rel.EndsWith('/') -and $rel.Substring(0, $rel.Length - 1).EndsWith('/')) { return $false }
    foreach ($p in $parts) {
        if ($p.Length -eq 0 -or $p -eq '.' -or $p -eq '..' -or $p.IndexOfAny([char[]]':*?"<>|') -ge 0 -or $p.Contains([char]0) -or
            $p.EndsWith(' ') -or $p.EndsWith('.')) { return $false }
    }
    return -not $parts[0].StartsWith('.larpslop', [StringComparison]::OrdinalIgnoreCase)
}

# ---- the zip: what the launcher checks before it takes one (Update.Unpack) ----
Add-Type -AssemblyName System.IO.Compression
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('larpslop-sign-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
$stream = [IO.File]::OpenRead($Zip)
try {
    $archive = New-Object System.IO.Compression.ZipArchive $stream, ([System.IO.Compression.ZipArchiveMode]::Read)
    $names = @($archive.Entries | ForEach-Object { $_.FullName.Replace('\', '/') })
    $bad = @($names | Where-Object { -not (Test-Name $_) })
    if ($bad.Count -gt 0) { throw "The zip holds names the launcher does not take: $($bad -join ', ')" }
    foreach ($must in 'LARPSLOP/larpslop.exe', 'LARPSLOP/larp.exe') { if ($names -notcontains $must) { throw "The zip has no $must." } }
    New-Item -ItemType Directory $tmp | Out-Null
    $exe = Join-Path $tmp 'larpslop.exe'
    $entry = $archive.GetEntry('LARPSLOP/larpslop.exe')
    $in = $entry.Open(); $out = [IO.File]::Create($exe)
    try { $in.CopyTo($out) } finally { $out.Dispose(); $in.Dispose() }
    $says = (Get-Item $exe).VersionInfo.ProductVersion
    if ($says -ne $version) { throw "The zip's larpslop.exe says it is '$says', not $version (launcher\VERSION)." }
    # (an -UpdateTest build names its test feed's variable; a release build does not)
    # (the bytes as they are, one char each: a UTF-16 string in the exe may start at an odd offset)
    $hay = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe))
    $wide = [Text.Encoding]::Latin1.GetString([Text.Encoding]::Unicode.GetBytes('LARPSLOP_TEST_FEED'))
    if ($hay.Contains($wide, [StringComparison]::Ordinal) -or $hay.Contains('LARPSLOP_TEST_FEED', [StringComparison]::Ordinal)) {
        throw "The zip's larpslop.exe is a test build (build-launcher.ps1 -UpdateTest): build it again without -UpdateTest."
    }
    $archive.Dispose()
}
finally { $stream.Dispose(); if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force } }

# ---- the signature ----
$sha = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLowerInvariant()
$text = [Text.Encoding]::ASCII.GetBytes("LARPSLOP $version $sha")
$rsa = [System.Security.Cryptography.RSA]::Create()
$pem = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $Key).Path)
if ($pem.Contains('-----BEGIN ENCRYPTED PRIVATE KEY-----')) {
    $password = if ($PasswordFile) { [IO.File]::ReadAllText((Resolve-Path -LiteralPath $PasswordFile).Path).TrimEnd("`r", "`n") }
                else { Read-Host -AsSecureString "The key's password" | ConvertFrom-SecureString -AsPlainText }
    $rsa.ImportFromEncryptedPem($pem, $password)
    $password = $null
}
else { $rsa.ImportFromPem($pem) }
$pem = $null
if ($rsa.KeySize -lt 3072) { throw "The key has $($rsa.KeySize) bits; the release keys have 3072." }
$sig = $rsa.SignData($text, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)

# ---- checked with the launcher's own public keys (Update.cs, the release build's Keys) ----
$source = [IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\launcher\src\Update.cs'))
$release = $source.Substring($source.IndexOf('#else'))
$release = $release.Substring(0, $release.IndexOf('#endif'))
$keys = New-Object 'System.Collections.Generic.List[string[]]'
foreach ($m in [regex]::Matches($release, 'new string\[\] \{(.*?)\}', 'Singleline')) {
    # (the modulus is written as several literals joined with +; the exponent is the last)
    $parts = @([regex]::Matches($m.Groups[1].Value, '"([A-Za-z0-9+/=]*)"') | ForEach-Object { $_.Groups[1].Value })
    if ($parts.Count -ge 2) { $keys.Add([string[]]@((-join $parts[0..($parts.Count - 2)]), $parts[-1])) }
}
if ($keys.Count -eq 0) { throw 'No public key found in launcher\src\Update.cs.' }
$good = $false
foreach ($k in $keys) {
    $pub = [System.Security.Cryptography.RSA]::Create()
    $p = New-Object System.Security.Cryptography.RSAParameters
    $p.Modulus = [Convert]::FromBase64String($k[0]); $p.Exponent = [Convert]::FromBase64String($k[1])
    $pub.ImportParameters($p)
    if ($pub.VerifyData($text, $sig, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)) { $good = $true }
}
if (-not $good) { throw "The launcher's public keys (launcher\src\Update.cs) do not accept this key's signature: is -Key the release key?" }

$sigFile = "$Zip.sig"
[IO.File]::WriteAllText($sigFile, [Convert]::ToBase64String($sig) + "`n", (New-Object System.Text.UTF8Encoding $false))
Write-Host "Signed LARPSLOP $version"
Write-Host "  zip     $Zip"
Write-Host "  sha256  $sha"
Write-Host "  sig     $sigFile (checked with the launcher's key)"
