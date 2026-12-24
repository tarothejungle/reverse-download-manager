param(
    [ValidateSet('Detect', 'Check', 'Install', 'Remove', 'Relocate')][string]$Action = 'Detect',
    [ValidateSet('chrome', 'edge', 'brave', 'opera')][string[]]$Browsers = @(),
    [string]$InstallDir = (Split-Path $PSScriptRoot -Parent),
    [string]$OldDir,
    [switch]$OpenStore
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
try {
    . (Join-Path $PSScriptRoot 'browser-integration-core.ps1')
    if ($Action -eq 'Remove') {
        Remove-BrowserIntegration -InstallDir $InstallDir
        return
    }
    if ($Action -eq 'Relocate') {
        if (-not $OldDir) { throw 'Lokasi RDM yang lama belum diisi.' }
        Move-Installation -InstallDir $InstallDir -OldDir $OldDir
        return
    }
    $stores = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'browser-stores.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($Action -eq 'Detect') {
        ConvertTo-Json -InputObject @(Get-BrowserStatus $stores)
    } elseif ($Action -eq 'Check') {
        $ready = @(Get-BrowserStatus $stores | Where-Object { $_.browser -in $Browsers -and $_.ready })
        if ($Browsers.Count -eq 1 -and $ready.Count -eq 1) { exit 0 }
        exit 1
    } else {
        ConvertTo-Json -InputObject @(Install-BrowserIntegration -InstallDir $InstallDir -Stores $stores -Browsers $Browsers -OpenStore:$OpenStore)
    }
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
