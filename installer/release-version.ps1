param([string]$Version, [switch]$Check)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$cargoPath = Join-Path $root 'Cargo.toml'
$manifestPath = Join-Path $root 'browser-extension/manifest.json'
$issPath = Join-Path $PSScriptRoot 'rdlm.iss'
$cargo = [IO.File]::ReadAllText($cargoPath)
$current = [regex]::Match($cargo, '(?m)^version = "([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
$manifest = [IO.File]::ReadAllText($manifestPath)
$firefoxPath = Join-Path $root 'firefox-extension/manifest.json'
$firefox = [IO.File]::ReadAllText($firefoxPath)
$iss = [IO.File]::ReadAllText($issPath)
if ($Check) {
    if (($firefox | ConvertFrom-Json).version -ne $current) { throw 'Versi Firefox tidak sinkron.' }
    if (($manifest | ConvertFrom-Json).version -ne $current -or -not $iss.Contains('#define AppVersion "' + $current + '"')) { throw 'Versi Cargo, ekstensi, dan installer tidak sinkron.' }
    Write-Host "Reverse Download Manager $current : versi sinkron"
    return
}
if ($Version -notmatch '^\d+\.\d+\.\d+$' -or [version]$Version -le [version]$current) { throw "Versi baru wajib lebih besar dari $current (format major.minor.patch)." }
$utf8 = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText($firefoxPath, [regex]::Replace($firefox, '"version": "[0-9]+\.[0-9]+\.[0-9]+"', '"version": "' + $Version + '"'), $utf8)
[IO.File]::WriteAllText($cargoPath, [regex]::Replace($cargo, '(?m)^version = "[0-9]+\.[0-9]+\.[0-9]+"', 'version = "' + $Version + '"'), $utf8)
[IO.File]::WriteAllText($manifestPath, [regex]::Replace($manifest, '"version": "[0-9]+\.[0-9]+\.[0-9]+"', '"version": "' + $Version + '"'), $utf8)
[IO.File]::WriteAllText($issPath, [regex]::Replace($iss, '#define AppVersion "[0-9]+\.[0-9]+\.[0-9]+"', '#define AppVersion "' + $Version + '"'), $utf8)
Write-Host "Versi dinaikkan: $current menjadi $Version. Jalankan build agar Cargo.lock ikut diperbarui."
