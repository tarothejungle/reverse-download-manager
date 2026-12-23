param(
    [Parameter(Mandatory)][string]$Version,
    [string]$DistPath = (Join-Path (Split-Path $PSScriptRoot -Parent) 'dist')
)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Format versi harus major.minor.patch.' }
$latest = Join-Path $DistPath "RDM-Setup-$Version.exe"
if (-not (Test-Path -LiteralPath $latest -PathType Leaf)) { throw 'Installer baru belum tersedia; rilis lama tidak dihapus.' }
$file = Get-Item -LiteralPath $latest
if ($file.Length -eq 0 -or $file.VersionInfo.ProductVersion.Trim() -ne $Version -or $file.VersionInfo.ProductName.Trim() -ne 'RDM - Reverse Download Manager') {
    throw 'Metadata installer baru tidak valid; rilis lama tidak dihapus.'
}
Get-ChildItem -LiteralPath $DistPath -File | ForEach-Object {
    if ($_.Name -match '^RDLM-Setup-(\d+\.\d+\.\d+)\.exe$' -and [version]$Matches[1] -lt [version]$Version) {
        Remove-Item -LiteralPath $_.FullName -ErrorAction Stop
        Write-Host "Installer lama dihapus: $($_.Name)"
    }
}
