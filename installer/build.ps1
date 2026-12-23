param([string]$IsccPath, [switch]$SkipCleanup)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    & (Join-Path $PSScriptRoot 'release-version.ps1') -Check
    cargo build --release --workspace
    if ($LASTEXITCODE -ne 0) { throw 'Build Rust gagal.' }
    $version = (Get-Content 'browser-extension/manifest.json' -Raw | ConvertFrom-Json).version
    foreach ($exe in 'rdlm-gui','rdlm','rdlm-server','rdlm-native-host') {
        $info = (Get-Item "target/release/$exe.exe").VersionInfo
        if ($info.ProductVersion.Trim() -ne $version -or $info.ProductName.Trim() -ne 'RDM - Reverse Download Manager') { throw "Metadata $exe.exe tidak sinkron." }
    }
    $compiler = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    $iscc = if ($IsccPath) { $IsccPath } elseif ($compiler) { $compiler.Source } else { "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
    if (-not (Test-Path $iscc)) { throw 'Instal Inno Setup 6.5.2 atau lebih baru, lalu jalankan skrip ini lagi. Biner portable tersedia di target/release.' }
    & (Join-Path $PSScriptRoot 'stage-video.ps1')
    & $iscc (Join-Path $PSScriptRoot 'rdlm.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Build installer gagal.' }
    if (-not $SkipCleanup) { & (Join-Path $PSScriptRoot 'clean-dist.ps1') -Version $version }
} finally { Pop-Location }
