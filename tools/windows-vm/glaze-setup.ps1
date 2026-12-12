# First sign-in setup for the Glaze development VM (runs once from autounattend.xml).
# Installs the UTM guest tools (network, display and clipboard drivers, guest agent), then the
# OpenSSH server with the Mac's key, then developer settings. Log: C:\glaze-setup.log.
$ErrorActionPreference = 'Continue'
Start-Transcript -Path C:\glaze-setup.log -Append

$here = Split-Path -Parent $MyInvocation.MyCommand.Path

# 1. UTM guest tools: the virtio network driver is in here, so nothing below has a network before it.
$tools = Get-PSDrive -PSProvider FileSystem | ForEach-Object {
    Get-ChildItem -Path "$($_.Root)" -Filter 'utm-guest-tools*.exe' -ErrorAction SilentlyContinue
} | Select-Object -First 1
if ($tools) {
    Write-Host "Installing $($tools.FullName)"
    Start-Process -FilePath $tools.FullName -ArgumentList '/S' -Wait
} else {
    Write-Warning 'UTM guest tools not found on any drive; the network will not work.'
}

# 2. Wait for the network (the driver can take a minute to bind).
$deadline = (Get-Date).AddMinutes(5)
while ((Get-Date) -lt $deadline) {
    if (Test-Connection -ComputerName 1.1.1.1 -Count 1 -Quiet) { break }
    Start-Sleep -Seconds 5
}

# 3. OpenSSH server (a Feature on Demand; downloads from Windows Update).
if (-not (Get-Service sshd -ErrorAction SilentlyContinue)) {
    Add-WindowsCapability -Online -Name 'OpenSSH.Server~~~~0.0.1.0'
}
Set-Service sshd -StartupType Automatic
Start-Service sshd

# Key-only sign-in for administrators. Groups are given by SID: the Windows UI language may not be English.
$keys = Join-Path $here 'glaze-authorized_keys'
$adminKeys = 'C:\ProgramData\ssh\administrators_authorized_keys'
Copy-Item $keys $adminKeys -Force
icacls $adminKeys /inheritance:r /grant '*S-1-5-32-544:F' /grant '*S-1-5-18:F' | Out-Null

$config = 'C:\ProgramData\ssh\sshd_config'
(Get-Content $config) -replace '^#?PasswordAuthentication .*', 'PasswordAuthentication no' -replace '^#?KbdInteractiveAuthentication .*', 'KbdInteractiveAuthentication no' | Set-Content $config
if (-not (Select-String -Path $config -Pattern '^KbdInteractiveAuthentication' -Quiet)) { Add-Content $config 'KbdInteractiveAuthentication no' }
New-ItemProperty -Path 'HKLM:\SOFTWARE\OpenSSH' -Name DefaultShell -Value "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -PropertyType String -Force | Out-Null
if (-not (Get-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -ErrorAction SilentlyContinue)) {
    New-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -DisplayName 'OpenSSH Server (sshd)' -Enabled True -Direction Inbound -Protocol TCP -Action Allow -LocalPort 22 -Profile Any | Out-Null
} else {
    Set-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -Profile Any -Enabled True
}
Restart-Service sshd

# 4. Developer settings: long paths (Glaze tests 300-character paths), sideloading, no sleep.
reg add HKLM\SYSTEM\CurrentControlSet\Control\FileSystem /v LongPathsEnabled /t REG_DWORD /d 1 /f | Out-Null
reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock /v AllowDevelopmentWithoutDevLicense /t REG_DWORD /d 1 /f | Out-Null
powercfg /change standby-timeout-ac 0
powercfg /change monitor-timeout-ac 0
powercfg /hibernate off

New-Item -ItemType File -Path C:\glaze-setup.done -Force | Out-Null
Stop-Transcript
