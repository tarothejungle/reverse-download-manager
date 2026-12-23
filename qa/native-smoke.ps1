param(
    [Parameter(Mandatory = $true)][string]$AppPath,
    [Parameter(Mandatory = $true)][string]$ArtifactDir,
    [switch]$VerifyNativeScroll,
    [string]$NodePath
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class RdlmSmokeNative {
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hwnd, int x, int y, int width, int height, bool repaint);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT point);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, int data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
    public struct POINT { public int X, Y; }
    public struct RECT { public int Left, Top, Right, Bottom; }
}
'@

[RdlmSmokeNative]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
if (Test-Path $ArtifactDir) { throw 'Use a new artifact directory to preserve previous QA evidence.' }
New-Item -ItemType Directory -Path $ArtifactDir | Out-Null
$ArtifactDir = (Resolve-Path $ArtifactDir).Path
$config = Join-Path $ArtifactDir 'config'
New-Item -ItemType Directory -Path $config | Out-Null
'{"apiEnabled":false,"port":15152}' | Set-Content (Join-Path $config 'settings.json')
$oldConfig = $env:RDLM_CONFIG_DIR
$env:RDLM_CONFIG_DIR = $config
$script:results = [System.Collections.Generic.List[object]]::new()
$process = $null
$fixtureProcess = $null
$script:qaWindow = [IntPtr]::Zero

function Assert-QaForeground {
    if ([RdlmSmokeNative]::GetForegroundWindow() -ne $script:qaWindow) {
        throw 'Isolated QA window lost foreground. Stopping desktop input.'
    }
}

function Find-Control([string]$Name) {
    $process.Refresh()
    $script:root = [System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty, $Name)
    $matches = $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition)
    foreach ($element in $matches) {
        if ($element.Current.IsEnabled) { return $element }
    }
    return $null
}

function Wait-For([scriptblock]$Condition, [string]$Description) {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        if ($script:qaWindow -ne [IntPtr]::Zero) { Assert-QaForeground }
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Timeout: $Description"
}

function Invoke-Control([string]$Name) {
    Wait-For { $null -ne (Find-Control $Name) } "control $Name"
    $control = Find-Control $Name
    Assert-QaForeground
    ([System.Windows.Automation.InvokePattern]$control.GetCurrentPattern(
        [System.Windows.Automation.InvokePattern]::Pattern)).Invoke()
}

function Set-ControlValue([string]$Name, [string]$Value) {
    Assert-QaForeground
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty, $Name)
    $elements = $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition)
    foreach ($element in $elements) {
        $pattern = $null
        if ($element.Current.IsEnabled -and $element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Edit -and $element.TryGetCurrentPattern(
            [System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
            $valuePattern = [System.Windows.Automation.ValuePattern]$pattern
            if (!$valuePattern.Current.IsReadOnly) {
                $valuePattern.SetValue($Value)
            } else {
                if ($valuePattern.Current.Value) { throw "Refusing to append into nonempty field: $Name" }
                $element.SetFocus()
                Wait-For {
                    $focused = [System.Windows.Automation.AutomationElement]::FocusedElement
                    $focused -and $focused.Current.Name -eq $Name
                } "focus $Name"
                foreach ($character in $Value.ToCharArray()) {
                    Assert-QaForeground
                    [RdlmSmokeNative]::PostMessage($process.MainWindowHandle, 0x102, [IntPtr][int]$character, [IntPtr]1) | Out-Null
                }
            }
            Wait-For { $valuePattern.Current.Value -eq $Value } "entered value for $Name"
            return
        }
    }
    throw "No editable ValuePattern: $Name"
}

function Save-Capture([string]$Name) {
    Assert-QaForeground
    $rect = [RdlmSmokeNative+RECT]::new()
    if (![RdlmSmokeNative]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { throw 'GetWindowRect failed' }
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $dc = $graphics.GetHdc()
    try {
        if (![RdlmSmokeNative]::PrintWindow($process.MainWindowHandle, $dc, 2)) { throw 'PrintWindow failed' }
    } finally { $graphics.ReleaseHdc($dc) }
    try { $bitmap.Save((Join-Path $ArtifactDir "$Name.png")) }
    finally { $graphics.Dispose(); $bitmap.Dispose() }
}

function Record([string]$Name) {
    $script:results.Add([pscustomobject]@{ check = $Name; status = 'PASS' })
}

function Scroll-To-Control([string]$Name) {
    Assert-QaForeground
    $saved = [RdlmSmokeNative+POINT]::new()
    [RdlmSmokeNative]::GetCursorPos([ref]$saved) | Out-Null
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    $samples = [System.Collections.Generic.List[object]]::new()
    $bottomInset = 40 * [RdlmSmokeNative]::GetDpiForWindow($process.MainWindowHandle) / 96
    try {
    do {
        Assert-QaForeground
        $control = Find-Control $Name
        $bounds = $script:root.Current.BoundingRectangle
        $samples.Add([pscustomobject]@{
            target = $Name
            found = ($null -ne $control)
            bounds = if ($control) { $control.Current.BoundingRectangle.ToString() } else { '' }
            offscreen = if ($control) { $control.Current.IsOffscreen } else { $true }
        })
        if ($control) {
            $rect = $control.Current.BoundingRectangle
            if (!$control.Current.IsOffscreen -and $rect.Width -gt 0 -and
                $rect.Height -ge 40 -and $rect.Top -ge $bounds.Top + 32 -and
                $rect.Bottom -le $bounds.Bottom - $bottomInset) {
                Start-Sleep -Milliseconds 400
                Assert-QaForeground
                $settled = Find-Control $Name
                if ($settled -and !$settled.Current.IsOffscreen -and
                    $settled.Current.BoundingRectangle.Bottom -le $bounds.Bottom - $bottomInset) { return }
            }
        }
        $x = [int]($bounds.Left + $bounds.Width / 2)
        $y = [int]($bounds.Top + $bounds.Height / 2)
        $point = [RdlmSmokeNative+POINT]::new()
        $point.X = $x
        $point.Y = $y
        if ([RdlmSmokeNative]::GetForegroundWindow() -ne $process.MainWindowHandle -or
            [RdlmSmokeNative]::GetAncestor([RdlmSmokeNative]::WindowFromPoint($point), 2) -ne $process.MainWindowHandle) {
            throw 'Refusing wheel input: isolated QA window not foreground or covered'
        }
        [RdlmSmokeNative]::SetCursorPos($x, $y) | Out-Null
        Start-Sleep -Milliseconds 150
        Assert-QaForeground
        [RdlmSmokeNative]::mouse_event(0x0800, 0, 0, -360, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Control not visibly reachable after scrolling: $Name"
    } finally {
        $samples | ConvertTo-Json | Set-Content (Join-Path $ArtifactDir ("scroll-" + ($Name -replace '[^a-zA-Z0-9]', '-') + '.json'))
        if ([RdlmSmokeNative]::GetForegroundWindow() -eq $script:qaWindow) {
            [RdlmSmokeNative]::SetCursorPos($saved.X, $saved.Y) | Out-Null
        }
    }
}

try {
    $process = Start-Process -FilePath $AppPath -PassThru `
        -RedirectStandardError (Join-Path $ArtifactDir 'stderr.txt') `
        -RedirectStandardOutput (Join-Path $ArtifactDir 'stdout.txt')
    Wait-For {
        $process.Refresh()
        if ($process.MainWindowHandle -eq [IntPtr]::Zero) { return $false }
        $rect = [RdlmSmokeNative+RECT]::new()
        [RdlmSmokeNative]::GetWindowRect($process.MainWindowHandle, [ref]$rect) | Out-Null
        return ($rect.Right - $rect.Left) -gt 200
    } 'native window'
    $script:qaWindow = $process.MainWindowHandle
    $script:root = [System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    Wait-For { $null -ne (Find-Control 'Belum ada unduhan HTTP/HLS') } 'empty download state'
    Save-Capture 'light-wide'
    Record 'Native window exposes empty state through UIA'
    Invoke-Control 'Tema: terang'
    Wait-For { (Test-Path (Join-Path $config 'ui-theme.txt')) -and (Get-Content (Join-Path $config 'ui-theme.txt') -Raw).Trim() -eq 'dark' } 'persisted dark theme'
    Wait-For { $null -ne (Find-Control 'Tema: gelap') } 'dark theme button'
    Save-Capture 'dark-wide'
    Record 'Theme toggle changes label and persists dark preference'
    Invoke-Control 'Tambah unduhan'
    Wait-For { $null -ne (Find-Control 'URL unduhan') } 'add dialog'
    if ($null -ne (Find-Control 'Tema: gelap')) { throw 'Background control enabled under modal' }
    Invoke-Control 'Tambahkan ke antrean'
    Wait-For { $null -ne (Find-Control 'Masukkan minimal satu URL.') } 'empty URL validation'
    Save-Capture 'add-validation'
    Record 'Add dialog blocks background; empty submission displays validation'
    Invoke-Control 'Batal'
    Invoke-Control 'Atur batas'
    Wait-For { $null -ne (Find-Control 'Batas unduhan aktif') } 'queue settings'
    Invoke-Control 'Tutup batas'
    Record 'Queue limit section opens and closes'
    Invoke-Control 'Pengaturan'
    Wait-For { $null -ne (Find-Control 'Kunci API RDM') } 'settings dialog'
    Save-Capture 'settings-dark'
    Invoke-Control 'Tutup'
    Record 'Settings dialog opens and closes without saving'
    Invoke-Control 'Browser'
    Wait-For { $null -ne (Find-Control 'Integrasi browser') } 'Browser page'
    Save-Capture 'chrome-dark'
    Invoke-Control 'Kembali ke unduhan'
    Wait-For { $null -ne (Find-Control 'Belum ada unduhan HTTP/HLS') } 'return to downloads'
    Record 'Browser navigation and return work without registration'
    if ($NodePath) {
        $fixtureInfo = Join-Path $ArtifactDir 'http-fixture.json'
        $fixtureProcess = Start-Process -FilePath $NodePath -ArgumentList @(
            ('"' + (Join-Path $PSScriptRoot 'http-fixture.cjs') + '"'), ('"' + $fixtureInfo + '"')
        ) -PassThru -RedirectStandardError (Join-Path $ArtifactDir 'http-stderr.txt')
        Wait-For { Test-Path $fixtureInfo } 'local HTTP fixture'
        $fixture = Get-Content $fixtureInfo -Raw | ConvertFrom-Json
        Invoke-Control 'Tambah unduhan'
        Wait-For { $null -ne (Find-Control 'URL unduhan') } 'download add dialog'
        Set-ControlValue 'URL unduhan' "http://127.0.0.1:$($fixture.port)/fixture.bin"
        Set-ControlValue 'Nama file (opsional, hanya untuk satu URL)' 'native-fixture.bin'
        Invoke-Control 'Tambahkan ke antrean'
        $outputFile = Join-Path $config 'Downloads\native-fixture.bin'
        Wait-For { (Test-Path $outputFile) -and (Get-Item $outputFile).Length -eq $fixture.bytes } 'completed GUI download file'
        Wait-For { $null -ne (Find-Control 'Selesai') } 'completed GUI row'
        $bytes = [System.IO.File]::ReadAllBytes($outputFile)
        for ($i = 0; $i -lt $bytes.Length; $i++) {
            if ($bytes[$i] -ne ($i % 251)) { throw "Downloaded payload mismatch at byte $i" }
        }
        Save-Capture 'download-completed'
        Record 'GUI submits local HTTP download; completed row and all 262144 bytes verified'
    }
    $dpi = [RdlmSmokeNative]::GetDpiForWindow($process.MainWindowHandle)
    Assert-QaForeground
    [RdlmSmokeNative]::MoveWindow($process.MainWindowHandle, 40, 40, [int](396 * $dpi / 96), [int](640 * $dpi / 96), $true) | Out-Null
    Wait-For {
        $theme = Find-Control 'Tema: gelap'
        $theme -and $theme.Current.BoundingRectangle.Right -le $script:root.Current.BoundingRectangle.Right
    } 'narrow reflow'
    Save-Capture 'dark-narrow'
    Invoke-Control 'Browser'
    Wait-For { $null -ne (Find-Control 'Integrasi browser') } 'narrow Browser page'
    Invoke-Control 'Kembali ke unduhan'
    Wait-For { $null -ne (Find-Control 'Tambah unduhan') } 'narrow downloads page'
    Record 'Narrow Browser page opens and returns to downloads'
    Invoke-Control 'Tambah unduhan'
    Wait-For { $null -ne (Find-Control 'URL unduhan') } 'narrow add dialog'
    Save-Capture 'add-narrow'
    if ($VerifyNativeScroll) {
        Scroll-To-Control 'Tambahkan ke antrean'
        Save-Capture 'add-narrow-scrolled'
        Record 'Narrow add dialog scroll reveals full submit control'
    }
    Invoke-Control 'Batal'
    Record 'Narrow window opens and cancels add dialog'
    Invoke-Control 'Tema: gelap'
    Wait-For { $null -ne (Find-Control 'Tema: terang') } 'light theme restored'
    Save-Capture 'light-narrow'
    Record 'Theme toggle returns to light at narrow width'
    if ($VerifyNativeScroll) {
    Invoke-Control 'Pengaturan'
    Wait-For { $null -ne (Find-Control 'Kunci API RDM') } 'narrow settings dialog'
    Scroll-To-Control 'Tutup'
    Save-Capture 'settings-narrow-scrolled'
    Invoke-Control 'Tutup'
    Wait-For { $null -ne (Find-Control 'Tema: terang') } 'settings closed'
    Record 'Narrow settings dialog scroll reveals close control and closes'
    }
    [pscustomobject]@{ dpi = $dpi; processId = $process.Id; app = $AppPath; checks = $script:results } |
        ConvertTo-Json -Depth 5 | Set-Content (Join-Path $ArtifactDir 'results.json')
} catch {
    $script:results.Add([pscustomobject]@{ check = $_.Exception.Message; status = 'FAIL' })
    $script:results | ConvertTo-Json | Set-Content (Join-Path $ArtifactDir 'failure.json')
    if ($process -and !$process.HasExited -and [RdlmSmokeNative]::GetForegroundWindow() -eq $script:qaWindow -and $script:qaWindow -ne [IntPtr]::Zero) { Save-Capture 'failure' }
    throw
} finally {
    $env:RDLM_CONFIG_DIR = $oldConfig
    if ($process -and !$process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (!$process.WaitForExit(10000)) { Write-Warning "QA process $($process.Id) did not exit gracefully" }
    }
    if ($fixtureProcess -and !$fixtureProcess.HasExited) { Stop-Process -Id $fixtureProcess.Id }
}
$script:results | Format-Table
