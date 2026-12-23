param([string]$ExtensionId, [string]$InstallDir = (Split-Path $PSScriptRoot -Parent), [switch]$Automatic)
$ErrorActionPreference = 'Stop'
try {
    . (Join-Path $PSScriptRoot 'browser-integration-core.ps1')
    if ($Automatic) {
        $previous = Get-IntegrationState $InstallDir | Where-Object browser -eq 'chrome' | Select-Object -First 1
        $id = if ($previous.extensionId) { $previous.extensionId } else { $script:BundledChromeId }
        Install-BrowserIntegration -InstallDir $InstallDir -Browsers @('chrome') -ManualChromeId $id | Out-Null
        return
    }
    Write-Host 'Chrome: buka chrome://extensions, aktifkan Mode developer, dan muat folder Ekstensi Browser\Chrome di folder RDM.'
    Write-Host 'Masukkan ID ekstensi dari Chrome, bukan kunci API RDM.'
    if (-not $ExtensionId) { $ExtensionId = Read-Host 'ID ekstensi RDM (32 huruf a-p)' }
    if ($ExtensionId -cnotmatch '^[a-p]{32}$') { throw 'ID ekstensi tidak valid. Registrasi tidak diubah.' }
    Install-BrowserIntegration -InstallDir $InstallDir -Browsers @('chrome') -ManualChromeId $ExtensionId | Out-Null
    Write-Host 'Registrasi Chrome selesai. Buka RDM lalu pilih Cek ulang pada ekstensi.'
} catch {
    if ($Automatic) { throw }
    Write-Host "Registrasi gagal: $($_.Exception.Message)"
    if ([Environment]::UserInteractive) { $null = Read-Host 'Tekan Enter untuk tutup' }
    exit 1
}
if ([Environment]::UserInteractive) { $null = Read-Host 'Tekan Enter untuk tutup' }
