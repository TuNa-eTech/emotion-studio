$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!(Get-Command nasm.exe -ErrorAction SilentlyContinue)) {
    choco install nasm -y --no-progress
    "$env:ProgramFiles\NASM" >> $env:GITHUB_PATH
}
"LIBCLANG_PATH=$env:ProgramFiles\LLVM\bin" >> $env:GITHUB_ENV
# BtbN rotates its daily builds. Constrain the ABI and licence, verify the GitHub
# digest before extracting, and retain the exact build provenance for users.
$release = gh api repos/FFmpeg-Builds/FFmpeg-Builds/releases/latest | ConvertFrom-Json
$asset = $release.assets | Where-Object name -eq 'ffmpeg-n9.1-latest-win64-lgpl-shared-9.1.zip'
if (!$asset -or $asset.digest -notmatch '^sha256:[a-f0-9]{64}$') { throw 'FFmpeg 9.1 LGPL asset missing' }
$file = "$env:RUNNER_TEMP\ffmpeg.zip"
curl.exe -fLsS --retry 3 -o $file $asset.browser_download_url
if ("sha256:$((Get-FileHash $file).Hash)" -ne $asset.digest) { throw 'FFmpeg checksum mismatch' }
$dest = "$env:RUNNER_TEMP\ffmpeg"
Expand-Archive $file $dest
$root = (Get-ChildItem $dest -Directory -Filter 'ffmpeg-*' | Select-Object -First 1).FullName
if (!(Test-Path "$root\lib\avcodec.lib")) { throw 'FFmpeg import libraries missing' }
# Our software encoder does not use CUDA. ffmpeg-sys-fframes 9.0 detects
# optional headers with __has_include, but its CUDA shim cannot parse 9.1.
Rename-Item "$root\include\libavutil\hwcontext_cuda.h" hwcontext_cuda.h.disabled
"FFMPEG_DIR=$root" >> $env:GITHUB_ENV
"$root\bin" >> $env:GITHUB_PATH
@('FFmpeg shared libraries (LGPL)', $asset.name, $asset.digest, $asset.updated_at,
  'https://github.com/BtbN/FFmpeg-Builds', 'https://ffmpeg.org/download.html') |
    Set-Content "$root\FFmpeg-build.txt"
& "$root\bin\ffmpeg.exe" -version >> "$root\FFmpeg-build.txt"
