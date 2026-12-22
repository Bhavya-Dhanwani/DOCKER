# Sasta Docker installer for Windows (no administrator needed):
#   irm https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main/install.ps1 | iex
# From CMD:
#   powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main/install.ps1 | iex"
& { # a scope of its own: `iex` runs this in the user's session, which must not keep the setting below
$ErrorActionPreference = 'Stop'
# the computer's own CPU, not this shell's: an x64 PowerShell 7 on an ARM64 PC says AMD64 in $env:PROCESSOR_ARCHITECTURE, and the x64 installer refuses to run there
$cpu = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment').PROCESSOR_ARCHITECTURE
$arch = if ($cpu -eq 'ARM64') { 'arm64' } else { 'x64' }
$file = "SastaDocker-Setup-$arch.exe"
$url = "https://github.com/Bhavya-Dhanwani/DOCKER/releases/latest/download/$file"
$dest = Join-Path $env:TEMP $file
Write-Host "Downloading $file ..."
Invoke-WebRequest $url -OutFile $dest
Unblock-File $dest -ErrorAction SilentlyContinue   # downloaded by this script, so Windows does not show its "protected your PC" screen
Write-Host "Starting the installer ..."
# the installer asks which command to use (docker or sdocker); SASTA_CMD=sdocker answers it up front
$installerArgs = @(); if ($env:SASTA_CMD) { $installerArgs += "/CMDNAME=$($env:SASTA_CMD)" }
# an update keeps the data folder chosen the first time
$keep = [Environment]::GetEnvironmentVariable('RUST_DOCKER_HOME', 'User'); if ($keep) { $installerArgs += "/DATADIR=`"$keep`"" }
$p = if ($installerArgs) { Start-Process $dest -ArgumentList $installerArgs -PassThru } else { Start-Process $dest -PassThru }
$null = $p.Handle   # without this, ExitCode reads back empty
$p.WaitForExit()    # not -Wait: that also waits for the desktop app the installer's last page opens
Remove-Item $dest -ErrorAction SilentlyContinue
if ($p.ExitCode -ne 0) { throw "Sasta Docker was not installed (installer exit code $($p.ExitCode))." }
# the installer saved PATH and the data folder for new terminals; load them into this one too
$saved = @('Machine', 'User' | ForEach-Object { [Environment]::GetEnvironmentVariable('Path', $_) -split ';' })
$env:Path = (@($saved) + @($env:Path -split ';') | Where-Object { $_ } | Select-Object -Unique) -join ';'
$data = [Environment]::GetEnvironmentVariable('RUST_DOCKER_HOME', 'User')
if ($data) { $env:RUST_DOCKER_HOME = $data }
# the installer puts its folder last on the PATH; an older install elsewhere may have left the other choice before it
$cmd = if (@($saved | Where-Object { $_ })[-1] -like '*\Sasta Docker\cmd') { 'sdocker' } else { 'docker' }
Write-Host "Done. This terminal is ready:  $cmd run alpine echo hello   (if the Linux engine was not set up: $cmd vm init, which also installs WSL2)"
Write-Host "Terminals and editors that were already open (PowerShell 7, VS Code, ...) do not know the command yet: close and reopen them."
}
