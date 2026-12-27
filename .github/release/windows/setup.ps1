# Called after staging the app, FFmpeg and licences on the Windows release runner.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$name = "Emotion-Studio-$env:VERSION-windows-x64"
$payload = Join-Path $env:GITHUB_WORKSPACE $name
$installer = Join-Path $env:GITHUB_WORKSPACE "packages\$name.exe"
$mark = Join-Path $env:GITHUB_WORKSPACE 'crates\app\assets\brand\mark.png'
$compiler = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"

# Only ship the x64 redistributable CRT next to the app, never install it system-wide.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$crt = Get-Item "$vs\VC\Redist\MSVC\14.*\x64\Microsoft.VC*.CRT" |
    Sort-Object { [version]$_.Parent.Parent.Name } -Descending | Select-Object -First 1
if (!$crt) { throw 'Missing x64 Visual C++ redistributable' }
foreach ($file in 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll') {
    Copy-Item (Join-Path $crt.FullName $file) $payload
}

# Reuse the transparent studio mark at native Windows shortcut sizes and high DPI.
magick $mark -define 'icon:auto-resize=256,128,64,48,32,24,16' "$payload\EmotionStudio.ico"
magick $mark -background none -gravity center -extent 328x628 "$env:RUNNER_TEMP\setup-mark.png"
& $compiler /Qp "$PSScriptRoot\studio.iss"
& "$PSScriptRoot\test-install.ps1" -Installer $installer -Payload $payload
