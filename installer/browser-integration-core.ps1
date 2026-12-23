$script:RdlmBrowsers = [ordered]@{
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
    foreach ($browser in $script:RdlmBrowsers.Keys) {
        $definition = $script:RdlmBrowsers[$browser]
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

function Get-HostKey([string]$Family, [string]$RegistryRoot) {
    $relative = switch ($Family) {
        'chrome' { 'Software\Google\Chrome\NativeMessagingHosts\com.rdlm.native_host' }
        'edge' { 'Software\Microsoft\Edge\NativeMessagingHosts\com.rdlm.native_host' }
        default { throw 'Keluarga native host tidak didukung.' }
    }
    return Join-Path $RegistryRoot $relative
}

function Get-IntegrationState([string]$InstallDir) {
    $path = Join-Path $InstallDir 'browser-integration-state.json'
    if (-not (Test-Path -LiteralPath $path)) { return @() }
    $state = Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($entry in @($state)) {
        if (-not $script:RdlmBrowsers.Contains($entry.browser) -or -not $script:RdlmBrowsers[$entry.browser].Family) {
            throw 'Catatan integrasi browser tidak valid. Tidak ada registrasi diubah.'
        }
        $family = $script:RdlmBrowsers[$entry.browser].Family
        $expected = Join-Path $InstallDir "com.rdlm.native_host.$family.json"
        $legacy = Join-Path $InstallDir "com.rdlm.native_host.$($entry.browser).json"
        if ($entry.manifest -ne $expected -and $entry.manifest -ne $legacy) {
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
        if (-not $script:RdlmBrowsers.Contains($browser)) { throw 'Browser tidak didukung.' }
        if ($ManualChromeId) {
            $offers += [pscustomobject]@{ browser = $browser; executable = $null; storeUrl = $null }
        } else {
            $exe = Find-Browser $script:RdlmBrowsers[$browser]
            if (-not $exe) { throw "$browser tidak terdeteksi. Tidak ada perubahan browser." }
            $problem = Get-StoreProblem $browser $Stores.$browser
            if ($problem) { throw "$browser`: $problem Tidak ada perubahan browser." }
            $offers += [pscustomobject]@{ browser = $browser; executable = $exe; storeUrl = $Stores.$browser.storeUrl }
        }
    }
    $families = @($selected | ForEach-Object { $script:RdlmBrowsers[$_].Family } | Where-Object { $_ } | Select-Object -Unique)
    $hostExe = Join-Path $InstallDir 'rdlm-native-host.exe'
    if ($families.Count -and -not (Test-Path -LiteralPath $hostExe -PathType Leaf)) { throw 'Native host RDM tidak ditemukan.' }
    foreach ($family in $families) {
        $key = Get-HostKey $family $RegistryRoot
        $manifest = Join-Path $InstallDir "com.rdlm.native_host.$family.json"
        $owners = @($state | Where-Object { $script:RdlmBrowsers[$_.browser].Family -eq $family })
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
        $manifest = Join-Path $InstallDir "com.rdlm.native_host.$family.json"
        $members = @($state | Where-Object { $script:RdlmBrowsers[$_.browser].Family -eq $family } | ForEach-Object { $_.browser }) +
            @($selected | Where-Object { $script:RdlmBrowsers[$_].Family -eq $family })
        $entries = @()
        foreach ($browser in @($members | Select-Object -Unique)) {
            $previous = $state | Where-Object { $_.browser -eq $browser } | Select-Object -First 1
            $id = if ($browser -in $selected -and $ManualChromeId) { $ManualChromeId } elseif ($browser -in $selected) { $Stores.$browser.extensionId } else { $previous.extensionId }
            if ($id -cnotmatch '^[a-p]{32}$') { throw 'ID lama tidak dapat diverifikasi. Registrasi tidak diperluas.' }
            $entries += [pscustomobject]@{ browser = $browser; extensionId = $id; manifest = $manifest; manifestHash = '' }
        }
        $origins = @($entries | ForEach-Object { "chrome-extension://$($_.extensionId)/" } | Sort-Object -Unique)
        if ($family -eq 'chrome' -and 'chrome' -in $members -and (Test-Path -LiteralPath (Join-Path $InstallDir 'browser-extension\manifest.json') -PathType Leaf)) {
            $origins = @(($origins + "chrome-extension://$script:BundledChromeId/") | Sort-Object -Unique)
        }
        Write-IntegrationJson $manifest @{ name = 'com.rdlm.native_host'; description = 'RDM browser native messaging host';
            path = $hostExe; type = 'stdio'; allowed_origins = $origins }
        $hash = (Get-FileHash -LiteralPath $manifest).Hash
        foreach ($entry in $entries) { $entry.manifestHash = $hash }
        $state = @($state | Where-Object { $script:RdlmBrowsers[$_.browser].Family -ne $family }) + $entries
        # Persist ownership before registration, so a failed registry write is still cleanable.
        Write-IntegrationJson (Join-Path $InstallDir 'browser-integration-state.json') @($state)
        $key = Get-HostKey $family $RegistryRoot
        New-Item -Path $key -Force | Out-Null
        Set-Item -LiteralPath $key -Value $manifest
    }
    foreach ($offer in $offers) {
        if ($OpenStore) { Open-BrowserStore $offer.executable ([uri]$offer.storeUrl) }
        [pscustomobject]@{ browser = $offer.browser; storeOpened = [bool]$OpenStore;
            registered = [bool]$script:RdlmBrowsers[$offer.browser].Family }
    }
}

function Remove-BrowserIntegration {
    param([string]$InstallDir, [string]$RegistryRoot = 'HKCU:')
    $state = @(Get-IntegrationState $InstallDir)
    foreach ($entry in @($state | Sort-Object manifest -Unique)) {
        # Legacy entries without a fingerprint are deliberately preserved, not guessed to be owned.
        if (-not $entry.manifestHash) { continue }
        $exists = Test-Path -LiteralPath $entry.manifest -PathType Leaf
        if ($exists -and (Get-FileHash -LiteralPath $entry.manifest).Hash -ne $entry.manifestHash) { continue }
        $key = Get-HostKey $script:RdlmBrowsers[$entry.browser].Family $RegistryRoot
        if ((Test-Path -LiteralPath $key) -and (Get-Item -LiteralPath $key).GetValue('') -eq $entry.manifest) {
            # Remove-ItemProperty rejects the empty name of the actual unnamed registry value.
            $parent = Get-Item -LiteralPath (Split-Path $key -Parent)
            $writable = $null
            try {
                $writable = $parent.OpenSubKey((Split-Path $key -Leaf), $true)
                if ($writable.GetValue('') -eq $entry.manifest) { $writable.DeleteValue('', $false) }
            } finally {
                if ($writable) { $writable.Dispose() }
                $parent.Dispose()
            }
            $remaining = Get-Item -LiteralPath $key
            if ($remaining.GetValueNames().Length -eq 0 -and $remaining.SubKeyCount -eq 0) { Remove-Item -LiteralPath $key }
        }
        if ($exists) { Remove-Item -LiteralPath $entry.manifest }
    }
    $statePath = Join-Path $InstallDir 'browser-integration-state.json'
    if (Test-Path -LiteralPath $statePath) { Remove-Item -LiteralPath $statePath }
}
