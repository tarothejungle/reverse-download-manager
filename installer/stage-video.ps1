param([string]$Source = "$PSScriptRoot\..\target\rdm-video-qa\tools")
$ErrorActionPreference = 'Stop'
$dest = "$PSScriptRoot\..\target\release\video-tools"
# QuickJS-NG v0.18.0: qjs-windows-x86_64.exe as qjs.exe, LICENSE as qjs-LICENSE.txt.
# BtbN/FFmpeg-Builds asset 896108268: ffmpeg-n8.1-latest-win64-lgpl-shared-8.1.zip
# SHA256 39bcbe33aabf98d123c4d4388a63ae076415985055298b126d99eb6de5faecdd; use bin/ except ffplay, plus LICENSE.txt.
$files = @{
    'qjs-LICENSE.txt' = '96f73f9d2a16c21a36b418f06073be26e7d6d5e7c1bc99756b21a4f2c74ef171'
    'LICENSE.txt' = 'da7eabb7bafdf7d3ae5e9f223aa5bdc1eece45ac569dc21b3b037520b4464768'
    'yt-dlp-LICENSE.txt' = '7e12e5df4bae12cb21581ba157ced20e1986a0508dd10d0e8a4ab9a4cf94e85c'
}
foreach ($line in Get-Content "$PSScriptRoot\video-tools.sha256") {
    $hash, $name = $line.Split(' ')
    $files[$name] = $hash
}
New-Item -ItemType Directory -Force -Path $dest | Out-Null
foreach ($name in $files.Keys) {
    $path = Join-Path $Source $name
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $files[$name]) { throw "SHA-256 sumber salah: $name" }
    Copy-Item -LiteralPath $path -Destination $dest
    if ((Get-FileHash -LiteralPath (Join-Path $dest $name) -Algorithm SHA256).Hash -ne $files[$name]) { throw "SHA-256 salinan salah: $name" }
}
# Clean only the previous release's verified Node files in portable builds.
$obsolete = @{
    'node.exe' = '48d1892809ac34d21aed7b21b3fbf6d6a4273b34a6637215e02f2d8fcefcb38e'
    'LICENSE' = '64baf6633cdbe45fcb8c0cabcb9c278b325b1ff1f828b51481d4e4e2b4c8c7c6'
}
foreach ($name in $obsolete.Keys) {
    $path = Join-Path $dest $name
    if ((Test-Path -LiteralPath $path -PathType Leaf) -and (Get-FileHash -LiteralPath $path).Hash -eq $obsolete[$name]) {
        Remove-Item -LiteralPath $path
    }
}
