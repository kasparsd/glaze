# Runs a command in the signed-in desktop session of the VM. SSH sessions have no desktop, so
# GUI apps started from them never appear and can't be captured. A one-shot scheduled task with
# an interactive logon runs in the session of the user who signed in at the console.
#
#   desktop.ps1 -Command '<powershell>' [-Wait] [-TimeoutSeconds 120]
#   desktop.ps1 -Screenshot C:\path\shot.png        capture the whole screen
param(
    [string]$Command,
    [string]$Screenshot,
    [switch]$Wait,
    [int]$TimeoutSeconds = 120
)
$ErrorActionPreference = 'Stop'

if ($Screenshot) {
    $Wait = $true
    $Command = @"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class Dpi { [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(System.IntPtr v); }'
[Dpi]::SetProcessDpiAwarenessContext([IntPtr]-4) | Out-Null
`$b = [System.Windows.Forms.SystemInformation]::VirtualScreen
`$bmp = New-Object System.Drawing.Bitmap `$b.Width, `$b.Height
`$g = [System.Drawing.Graphics]::FromImage(`$bmp)
`$g.CopyFromScreen(`$b.Left, `$b.Top, 0, 0, `$bmp.Size)
`$bmp.Save('$Screenshot', [System.Drawing.Imaging.ImageFormat]::Png)
"@
}
if (-not $Command) { throw 'Give -Command or -Screenshot' }

$name = "glaze-desktop-$([guid]::NewGuid().ToString('N').Substring(0, 8))"
$dir = Join-Path $env:TEMP $name
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$script = Join-Path $dir 'run.ps1'
$log = Join-Path $dir 'out.log'
$done = Join-Path $dir 'done'
Set-Content -Path $script -Encoding UTF8 -Value @"
try { & { $Command } *> '$log' } catch { `$_ | Out-File -Append '$log' }
New-Item -ItemType File '$done' | Out-Null
"@

$action = New-ScheduledTaskAction -Execute 'powershell.exe' `
    -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$script`""
$principal = New-ScheduledTaskPrincipal -UserId ([System.Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive
Register-ScheduledTask -TaskName $name -Action $action -Principal $principal | Out-Null
try {
    Start-ScheduledTask -TaskName $name
    if ($Wait) {
        $end = (Get-Date).AddSeconds($TimeoutSeconds)
        while (-not (Test-Path $done)) {
            if ((Get-Date) -gt $end) { throw "Timed out after $TimeoutSeconds s" }
            Start-Sleep -Milliseconds 250
        }
        if (Test-Path $log) { Get-Content $log }
    } else {
        Start-Sleep -Seconds 1
    }
} finally {
    Unregister-ScheduledTask -TaskName $name -Confirm:$false
}
