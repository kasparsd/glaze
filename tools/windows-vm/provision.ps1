# Developer tools for the Glaze Windows VM. Safe to run again: each step skips what is installed.
#
#   tools/windows-vm/win.sh provision
#
# Installs, all arm64 native, from winget:
#   - Git
#   - Visual Studio Build Tools 2026: MSVC for ARM64, the Windows SDK and Clang (Rust's linker and
#     C dependencies; `ring` needs clang on Windows ARM64)
#   - rustup (the toolchain itself comes from rust-toolchain.toml on the first cargo run)
#   - .NET 10 SDK (WinUI 3 app, Glaze.Core and their tests)
$ErrorActionPreference = 'Stop'
$winget = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps\winget.exe'

function Install-Package([string]$id, [string[]]$extra = @()) {
    $listed = & $winget list --id $id --exact --source winget --accept-source-agreements 2>$null | Out-String
    if ($listed -match [regex]::Escape($id)) { Write-Host "ok        $id"; return }
    Write-Host "install   $id"
    & $winget install --id $id --exact --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity @extra
    # -1978335189: already installed. -1978335135 (0x8A150061) and 3010: installed, restart needed.
    if ($LASTEXITCODE -notin @(0, 3010, -1978335189, -1978335135)) {
        throw "winget install $id failed ($LASTEXITCODE)"
    }
}

Install-Package 'Git.Git'
$vsComponents = @(
    'Microsoft.VisualStudio.Workload.VCTools',
    'Microsoft.VisualStudio.Component.VC.Tools.ARM64',
    'Microsoft.VisualStudio.Component.Windows11SDK.26100',
    'Microsoft.VisualStudio.Component.VC.Llvm.Clang'
)
$vsAdd = ($vsComponents | ForEach-Object { "--add $_" }) -join ' '
Install-Package 'Microsoft.VisualStudio.BuildTools' @('--override', "--quiet --wait --norestart --nocache $vsAdd")

# An existing install gets any component added to the list since it was made.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = & $vswhere -products * -latest -property installationPath
$missing = $vsComponents | Where-Object { -not (& $vswhere -products * -latest -requires $_ -property installationPath) }
if ($missing) {
    Write-Host "add       $($missing -join ', ')"
    $installer = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\setup.exe"
    $modifyArgs = @('modify', '--installPath', "`"$vsPath`"", '--quiet', '--norestart', '--nocache') + ($missing | ForEach-Object { '--add', $_ })
    Start-Process -FilePath $installer -ArgumentList $modifyArgs -Wait
}

# cc-rs looks for clang on PATH; Visual Studio keeps it outside.
$llvmBin = Join-Path $vsPath 'VC\Tools\Llvm\ARM64\bin'
$machinePath = [Environment]::GetEnvironmentVariable('Path', 'Machine')
if ((Test-Path $llvmBin) -and ($machinePath -notlike "*$llvmBin*")) {
    [Environment]::SetEnvironmentVariable('Path', "$machinePath;$llvmBin", 'Machine')
    Write-Host "path      $llvmBin"
}
Install-Package 'Rustlang.Rustup'
Install-Package 'Microsoft.DotNet.SDK.10'

# Visual Studio Build Tools asks for a restart; `make win-ssh` then `Restart-Computer` does it.
# Tools installed above are on the machine PATH; new SSH sessions see them.
$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) { $env:Path += ";$cargoBin" }

# Summary. Native tools write notes to stderr; don't let PowerShell 5 turn them into errors.
$ErrorActionPreference = 'Continue'
Write-Host ''
git --version
(rustup --version 2>&1) | Select-Object -First 1
dotnet --version
(clang --version 2>&1) | Select-Object -First 1
if (Test-Path $vswhere) {
    & $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.ARM64 -property displayName
}
"{0:N1} GB free on C:" -f ((Get-PSDrive C).Free / 1GB)
