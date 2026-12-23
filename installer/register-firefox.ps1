param([string]$InstallDir = "$env:LOCALAPPDATA\Programs\RDM", [switch]$Remove)
$ErrorActionPreference = 'Stop'
$name = 'com.rdm.native_host'
$key = "HKCU:\Software\Mozilla\NativeMessagingHosts\$name"
$dir = Join-Path $InstallDir 'browser-host'
$manifest = Join-Path $dir "$name.firefox.json"
# Releases before 0.2.57 used another name and first their own folder.
$oldName = 'com.rdlm.native_host'
$oldKey = "HKCU:\Software\Mozilla\NativeMessagingHosts\$oldName"
$oldDir = Join-Path $InstallDir 'firefox-host'
$oldManifests = @((Join-Path $dir "$oldName.firefox.json"), (Join-Path $oldDir "$oldName.json"))
$exe = Join-Path $InstallDir 'rdm-native-host.exe'
if (Test-Path -LiteralPath $key) {
    $registered = (Get-Item -LiteralPath $key).GetValue('')
    if ($registered -ne $manifest) { throw 'Host Firefox milik instalasi lain. Registrasi tidak diubah.' }
}
function Remove-OldHost {
    if ((Test-Path -LiteralPath $oldKey) -and (Get-Item -LiteralPath $oldKey).GetValue('') -in $oldManifests) { Remove-Item -LiteralPath $oldKey }
    foreach ($path in $oldManifests) { if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path } }
    if ((Test-Path -LiteralPath $oldDir) -and -not (Get-ChildItem -LiteralPath $oldDir -Force)) { Remove-Item -LiteralPath $oldDir }
}
if ($Remove) {
    if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key }
    if (Test-Path -LiteralPath $manifest) { Remove-Item -LiteralPath $manifest }
    Remove-OldHost
    return
}
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'RDM belum terpasang di lokasi yang dipilih.' }
$data = [ordered]@{
    name = $name; description = 'RDM - Reverse Download Manager'; path = $exe; type = 'stdio'
    allowed_extensions = @('rdm-firefox@rdm.local')
}
New-Item -ItemType Directory -Force -Path $dir | Out-Null
[IO.File]::WriteAllText($manifest, ($data | ConvertTo-Json), [Text.UTF8Encoding]::new($false))
if (!(Test-Path -LiteralPath $key)) { New-Item -Path $key -Force | Out-Null }
Set-Item -LiteralPath $key -Value $manifest
Remove-OldHost
Write-Host 'Host Firefox terdaftar. Buka RDM lalu klik ikon ekstensi untuk cek koneksi.'
