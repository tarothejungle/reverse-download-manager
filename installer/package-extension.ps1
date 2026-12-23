param([string]$OutputPath)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$extension = Join-Path $root 'browser-extension'
$manifest = Get-Content (Join-Path $extension 'manifest.json') -Raw | ConvertFrom-Json
if (-not $OutputPath) { $OutputPath = Join-Path $root "dist\RDM-extension-$($manifest.version)-draft.zip" }
if (Test-Path -LiteralPath $OutputPath) { throw "Paket sudah ada: $OutputPath. Pilih path lain." }
$files = Get-ChildItem -LiteralPath $extension -Recurse -File | Where-Object {
    $_.Extension -in @('.js', '.html', '.css', '.json', '.png', '.ttf', '.txt') -and $_.Name -notlike '*.test.*'
}
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::Open($OutputPath, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($file in $files) {
        $relative = $file.FullName.Substring($extension.Length + 1).Replace('\', '/')
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName, $relative) | Out-Null
    }
} finally { $archive.Dispose() }
Write-Host "Paket draft lokal: $OutputPath. Belum diuji atau diajukan ke toko."
