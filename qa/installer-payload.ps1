param(
    [Parameter(Mandatory)][string]$InstallerPath,
    [Parameter(Mandatory)][string]$UnpackerPath,
    [Parameter(Mandatory)][string]$ArtifactDir,
    [string]$BinDir = (Join-Path $PSScriptRoot '..\target\release')
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$InstallerPath = (Resolve-Path -LiteralPath $InstallerPath).Path
$UnpackerPath = (Resolve-Path -LiteralPath $UnpackerPath).Path
$BinDir = (Resolve-Path -LiteralPath $BinDir).Path
if (Test-Path -LiteralPath $ArtifactDir) { throw 'Gunakan folder artefak baru; bukti QA lama tidak ditimpa.' }
New-Item -ItemType Directory -Path $ArtifactDir | Out-Null
$ArtifactDir = (Resolve-Path -LiteralPath $ArtifactDir).Path
$report = [ordered]@{
    status = 'failed'
    installer = $InstallerPath
    artifacts = $ArtifactDir
    binDir = $BinDir
    installerExecuted = $false
    checks = @()
    files = @()
}
try {
    $version = (Get-Content -LiteralPath (Join-Path $root 'browser-extension\manifest.json') -Raw | ConvertFrom-Json).version
    $info = (Get-Item -LiteralPath $InstallerPath).VersionInfo
    if ($info.ProductVersion.Trim() -ne $version -or $info.ProductName.Trim() -ne 'RDM - Reverse Download Manager' -or $info.FileDescription.Trim() -ne 'RDM - Reverse Download Manager Installer') {
        throw 'Metadata installer berbeda dari versi source.'
    }
    $report.version = $version
    $report.sha256 = (Get-FileHash -LiteralPath $InstallerPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $report.signatureStatus = [string](Get-AuthenticodeSignature -LiteralPath $InstallerPath).Status
    $report.checks += 'Metadata installer cocok dengan versi source dan nama produk'

    # The unpacker reads the archive; no installer, registration or postinstall action runs.
    & $UnpackerPath -t -b -q -o $InstallerPath *> (Join-Path $ArtifactDir 'integrity.log')
    if ($LASTEXITCODE -ne 0) { throw 'Pemeriksaan integritas arsip gagal.' }
    $report.checks += 'Integritas seluruh file arsip lulus'
    $extracted = Join-Path $ArtifactDir 'extracted'
    & $UnpackerPath -x -b -q -o "-d$extracted" $InstallerPath *> (Join-Path $ArtifactDir 'extraction.log')
    if ($LASTEXITCODE -ne 0) { throw 'Ekstraksi payload gagal.' }
    $app = Join-Path $extracted '{app}'
    $expected = [ordered]@{}
    foreach ($exe in 'rdm-gui.exe', 'rdm.exe', 'rdm-server.exe', 'rdm-native-host.exe') {
        $expected[$exe] = Join-Path $BinDir $exe
    }
    foreach ($file in 'browser-integration.ps1', 'browser-integration-core.ps1', 'browser-stores.json', 'register-chrome.ps1', 'register-firefox.ps1') {
        $expected["browser-host\$file"] = Join-Path $root "installer\$file"
    }
    $extension = Join-Path $root 'browser-extension'
    foreach ($file in Get-ChildItem -LiteralPath $extension -Recurse -File | Where-Object { $_.Name -notlike '*.test.*' -and $_.Name -ne 'README.md' }) {
        $relative = [IO.Path]::GetRelativePath($extension, $file.FullName)
        foreach ($folder in 'Ekstensi Browser\Chrome', 'Ekstensi Browser\Edge', 'Ekstensi Browser\Brave', 'browser-extension') { $expected["$folder\$relative"] = $file.FullName }
    }
    foreach ($file in Get-ChildItem -LiteralPath (Join-Path $root 'firefox-extension') -Recurse -File) {
        foreach ($folder in 'Ekstensi Browser\Firefox', 'firefox-extension') { $expected["$folder\$($file.Name)"] = $file.FullName }
    }
    $expected['Ekstensi Browser\BACA DULU.txt'] = Join-Path $root 'installer\baca-dulu.txt'
    $expected['LICENSES\RDM-GPL-3.0.txt'] = Join-Path $root 'LICENSE'
    $expected['LICENSES\Apache-2.0.txt'] = Join-Path $root 'LICENSES\Apache-2.0.txt'
    foreach ($file in Get-ChildItem -LiteralPath (Join-Path $root 'target\release\video-tools') -File) {
        $name = if ($file.Name -eq 'LICENSE.txt') { 'ffmpeg-LICENSE.txt' } else { $file.Name }
        $expected["video-tools\$name"] = $file.FullName
    }
    $actual = @(Get-ChildItem -LiteralPath $app -File -Recurse | ForEach-Object {
        [IO.Path]::GetRelativePath($app, $_.FullName)
    })
    $difference = @(Compare-Object @($expected.Keys | Sort-Object) @($actual | Sort-Object))
    if ($difference.Count -ne 0) { throw "Daftar payload berbeda: $($difference | Out-String)" }
    $report.checks += 'Payload berisi empat executable, helper integrasi dan ekstensi lokal'
    foreach ($relative in $expected.Keys) {
        $payload = Join-Path $app $relative
        $hash = (Get-FileHash -LiteralPath $payload -Algorithm SHA256).Hash
        if ($hash -cne (Get-FileHash -LiteralPath $expected[$relative] -Algorithm SHA256).Hash) {
            throw "Hash payload berbeda: $relative"
        }
        if ($relative.EndsWith('.exe')) {
            $exeInfo = (Get-Item -LiteralPath $payload).VersionInfo
            if ($exeInfo.ProductVersion.Trim() -ne $version -or $exeInfo.ProductName.Trim() -ne 'RDM - Reverse Download Manager' -or $exeInfo.FileDescription.Trim() -ne 'RDM - Reverse Download Manager') {
                throw "Metadata payload berbeda: $relative"
            }
        }
        $report.files += [ordered]@{ path = $relative; sha256 = $hash.ToLowerInvariant(); bytes = (Get-Item -LiteralPath $payload).Length }
        $report.checks += "Hash payload cocok: $relative"
    }
    $stores = Get-Content -LiteralPath (Join-Path $app 'browser-host\browser-stores.json') -Raw | ConvertFrom-Json
    foreach ($browser in 'chrome', 'edge', 'brave', 'opera') {
        if ($stores.$browser.extensionId -or $stores.$browser.storeUrl) {
            throw 'Listing toko perlu diverifikasi ulang sebelum rilis ini.'
        }
    }
    $report.checks += 'Listing toko tetap kosong, tanpa ID atau URL produksi rekaan'
    $report.payloadDir = $app
    $report.status = 'passed'
} catch {
    $report.error = $_.Exception.Message
    throw
} finally {
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $ArtifactDir 'report.json') -Encoding utf8
    $report | ConvertTo-Json -Depth 6
}
