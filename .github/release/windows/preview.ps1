# Capture the installer alone, even on runners with no visible desktop.
param([string]$Installer)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace Emotion -Name Preview -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
public static extern IntPtr FindWindow(string className, string title);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool GetWindowRect(IntPtr handle, [System.Runtime.InteropServices.Out] int[] rect);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool PrintWindow(IntPtr handle, IntPtr dc, uint flags);
'@

$temp = [IO.Directory]::CreateTempSubdirectory('emotion-setup-').FullName
$setup = Start-Process $Installer -PassThru -Environment @{ TEMP = $temp; TMP = $temp }
try {
    $until = [DateTime]::UtcNow.AddSeconds(15)
    do {
        Start-Sleep -Milliseconds 200
        $window = [Emotion.Preview]::FindWindow('TWizardForm', 'Emotion Studio')
        if ($setup.HasExited -or [DateTime]::UtcNow -gt $until) { throw 'No setup window on this runner' }
    } until ($window -ne [IntPtr]::Zero)
    Start-Sleep -Milliseconds 600
    $rect = [int[]]::new(4)
    if (![Emotion.Preview]::GetWindowRect($window, $rect)) { throw 'Cannot measure setup window' }
    $bmp = [Drawing.Bitmap]::new(($rect[2] - $rect[0]), ($rect[3] - $rect[1]))
    $graphics = [Drawing.Graphics]::FromImage($bmp)
    $dc = $graphics.GetHdc()
    try {
        if (![Emotion.Preview]::PrintWindow($window, $dc, 2)) { throw 'Cannot capture setup window' }
    } finally {
        $graphics.ReleaseHdc($dc)
        $graphics.Dispose()
    }
    $bmp.Save("$env:RUNNER_TEMP\setup-preview.png", [Drawing.Imaging.ImageFormat]::Png)
} finally {
    if ($bmp) { $bmp.Dispose() }
    if (!$setup.HasExited) { $setup.Kill($true); $setup.WaitForExit() }
    # The bootstrapper can exit before its setup child releases the temporary EXE.
    for ($attempt = 0; $attempt -lt 12; $attempt++) {
        Start-Sleep -Milliseconds 250
        Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
        if (!(Test-Path $temp)) { break }
    }
    if (Test-Path $temp) { Write-Warning 'Preview cleanup deferred to runner teardown' }
}
