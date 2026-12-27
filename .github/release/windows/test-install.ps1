# Only run in a disposable Windows runner, never over a developer's installation.
param([string]$Installer, [string]$Payload)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$app = "$env:LOCALAPPDATA\Programs\Emotion Studio"
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Emotion Studio.lnk'
$registration = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\EmotionStudio_is1'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    (Test-Path $app) -or (Test-Path $link) -or (Test-Path $registration)) {
    throw 'Install smoke test requires a clean GitHub-hosted runner'
}

function Invoke-SilentSetup([string]$Executable) {
    $result = Start-Process -FilePath $Executable -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART' -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw "Setup failed with exit code $($result.ExitCode)" }
}

try {
    & "$PSScriptRoot\preview.ps1" -Installer $Installer
} catch {
    Write-Warning "Wizard preview unavailable: $_"
}
Invoke-SilentSetup $Installer
$exe = "$app\emotion-studio.exe"
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
if ($shortcut.TargetPath -ne $exe -or $shortcut.WorkingDirectory -ne $app -or
    $shortcut.IconLocation -notlike "$app\EmotionStudio.ico,*") { throw 'Invalid Start menu shortcut' }
if ((Get-ItemProperty $registration).DisplayVersion -ne $env:VERSION) { throw 'Incorrect uninstall entry' }

# Verify the complete installed payload, even on runners with runtimes already present.
Get-ChildItem $Payload -Recurse -File | ForEach-Object {
    $dest = Join-Path $app ([IO.Path]::GetRelativePath($Payload, $_.FullName))
    if ((Get-FileHash $dest).Hash -ne (Get-FileHash $_.FullName).Hash) { throw "Invalid file $dest" }
}
$pe = [System.Reflection.PortableExecutable.PEReader]::new([IO.File]::OpenRead($exe))
try {
    if ($pe.PEHeaders.PEHeader.Subsystem -ne 'WindowsGui') { throw 'Start menu would open a console' }
} finally {
    $pe.Dispose()
}

# Exercise the GUI executable's pipes, with no build tools or FFmpeg on PATH.
$helper = [IO.Directory]::CreateTempSubdirectory("emotion-cli-").FullName
$originalPath = $env:PATH
Push-Location $helper
try {
    $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
    if ((& $exe --version | Out-String).Trim() -ne "emotion-studio $env:VERSION") { throw 'Incorrect installed version' }
    Copy-Item $exe .\studio.exe
    Get-ChildItem "$app\*.dll" | Where-Object {
        $_.Name -in 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll' -or
        $_.Name -match '^(avcodec|avdevice|avfilter|avformat|avutil|swresample|swscale|postproc)-[0-9]+\.dll$'
    } | Copy-Item -Destination .
    if ((& .\studio.exe --help | Out-String) -notmatch 'studio schema') { throw 'Agent CLI failed' }
    # The helper must read stdin and write diagnostics before any IPC or provider call.
    $PSNativeCommandUseErrorActionPreference = $false
    $problem = ('x' * 131073) | & .\studio.exe ai propose --stdin 2>&1 | Out-String
    if ($LASTEXITCODE -ne 1 -or $problem -notmatch 'Plan exceeds 128 KiB') { throw 'Agent pipes failed' }
} finally {
    $PSNativeCommandUseErrorActionPreference = $true
    Pop-Location
    $env:PATH = $originalPath
    Remove-Item $helper -Recurse
}

# Neither a reinstall nor an uninstall may delete files outside the install manifest.
$marker = "$app\local-user-file.txt"
Set-Content $marker 'keep'
# Simulate the old Studio process remaining open while it finishes saving.
# Keep the runner's temporary projects and preferences separate from the installation.
$session = [IO.Directory]::CreateTempSubdirectory("studio-update-").FullName
$log = Join-Path $session "setup.log"
$parent = Start-Process "$env:SystemRoot\System32\ping.exe" -ArgumentList '127.0.0.1','-n','10' -WindowStyle Hidden -PassThru
try {
    $update = Start-Process $Installer -ArgumentList '/SP-', '/SILENT', '/NORESTART', '/NOCLOSEAPPLICATIONS',
        '/SUPPRESSMSGBOXES', "/STUDIOUPDATE=$($parent.Id)", "/LOG=`"$log`"" -Environment @{
            EMOTION_STUDIO_LIBRARY = "$session\projects"
            RUNE_PREFS_DIR = "$session\prefs"
        } -PassThru
    if (!$update.WaitForExit(90000)) { $update.Kill($true); throw 'Update timed out' }
    if (!$parent.HasExited -or $update.ExitCode -ne 0) { throw 'Update failed or ignored the running parent' }
    if (!(Select-String -Path $log -Pattern 'Launching updated Emotion Studio' -Quiet)) { throw 'No relaunch requested' }
    if ((Get-FileHash $exe).Hash -ne (Get-FileHash "$Payload\emotion-studio.exe").Hash) { throw 'Update payload differs' }
} finally {
    if (!$parent.HasExited) { $parent.Kill() }
    # The new GUI may already have exited on a runner without a graphics adapter.
    Get-Process -Name emotion-studio -ErrorAction SilentlyContinue | Where-Object Path -eq $exe |
        ForEach-Object { $_.Kill($true); $_.WaitForExit() }
}
Invoke-SilentSetup "$app\unins000.exe"
if ((Test-Path $link) -or (Test-Path $registration) -or (Get-Content $marker) -ne 'keep' -or
    (Get-ChildItem $app -Recurse -File | Where-Object FullName -ne $marker)) { throw 'Unexpected uninstall result' }
Remove-Item $marker
Remove-Item $app
'Verified unattended install, Start menu, app and agent, reinstall, uninstall and file preservation.'
