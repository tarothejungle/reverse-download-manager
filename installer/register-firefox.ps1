param([string]$InstallDir = "$env:LOCALAPPDATA\Programs\RDLM", [switch]$Remove)
$ErrorActionPreference = 'Stop'
$name = 'com.rdlm.native_host'
$key = "HKCU:\Software\Mozilla\NativeMessagingHosts\$name"
$dir = Join-Path $InstallDir 'firefox-host'
$manifest = Join-Path $dir "$name.json"
$exe = Join-Path $InstallDir 'rdlm-native-host.exe'
if (Test-Path -LiteralPath $key) {
    $registered = (Get-Item -LiteralPath $key).GetValue('')
    if ($registered -ne $manifest) { throw 'Host Firefox milik instalasi lain. Registrasi tidak diubah.' }
}
if ($Remove) {
    if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key }
    if (Test-Path -LiteralPath $manifest) { Remove-Item -LiteralPath $manifest }
    return
}
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'RDM belum terpasang di lokasi yang dipilih.' }
$data = [ordered]@{
    name = $name; description = 'RDM - Reverse Download Manager'; path = $exe; type = 'stdio'
    allowed_extensions = @('rdm-firefox@rdlm.local')
}
New-Item -ItemType Directory -Force -Path $dir | Out-Null
[IO.File]::WriteAllText($manifest, ($data | ConvertTo-Json), [Text.UTF8Encoding]::new($false))
if (!(Test-Path -LiteralPath $key)) { New-Item -Path $key -Force | Out-Null }
Set-Item -LiteralPath $key -Value $manifest
Write-Host 'Host Firefox terdaftar. Buka RDM lalu klik ikon ekstensi untuk cek koneksi.'
