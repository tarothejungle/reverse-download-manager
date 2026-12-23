$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
. (Join-Path $PSScriptRoot '..\installer\browser-integration-core.ps1')
$run = Join-Path $env:LOCALAPPDATA "Temp\opencode\rdm-integration-fixture-$([guid]::NewGuid().ToString('N'))"
$registryRoot = "HKCU:\Software\RDM-IntegrationQA-$([guid]::NewGuid().ToString('N'))"
$install = Join-Path $run "Aplikasi RDM $([char]0xE9)disi QA"
New-Item -ItemType Directory -Path $install -Force | Out-Null
New-Item -Path $registryRoot -Force | Out-Null
[IO.File]::WriteAllBytes((Join-Path $install 'rdm-native-host.exe'), [byte[]]@())
$script:FixtureBrowsers = @{}
$script:Opened = @()
$checks = @()
function Find-Browser($Definition) { return $script:FixtureBrowsers[$Definition.Exe] }
function Open-BrowserStore([string]$Executable, [uri]$Uri) { $script:Opened += @{ exe = $Executable; url = $Uri.AbsoluteUri } }
function Assert-True($Value, [string]$Message) { if (-not $Value) { throw $Message } }
function Assert-Equal($Actual, $Expected, [string]$Message) {
    if (($Actual | ConvertTo-Json -Compress -Depth 6) -cne ($Expected | ConvertTo-Json -Compress -Depth 6)) {
        throw "$Message (actual: $($Actual | ConvertTo-Json -Compress -Depth 6))"
    }
}
function Assert-Throws([scriptblock]$Operation, [string]$Message, [string]$ExpectedError) {
    $thrown = $false
    try { & $Operation | Out-Null } catch {
        $thrown = $true
        if ($ExpectedError -and $_.Exception.Message -notmatch $ExpectedError) {
            throw "$Message (unexpected error: $($_.Exception.Message))"
        }
    }
    Assert-True $thrown $Message
}
$stores = [pscustomobject]@{}
foreach ($browser in @('chrome', 'edge', 'brave', 'opera')) {
    $id = switch ($browser) { chrome { 'a' * 32 } edge { 'b' * 32 } brave { 'c' * 32 } opera { 'd' * 32 } }
    $url = switch ($browser) {
        edge { "https://microsoftedge.microsoft.com/addons/detail/rdm-qa-fixture/$id" }
        opera { 'https://addons.opera.com/en/extensions/details/rdm-qa-fixture/' }
        default { "https://chromewebstore.google.com/detail/rdm-qa-fixture/$id" }
    }
    $stores | Add-Member -NotePropertyName $browser -NotePropertyValue ([pscustomobject]@{ extensionId = $id; storeUrl = $url })
}
$chromeKey = Get-HostKey 'chrome' $registryRoot
$edgeKey = Get-HostKey 'edge' $registryRoot
$statePath = Get-StatePath $install
$report = @{ artifacts = $run; status = 'failed'; checks = @(); isolation = $registryRoot }
try {
    foreach ($browser in @('chrome', 'edge', 'brave')) {
        $exe = Join-Path $run $script:RdmBrowsers[$browser].Exe
        [IO.File]::WriteAllBytes($exe, [byte[]]@())
        $script:FixtureBrowsers[$script:RdmBrowsers[$browser].Exe] = $exe
    }
    $statuses = @(Get-BrowserStatus $stores)
    Assert-Equal @($statuses | Where-Object ready | ForEach-Object browser) @('chrome', 'edge', 'brave') 'Only detected browsers are offered'
    $checks += 'only detected browsers with valid listings are offered'
    Assert-Throws { Install-BrowserIntegration $install $stores @('opera') -RegistryRoot $registryRoot } 'Absent Opera must not be installed' 'opera tidak terdeteksi'
    Assert-True (-not (Test-Path -LiteralPath $statePath)) 'Absent browser created state'
    $checks += 'absent browser changes neither state nor native registration'

    $preferences = Join-Path $install 'fixture-capture-preferences.json'
    $off = '{"enabled":false,"excluded":["https://fixture.example"]}'
    [IO.File]::WriteAllText($preferences, $off)
    Install-BrowserIntegration $install $stores @('chrome') -OpenStore -RegistryRoot $registryRoot | Out-Null
    $manifest = (Get-Item -LiteralPath $chromeKey).GetValue('')
    $native = Get-Content -LiteralPath $manifest -Raw -Encoding UTF8 | ConvertFrom-Json
    Assert-Equal @($native.allowed_origins) @("chrome-extension://$($stores.chrome.extensionId)/") 'Unselected origins were granted'
    Assert-True (-not (Test-Path -LiteralPath $edgeKey)) 'Unselected Edge was registered'
    Assert-Equal @($script:Opened | ForEach-Object url) @($stores.chrome.storeUrl) 'Unselected store was opened'
    $checks += 'Chrome-only consent grants only Chrome origin and opens only Chrome listing'

    Install-BrowserIntegration $install $stores @('brave') -RegistryRoot $registryRoot | Out-Null
    Assert-Equal (Get-Item -LiteralPath $chromeKey).GetValue('') $manifest 'Chrome and Brave must share one manifest'
    $native = Get-Content -LiteralPath $manifest -Raw -Encoding UTF8 | ConvertFrom-Json
    Assert-Equal @($native.allowed_origins) @("chrome-extension://$($stores.chrome.extensionId)/", "chrome-extension://$($stores.brave.extensionId)/") 'Shared origins lost or broadened'
    $checks += 'Brave adds its selected origin to the shared Chrome manifest without replacing Chrome consent'

    Install-BrowserIntegration $install $stores @('edge') -RegistryRoot $registryRoot | Out-Null
    $edgeManifest = (Get-Item -LiteralPath $edgeKey).GetValue('')
    Assert-Equal @((Get-Content -LiteralPath $edgeManifest -Raw -Encoding UTF8 | ConvertFrom-Json).allowed_origins) @("chrome-extension://$($stores.edge.extensionId)/") 'Edge origin list differs'
    $checks += 'Edge registration is separate and grants only its selected origin'

    Install-BrowserIntegration $install $stores @('chrome') -RegistryRoot $registryRoot | Out-Null
    Assert-Equal @(Get-IntegrationState $install | ForEach-Object browser | Sort-Object) @('brave', 'chrome', 'edge') 'Reinstall lost selected browsers'
    Assert-Equal ([IO.File]::ReadAllText($preferences)) $off 'Reinstall changed capture preferences'
    Assert-True ([IO.File]::ReadAllBytes($manifest)[0] -ne 239) 'Manifest has UTF-8 BOM'
    Assert-Equal (Get-Content -LiteralPath $manifest -Raw -Encoding UTF8 | ConvertFrom-Json).path (Join-Path $install 'rdm-native-host.exe') 'Unicode installation path differs'
    $checks += 'reinstall preserves selections and global-off fixture; Unicode paths use BOM-free JSON'

    $before = (Get-FileHash -LiteralPath $manifest).Hash
    $stateBefore = (Get-FileHash -LiteralPath $statePath).Hash
    $edgeBefore = (Get-FileHash -LiteralPath $edgeManifest).Hash
    $openedBefore = $script:Opened.Count
    $validUrl = $stores.chrome.storeUrl
    $invalidUrls = @(
        "http://chromewebstore.google.com/detail/fixture/$($stores.chrome.extensionId)"
        "https://user@chromewebstore.google.com/detail/fixture/$($stores.chrome.extensionId)"
        "https://chromewebstore.google.com.evil.example/detail/fixture/$($stores.chrome.extensionId)"
        "https://chromewebstore.google.com/detail/fixture/$($stores.edge.extensionId)"
    )
    Assert-Equal $invalidUrls.Count 4 'Unsafe listing cases must be separate URLs'
    foreach ($invalidUrl in $invalidUrls) {
        $stores.chrome.storeUrl = $invalidUrl
        Assert-Throws { Install-BrowserIntegration $install $stores @('chrome', 'edge') -OpenStore -RegistryRoot $registryRoot } 'Unsafe catalog was accepted' 'URL toko tidak valid|ID ekstensi tidak cocok'
        Assert-Equal (Get-FileHash -LiteralPath $manifest).Hash $before 'Invalid catalog wrote manifest'
        Assert-Equal (Get-FileHash -LiteralPath $statePath).Hash $stateBefore 'Invalid catalog wrote state'
        Assert-Equal (Get-FileHash -LiteralPath $edgeManifest).Hash $edgeBefore 'Invalid catalog wrote another selected manifest'
        Assert-Equal $script:Opened.Count $openedBefore 'Invalid catalog opened a store'
    }
    $stores.chrome.storeUrl = $validUrl
    $checks += 'HTTP, credentials, lookalike host and listing-ID mismatch fail before writing or opening stores'

    Set-Item -LiteralPath $edgeKey -Value 'C:\other-rdm-install\native-host.json'
    Assert-Throws { Install-BrowserIntegration $install $stores @('edge') -RegistryRoot $registryRoot } 'Another installation was overwritten' 'dimiliki pemasangan lain'
    $checks += 'registration replaced by another installation is not overwritten'
    Set-ItemProperty -LiteralPath $chromeKey -Name 'FixtureUserValue' -Value 'preserve'
    New-Item -Path "$chromeKey\FixtureUserSubkey" -Force | Out-Null
    Remove-BrowserIntegration $install -RegistryRoot $registryRoot
    Assert-Equal (Get-Item -LiteralPath $edgeKey).GetValue('') 'C:\other-rdm-install\native-host.json' 'Uninstall deleted another registration'
    Assert-Equal (Get-Item -LiteralPath $chromeKey).GetValue('FixtureUserValue') 'preserve' 'Uninstall deleted another registry value'
    Assert-True (Test-Path -LiteralPath "$chromeKey\FixtureUserSubkey") 'Uninstall deleted another subkey'
    Assert-True ($null -eq (Get-Item -LiteralPath $chromeKey).GetValue('')) 'Owned default value was not removed'
    Assert-True (-not (Test-Path -LiteralPath $statePath)) 'Uninstall left ownership state'
    Assert-Equal ([IO.File]::ReadAllText($preferences)) $off 'Uninstall changed user preferences'
    $checks += 'uninstall removes owned default only; replaced key, extra values, subkeys and preferences survive'
    Remove-BrowserIntegration $install -RegistryRoot $registryRoot
    $checks += 'repeated uninstall is harmless'

    $script:FixtureBrowsers['opera.exe'] = $script:FixtureBrowsers['chrome.exe']
    $opera = @(Install-BrowserIntegration $install $stores @('opera') -OpenStore -RegistryRoot $registryRoot)[0]
    Assert-True (-not $opera.registered -and $opera.storeOpened) 'Opera must use store-only baseline'
    Assert-True (-not (Test-Path -LiteralPath $statePath)) 'Opera created unsupported native registration state'
    $checks += 'detected Opera opens only its listing; no unverified native-host registration is promised'

    Install-BrowserIntegration $install $stores @('chrome') -RegistryRoot $registryRoot | Out-Null
    [IO.File]::AppendAllText($manifest, ' ')
    Assert-Throws { Install-BrowserIntegration $install $stores @('chrome') -RegistryRoot $registryRoot } 'Edited manifest was overwritten' 'Manifest RDM telah diubah'
    $editedHash = (Get-FileHash -LiteralPath $manifest).Hash
    Set-Item -LiteralPath $chromeKey -Value ''
    Assert-Throws { Install-BrowserIntegration $install $stores @('chrome') -RegistryRoot $registryRoot } 'Edited manifest without current registration was overwritten' 'Manifest RDM telah diubah'
    Assert-Equal (Get-FileHash -LiteralPath $manifest).Hash $editedHash 'Missing registration bypassed fingerprint check'
    Set-Item -LiteralPath $chromeKey -Value $manifest
    $checks += 'fingerprint is checked even when the registry default is absent'
    Remove-BrowserIntegration $install -RegistryRoot $registryRoot
    Assert-Equal (Get-Item -LiteralPath $chromeKey).GetValue('') $manifest 'Edited manifest registration was deleted'
    Assert-True (Test-Path -LiteralPath $manifest) 'Edited manifest file was deleted'
    $checks += 'fingerprint mismatch preserves externally edited manifest and registration'
    Assert-Throws { Install-BrowserIntegration $install $stores @('chrome') -RegistryRoot $registryRoot } 'Manifest without ownership was overwritten' 'dimiliki pemasangan lain|catatan kepemilikan'
    Assert-Equal (Get-FileHash -LiteralPath $manifest).Hash $editedHash 'Unowned manifest was changed during reinstall'
    $checks += 'reinstall cannot overwrite a remaining manifest without verified ownership'
    Write-IntegrationJson $statePath @(@{ browser = 'chrome'; manifest = 'C:\not-this-install\native.json' })
    Assert-Throws { Remove-BrowserIntegration $install -RegistryRoot $registryRoot } 'Forged ownership was followed' 'Kepemilikan manifest tidak valid'
    Assert-Equal (Get-Item -LiteralPath $chromeKey).GetValue('') $manifest 'Forged state deleted key'
    $checks += 'forged ownership outside the installation directory is rejected before cleanup'

    $manualInstall = Join-Path $run 'manual-chrome'
    New-Item -ItemType Directory -Path $manualInstall | Out-Null
    [IO.File]::WriteAllBytes((Join-Path $manualInstall 'rdm-native-host.exe'), [byte[]]@())
    $manualRoot = Join-Path $registryRoot 'Manual'
    $manualKey = Get-HostKey 'chrome' $manualRoot
    Assert-Throws { Install-BrowserIntegration $manualInstall $null @('chrome') -ManualChromeId 'bad' -RegistryRoot $manualRoot } 'Invalid ID accepted' 'ID ekstensi'
    Assert-True (-not (Test-Path -LiteralPath $manualKey)) 'Invalid ID wrote registry'
    $manualId = 'a' * 32
    $unownedManifest = Get-HostManifest $manualInstall 'chrome'
    New-Item -Path $manualKey -Force | Out-Null
    Set-Item -LiteralPath $manualKey -Value $unownedManifest
    Assert-Throws { Install-BrowserIntegration $manualInstall $null @('chrome') -ManualChromeId $manualId -RegistryRoot $manualRoot } 'Unowned registry target accepted' 'dimiliki pemasangan lain'
    Assert-True (-not (Test-Path -LiteralPath $unownedManifest)) 'Unowned registry target created manifest'
    Remove-Item -LiteralPath $manualKey
    $result = @(Install-BrowserIntegration $manualInstall $null @('chrome') -ManualChromeId $manualId -RegistryRoot $manualRoot)
    $manualManifest = (Get-Item -LiteralPath $manualKey).GetValue('')
    $manualNative = Get-Content -LiteralPath $manualManifest -Raw -Encoding UTF8 | ConvertFrom-Json
    Assert-True ($result.Count -eq 1 -and $result[0].registered -and -not $result[0].storeOpened) 'Manual registration result differs'
    Assert-Equal @($manualNative.allowed_origins) @("chrome-extension://$manualId/") 'Manual registration origin differs'
    New-Item -Type Directory (Join-Path $manualInstall 'Ekstensi Browser\Chrome') | Out-Null
    New-Item -Type File (Join-Path $manualInstall 'Ekstensi Browser\Chrome\manifest.json') | Out-Null
    Assert-Equal $manualNative.path (Join-Path $manualInstall 'rdm-native-host.exe') 'Manual host path differs'
    Install-BrowserIntegration $manualInstall $null @('chrome') -ManualChromeId $manualId -RegistryRoot $manualRoot | Out-Null
    $updated = Get-Content (Get-HostManifest $manualInstall 'chrome') -Raw | ConvertFrom-Json
    Assert-Equal @($updated.allowed_origins) @(@("chrome-extension://$manualId/", "chrome-extension://$script:BundledChromeId/") | Sort-Object) 'Upgrade must keep both Chrome IDs'
    Remove-BrowserIntegration $manualInstall -RegistryRoot $manualRoot
    Assert-True (-not (Test-Path -LiteralPath $manualKey)) 'Manual registry was not cleaned up'
    $checks += 'explicit manual Chrome registration validates ID, uses owned manifest, supports reinstall and owned cleanup'

    $oldInstall = Join-Path $run 'old-layout'
    New-Item -ItemType Directory -Path $oldInstall | Out-Null
    [IO.File]::WriteAllBytes((Join-Path $oldInstall 'rdm-native-host.exe'), [byte[]]@())
    $oldRoot = Join-Path $registryRoot 'OldLayout'
    $oldKey = Get-HostKey 'chrome' $oldRoot 'com.rdlm.native_host'
    $newKey = Get-HostKey 'chrome' $oldRoot
    $oldManifest = Join-Path $oldInstall 'com.rdlm.native_host.chrome.json'
    $oldState = Join-Path $oldInstall 'browser-integration-state.json'
    function Set-OldLayout {
        Write-IntegrationJson $oldManifest @{ name = 'com.rdlm.native_host' }
        Write-IntegrationJson $oldState @(@{ browser = 'chrome'; extensionId = $manualId; manifest = $oldManifest; manifestHash = (Get-FileHash -LiteralPath $oldManifest).Hash })
        New-Item -Path $oldKey -Force | Out-Null
        Set-Item -LiteralPath $oldKey -Value $oldManifest
    }
    Set-OldLayout
    Install-BrowserIntegration $oldInstall $null @('chrome') -ManualChromeId $manualId -RegistryRoot $oldRoot | Out-Null
    $newManifest = Get-HostManifest $oldInstall 'chrome'
    Assert-Equal (Get-Item -LiteralPath $newKey).GetValue('') $newManifest 'Upgrade did not register the new name'
    Assert-True (-not (Test-Path -LiteralPath $oldKey)) 'Upgrade left the old name registered'
    Assert-True (-not (Test-Path -LiteralPath $oldManifest) -and -not (Test-Path -LiteralPath $oldState)) 'Upgrade left old files in the program folder'
    New-Item -Path $oldKey -Force | Out-Null
    Set-Item -LiteralPath $oldKey -Value $oldManifest
    Install-BrowserIntegration $oldInstall $null @('chrome') -ManualChromeId $manualId -RegistryRoot $oldRoot | Out-Null
    Assert-True (-not (Test-Path -LiteralPath $oldKey)) 'Interrupted rename was not repaired'
    New-Item -Path $oldKey -Force | Out-Null
    Set-Item -LiteralPath $oldKey -Value 'C:\other-install\native-host.json'
    Install-BrowserIntegration $oldInstall $null @('chrome') -ManualChromeId $manualId -RegistryRoot $oldRoot | Out-Null
    Assert-Equal (Get-Item -LiteralPath $oldKey).GetValue('') 'C:\other-install\native-host.json' 'Upgrade removed another installation'
    Remove-Item -LiteralPath $oldKey
    Remove-BrowserIntegration $oldInstall -RegistryRoot $oldRoot
    Assert-True (-not (Test-Path -LiteralPath $newKey) -and -not (Test-Path -LiteralPath $newManifest)) 'Moved registration was not cleaned up'
    Set-OldLayout
    Remove-BrowserIntegration $oldInstall -RegistryRoot $oldRoot
    Assert-True (-not (Test-Path -LiteralPath $oldKey) -and -not (Test-Path -LiteralPath $oldManifest) -and -not (Test-Path -LiteralPath $oldState)) 'Old layout was not removable'
    # Same rename for builds that already used browser-host.
    $oldManifest = Join-Path $oldInstall 'browser-host\com.rdlm.native_host.chrome.json'
    $oldState = Get-StatePath $oldInstall
    Set-OldLayout
    Install-BrowserIntegration $oldInstall $null @('chrome') -ManualChromeId $manualId -RegistryRoot $oldRoot | Out-Null
    Assert-True ((Test-Path -LiteralPath $newKey) -and -not (Test-Path -LiteralPath $oldKey) -and -not (Test-Path -LiteralPath $oldManifest)) 'browser-host rename was incomplete'
    Remove-BrowserIntegration $oldInstall -RegistryRoot $oldRoot
    $checks += 'old layout moves into browser-host, repairs an interrupted move and stays removable'
    $report.status = 'passed'
} catch {
    $report.error = $_.Exception.Message
} finally {
    $report.checks = $checks
    # This exact per-run key was created above; production host roots are never used by the fixture.
    Remove-Item -LiteralPath $registryRoot -Recurse
    $report.qaRegistryRemoved = -not (Test-Path -LiteralPath $registryRoot)
    Write-IntegrationJson (Join-Path $run 'report.json') $report
}
ConvertTo-Json -InputObject $report -Depth 6
if ($report.status -ne 'passed') { exit 1 }
