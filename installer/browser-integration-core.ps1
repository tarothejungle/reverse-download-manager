# Setup started from PowerShell 7 passes on module paths that hide Get-FileHash from Windows PowerShell.
if ($PSVersionTable.PSEdition -ne 'Core') { $env:PSModulePath = "$PSHOME\Modules" }

$script:RdmBrowsers = [ordered]@{
    chrome = @{ Label = 'Chrome'; Exe = 'chrome.exe'; Paths = @('Google\Chrome\Application\chrome.exe'); Family = 'chrome' }
    edge = @{ Label = 'Edge'; Exe = 'msedge.exe'; Paths = @('Microsoft\Edge\Application\msedge.exe'); Family = 'edge' }
    brave = @{ Label = 'Brave'; Exe = 'brave.exe'; Paths = @('BraveSoftware\Brave-Browser\Application\brave.exe'); Family = 'chrome' }
    opera = @{ Label = 'Opera'; Exe = 'opera.exe'; Paths = @('Programs\Opera\opera.exe', 'Programs\Opera\launcher.exe', 'Opera\opera.exe', 'Opera\launcher.exe'); Family = '' }
}

function Find-Browser($Definition) {
    foreach ($root in @($env:LOCALAPPDATA, $env:ProgramFiles, ${env:ProgramFiles(x86)})) {
        if (-not $root) { continue }
        foreach ($relative in $Definition.Paths) {
            $candidate = Join-Path $root $relative
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
        }
    }
    foreach ($root in @('HKCU:', 'HKLM:')) {
        foreach ($prefix in @('Software\Microsoft', 'Software\Wow6432Node\Microsoft')) {
            $key = "$root\$prefix\Windows\CurrentVersion\App Paths\$($Definition.Exe)"
            if (Test-Path -LiteralPath $key) {
                $candidate = (Get-Item -LiteralPath $key).GetValue('')
                if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) { return $candidate }
            }
        }
    }
    return $null
}

function Get-StoreProblem([string]$Browser, $Store) {
    if (-not $Store -or $Store.extensionId -cnotmatch '^[a-p]{32}$' -or -not $Store.storeUrl) {
        return 'Listing toko produksi belum tersedia.'
    }
    $uri = $null
    if (-not [uri]::TryCreate($Store.storeUrl, [UriKind]::Absolute, [ref]$uri)) { return 'URL toko tidak valid.' }
    $hostName = switch ($Browser) {
        'chrome' { 'chromewebstore.google.com' }
        'brave' { 'chromewebstore.google.com' }
        'edge' { 'microsoftedge.microsoft.com' }
        'opera' { 'addons.opera.com' }
    }
    if ($uri.Scheme -ne 'https' -or $uri.Host -ne $hostName -or $uri.UserInfo -or
        $uri.Port -ne 443 -or $uri.Query -or $uri.Fragment) { return 'URL toko tidak valid.' }
    if ($Browser -eq 'opera') {
        if ($uri.AbsolutePath -notmatch '^/[a-z-]+/extensions/details/[a-z0-9-]+/$') { return 'URL listing Opera tidak valid.' }
    } else {
        $prefix = if ($Browser -eq 'edge') { '/addons/detail/' } else { '/detail/' }
        if (-not $uri.AbsolutePath.StartsWith($prefix) -or $uri.Segments[-1].TrimEnd('/') -cne $Store.extensionId) {
            return 'ID ekstensi tidak cocok dengan URL listing toko.'
        }
    }
    return $null
}

function Get-BrowserStatus($Stores) {
    foreach ($browser in $script:RdmBrowsers.Keys) {
        $definition = $script:RdmBrowsers[$browser]
        $exe = Find-Browser $definition
        $problem = Get-StoreProblem $browser $Stores.$browser
        [pscustomobject]@{
            browser = $browser
            executable = $exe
            ready = [bool]($exe -and -not $problem)
            nativeSupported = [bool]$definition.Family
            reason = if (-not $exe) { 'Browser tidak terdeteksi.' } elseif ($problem) { $problem }
                elseif (-not $definition.Family) { 'Toko tersedia; native host Opera belum diverifikasi.' }
                else { 'Toko tersedia. Koneksi diperiksa dari popup ekstensi.' }
        }
    }
}

$script:BundledChromeId = 'bnhmehkmecmbaollgdejbpnbfbjediac'

$script:HostName = 'com.rdm.native_host'
# Name used before 0.2.57. Only entries that point into this installation are removed.
$script:OldHostName = 'com.rdlm.native_host'

function Get-HostKey([string]$Family, [string]$RegistryRoot, [string]$Name = $script:HostName) {
    $relative = switch ($Family) {
        'chrome' { 'Software\Google\Chrome\NativeMessagingHosts' }
        'edge' { 'Software\Microsoft\Edge\NativeMessagingHosts' }
        default { throw 'Keluarga native host tidak didukung.' }
    }
    return Join-Path (Join-Path $RegistryRoot $relative) $Name
}

function Get-HostManifest([string]$InstallDir, [string]$Family) {
    return Join-Path $InstallDir "browser-host\$script:HostName.$Family.json"
}

# Older releases kept the manifest and the state file next to the executables.
function Get-OldHostManifests([string]$InstallDir, [string]$Family) {
    foreach ($folder in 'browser-host\', '') {
        foreach ($browser in @($Family) + @($script:RdmBrowsers.Keys | Where-Object { $script:RdmBrowsers[$_].Family -eq $Family })) {
            Join-Path $InstallDir "$folder$script:OldHostName.$browser.json"
        }
    }
}

function Remove-HostRegistration([string]$Key, [string]$Manifest) {
    if (-not (Test-Path -LiteralPath $Key) -or (Get-Item -LiteralPath $Key).GetValue('') -ne $Manifest) { return }
    # Remove-ItemProperty rejects the empty name of the actual unnamed registry value.
    $parent = Get-Item -LiteralPath (Split-Path $Key -Parent)
    $writable = $null
    try {
        $writable = $parent.OpenSubKey((Split-Path $Key -Leaf), $true)
        if ($writable.GetValue('') -eq $Manifest) { $writable.DeleteValue('', $false) }
    } finally {
        if ($writable) { $writable.Dispose() }
        $parent.Dispose()
    }
    $remaining = Get-Item -LiteralPath $Key
    if ($remaining.GetValueNames().Length -eq 0 -and $remaining.SubKeyCount -eq 0) { Remove-Item -LiteralPath $Key }
}

function Get-StatePath([string]$InstallDir) {
    return Join-Path $InstallDir 'browser-host\browser-integration-state.json'
}

function Get-IntegrationState([string]$InstallDir) {
    $path = Get-StatePath $InstallDir
    if (-not (Test-Path -LiteralPath $path)) { $path = Join-Path $InstallDir 'browser-integration-state.json' }
    if (-not (Test-Path -LiteralPath $path)) { return @() }
    $state = Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($entry in @($state)) {
        if (-not $script:RdmBrowsers.Contains($entry.browser) -or -not $script:RdmBrowsers[$entry.browser].Family) {
            throw 'Catatan integrasi browser tidak valid. Tidak ada registrasi diubah.'
        }
        $family = $script:RdmBrowsers[$entry.browser].Family
        $allowed = @(Get-HostManifest $InstallDir $family) + @(Get-OldHostManifests $InstallDir $family)
        if ($entry.manifest -notin $allowed) {
            throw 'Kepemilikan manifest tidak valid. Tidak ada registrasi diubah.'
        }
    }
    return $state
}

function Write-IntegrationJson([string]$Path, $Value) {
    [IO.File]::WriteAllText($Path, (ConvertTo-Json -InputObject $Value -Depth 6), (New-Object Text.UTF8Encoding($false)))
}

function Open-BrowserStore([string]$Executable, [uri]$Uri) {
    Start-Process -FilePath $Executable -ArgumentList $Uri.AbsoluteUri | Out-Null
}

function Install-BrowserIntegration {
    param([string]$InstallDir, $Stores, [string[]]$Browsers, [switch]$OpenStore, [string]$RegistryRoot = 'HKCU:', [string]$ManualChromeId = '')
    $selected = @($Browsers | Select-Object -Unique)
    $state = @(Get-IntegrationState $InstallDir)
    $offers = @()
    if ($ManualChromeId -and ($ManualChromeId -cnotmatch '^[a-p]{32}$' -or $selected.Count -ne 1 -or $selected[0] -ne 'chrome' -or $OpenStore)) {
        throw 'ID ekstensi Chrome atau pilihan registrasi tidak valid. Tidak ada registrasi diubah.'
    }
    # Validate every requested offer before writing a manifest or opening any browser.
    foreach ($browser in $selected) {
        if (-not $script:RdmBrowsers.Contains($browser)) { throw 'Browser tidak didukung.' }
        if ($ManualChromeId) {
            $offers += [pscustomobject]@{ browser = $browser; executable = $null; storeUrl = $null }
        } else {
            $exe = Find-Browser $script:RdmBrowsers[$browser]
            if (-not $exe) { throw "$browser tidak terdeteksi. Tidak ada perubahan browser." }
            $problem = Get-StoreProblem $browser $Stores.$browser
            if ($problem) { throw "$browser`: $problem Tidak ada perubahan browser." }
            $offers += [pscustomobject]@{ browser = $browser; executable = $exe; storeUrl = $Stores.$browser.storeUrl }
        }
    }
    $families = @($selected | ForEach-Object { $script:RdmBrowsers[$_].Family } | Where-Object { $_ } | Select-Object -Unique)
    $hostExe = Join-Path $InstallDir 'rdm-native-host.exe'
    if ($families.Count -and -not (Test-Path -LiteralPath $hostExe -PathType Leaf)) { throw 'Native host RDM tidak ditemukan.' }
    foreach ($family in $families) {
        $key = Get-HostKey $family $RegistryRoot
        $manifest = Get-HostManifest $InstallDir $family
        $owners = @($state | Where-Object { $script:RdmBrowsers[$_.browser].Family -eq $family })
        if (Test-Path -LiteralPath $key) {
            $current = (Get-Item -LiteralPath $key).GetValue('')
            $owned = @($owners | ForEach-Object { $_.manifest })
            if ($current -and $current -notin $owned) {
                throw "Registrasi RDM untuk $family dimiliki pemasangan lain. Tidak diubah."
            }
        }
        foreach ($entry in @($owners | Where-Object manifestHash)) {
            if ((Test-Path -LiteralPath $entry.manifest -PathType Leaf) -and (Get-FileHash -LiteralPath $entry.manifest).Hash -ne $entry.manifestHash) {
                throw 'Manifest RDM telah diubah di luar installer. Tidak ditimpa.'
            }
        }
        if ((Test-Path -LiteralPath $manifest) -and -not @($owners | Where-Object { $_.manifest -eq $manifest -and $_.manifestHash }).Count) {
            throw 'Manifest RDM tidak memiliki catatan kepemilikan yang dapat diverifikasi. Tidak ditimpa.'
        }
        foreach ($entry in @($owners | Where-Object { $_.browser -notin $selected })) {
            if ($entry.extensionId -cnotmatch '^[a-p]{32}$') { throw 'ID lama tidak dapat diverifikasi. Registrasi tidak diperluas.' }
        }
    }
    foreach ($family in $families) {
        $manifest = Get-HostManifest $InstallDir $family
        $members = @($state | Where-Object { $script:RdmBrowsers[$_.browser].Family -eq $family } | ForEach-Object { $_.browser }) +
            @($selected | Where-Object { $script:RdmBrowsers[$_].Family -eq $family })
        $entries = @()
        foreach ($browser in @($members | Select-Object -Unique)) {
            $previous = $state | Where-Object { $_.browser -eq $browser } | Select-Object -First 1
            $id = if ($browser -in $selected -and $ManualChromeId) { $ManualChromeId } elseif ($browser -in $selected) { $Stores.$browser.extensionId } else { $previous.extensionId }
            if ($id -cnotmatch '^[a-p]{32}$') { throw 'ID lama tidak dapat diverifikasi. Registrasi tidak diperluas.' }
            $entries += [pscustomobject]@{ browser = $browser; extensionId = $id; manifest = $manifest; manifestHash = '' }
        }
        $origins = @($entries | ForEach-Object { "chrome-extension://$($_.extensionId)/" } | Sort-Object -Unique)
        if ($family -eq 'chrome' -and 'chrome' -in $members -and (Test-Path -LiteralPath (Join-Path $InstallDir 'Ekstensi Browser\Chrome\manifest.json') -PathType Leaf)) {
            $origins = @(($origins + "chrome-extension://$script:BundledChromeId/") | Sort-Object -Unique)
        }
        New-Item -ItemType Directory -Force -Path (Split-Path $manifest -Parent) | Out-Null
        Write-IntegrationJson $manifest @{ name = $script:HostName; description = 'RDM browser native messaging host';
            path = $hostExe; type = 'stdio'; allowed_origins = $origins }
        $hash = (Get-FileHash -LiteralPath $manifest).Hash
        $moved = @($state | Where-Object { $script:RdmBrowsers[$_.browser].Family -eq $family -and $_.manifest -ne $manifest -and $_.manifestHash })
        foreach ($entry in $entries) { $entry.manifestHash = $hash }
        $state = @($state | Where-Object { $script:RdmBrowsers[$_.browser].Family -ne $family }) + $entries
        # Persist ownership before registration, so a failed registry write is still cleanable.
        Write-IntegrationJson (Get-StatePath $InstallDir) @($state)
        $key = Get-HostKey $family $RegistryRoot
        New-Item -Path $key -Force | Out-Null
        Set-Item -LiteralPath $key -Value $manifest
        $oldKey = Get-HostKey $family $RegistryRoot $script:OldHostName
        foreach ($old in Get-OldHostManifests $InstallDir $family) { Remove-HostRegistration $oldKey $old }
        foreach ($entry in $moved) {
            if ((Test-Path -LiteralPath $entry.manifest -PathType Leaf) -and (Get-FileHash -LiteralPath $entry.manifest).Hash -eq $entry.manifestHash) {
                Remove-Item -LiteralPath $entry.manifest
            }
        }
        $oldState = Join-Path $InstallDir 'browser-integration-state.json'
        if (Test-Path -LiteralPath $oldState) { Remove-Item -LiteralPath $oldState }
    }
    foreach ($offer in $offers) {
        if ($OpenStore) { Open-BrowserStore $offer.executable ([uri]$offer.storeUrl) }
        [pscustomobject]@{ browser = $offer.browser; storeOpened = [bool]$OpenStore;
            registered = [bool]$script:RdmBrowsers[$offer.browser].Family }
    }
}

# Points everything Setup recorded at the folder RDM runs from now. The manifests are
# written last: until then RDM still sees the old path and tries again on the next start.
function Move-Installation {
    param([string]$InstallDir, [string]$OldDir, [string]$RegistryRoot = 'HKCU:',
        [string]$Programs = [Environment]::GetFolderPath('Programs'), [string]$Desktop = [Environment]::GetFolderPath('Desktop'))
    function Convert-Text([string]$Text) {
        if ($Text -eq $OldDir) { return $InstallDir }
        return $Text.Replace("$OldDir\", "$InstallDir\").Replace("`"$OldDir`"", "`"$InstallDir`"")
    }
    $group = 'RDM - Reverse Download Manager'
    $uninstall = "$RegistryRoot\Software\Microsoft\Windows\CurrentVersion\Uninstall\{DA96B992-1692-40AE-A989-90C8480E5807}_is1"
    if ((Test-Path -LiteralPath $uninstall) -and (Get-Item -LiteralPath $uninstall).GetValue('Inno Setup: App Path') -eq $OldDir) {
        $entry = Get-Item -LiteralPath $uninstall
        if ($entry.GetValue('Inno Setup: Icon Group')) { $group = $entry.GetValue('Inno Setup: Icon Group') }
        foreach ($name in 'InstallLocation', 'DisplayIcon', 'UninstallString', 'QuietUninstallString', 'Inno Setup: App Path') {
            $value = $entry.GetValue($name)
            if ($value) { Set-ItemProperty -LiteralPath $uninstall -Name $name -Value (Convert-Text $value) }
        }
    }
    $shell = New-Object -ComObject WScript.Shell
    $links = @(Get-ChildItem -LiteralPath (Join-Path $Programs $group) -Filter '*.lnk' -ErrorAction SilentlyContinue) +
        @(Get-ChildItem -LiteralPath $Desktop -Filter 'RDM - Reverse Download Manager.lnk' -ErrorAction SilentlyContinue)
    foreach ($file in $links) {
        # A locked or damaged shortcut must not stop the browser connection from being repaired.
        try {
            $link = $shell.CreateShortcut($file.FullName)
            $changed = $false
            foreach ($property in 'TargetPath', 'Arguments', 'WorkingDirectory', 'IconLocation') {
                $value = $link.$property
                $moved = Convert-Text $value
                if ($moved -cne $value) { $link.$property = $moved; $changed = $true }
            }
            if ($changed) { $link.Save() }
        } catch { [Console]::Error.WriteLine("$($file.Name): $($_.Exception.Message)") }
    }
    $keys = [ordered]@{
        firefox = "$RegistryRoot\Software\Mozilla\NativeMessagingHosts\$script:HostName"
        edge = Get-HostKey 'edge' $RegistryRoot
        chrome = Get-HostKey 'chrome' $RegistryRoot
    }
    foreach ($family in $keys.Keys) {
        # A registration that belongs to another installation has another value and stays.
        if ((Test-Path -LiteralPath $keys[$family]) -and (Get-Item -LiteralPath $keys[$family]).GetValue('') -eq (Get-HostManifest $OldDir $family)) {
            Set-Item -LiteralPath $keys[$family] -Value (Get-HostManifest $InstallDir $family)
        }
    }
    $statePath = Get-StatePath $InstallDir
    $state = @(if (Test-Path -LiteralPath $statePath) { Get-Content -LiteralPath $statePath -Raw -Encoding UTF8 | ConvertFrom-Json | ForEach-Object { $_ } })
    foreach ($family in $keys.Keys) {
        $manifest = Get-HostManifest $InstallDir $family
        if (-not (Test-Path -LiteralPath $manifest -PathType Leaf)) { continue }
        $before = (Get-FileHash -LiteralPath $manifest).Hash
        $data = Get-Content -LiteralPath $manifest -Raw -Encoding UTF8 | ConvertFrom-Json
        $data.path = Join-Path $InstallDir 'rdm-native-host.exe'
        Write-IntegrationJson $manifest $data
        foreach ($entry in @($state | Where-Object { $_.manifest -eq (Get-HostManifest $OldDir $family) })) {
            $entry.manifest = $manifest
            # A manifest edited by hand keeps its mismatch, so it is still never overwritten.
            if ($entry.manifestHash -eq $before) { $entry.manifestHash = (Get-FileHash -LiteralPath $manifest).Hash }
        }
    }
    if ($state.Count) { Write-IntegrationJson $statePath @($state) }
}

function Remove-BrowserIntegration {
    param([string]$InstallDir, [string]$RegistryRoot = 'HKCU:')
    $state = @(Get-IntegrationState $InstallDir)
    foreach ($entry in @($state | Sort-Object manifest -Unique)) {
        # Legacy entries without a fingerprint are deliberately preserved, not guessed to be owned.
        if (-not $entry.manifestHash) { continue }
        $exists = Test-Path -LiteralPath $entry.manifest -PathType Leaf
        if ($exists -and (Get-FileHash -LiteralPath $entry.manifest).Hash -ne $entry.manifestHash) { continue }
        foreach ($name in $script:HostName, $script:OldHostName) {
            Remove-HostRegistration (Get-HostKey $script:RdmBrowsers[$entry.browser].Family $RegistryRoot $name) $entry.manifest
        }
        if ($exists) { Remove-Item -LiteralPath $entry.manifest }
    }
    foreach ($statePath in @((Get-StatePath $InstallDir), (Join-Path $InstallDir 'browser-integration-state.json'))) {
        if (Test-Path -LiteralPath $statePath) { Remove-Item -LiteralPath $statePath }
    }
}
