<#
  Installs Mimi without cloning the repository.

    irm https://github.com/koushik-r/M.I.M.I-Assistant/releases/latest/download/install.ps1 | iex

  Downloads the latest release (Mimi.exe + mimi-work-manager.exe), checks them against SHA256SUMS, installs them to
  %LOCALAPPDATA%\Programs\Mimi, adds that folder to your user PATH and creates a Start Menu shortcut.
  Nothing needs administrator rights. Options (when saved and run as a file):
    -Version v1.2.0   install a specific release     -Uninstall   remove Mimi (your data and settings are kept)
#>
param([string]$Version = 'latest', [string]$Repo = 'koushik-r/M.I.M.I-Assistant', [switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$dir = Join-Path $env:LOCALAPPDATA 'Programs\Mimi'
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Mimi.lnk'

function Set-UserPath([string]$entry, [bool]$add) {
  $cur = [Environment]::GetEnvironmentVariable('Path', 'User'); if (-not $cur) { $cur = '' }
  $parts = @($cur -split ';' | Where-Object { $_ -and ($_.TrimEnd('\') -ne $entry.TrimEnd('\')) })
  if ($add) { $parts += $entry }
  [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User')
}

if ($Uninstall) {
  Get-Process -Name 'Mimi', 'mimi-work-manager' -ErrorAction SilentlyContinue | Stop-Process -Force
  Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
  Remove-Item -Force $lnk -ErrorAction SilentlyContinue
  Set-UserPath $dir $false
  Write-Host 'Mimi removed. Your settings and data (%APPDATA%\Mimi, %LOCALAPPDATA%\Mimi) were left in place.'
  return
}

$base = if ($Version -eq 'latest') { "https://github.com/$Repo/releases/latest/download" } else { "https://github.com/$Repo/releases/download/$Version" }
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("mimi-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
  Write-Host "Downloading Mimi ($Version)..."
  foreach ($f in 'SHA256SUMS', 'Mimi.exe', 'mimi-work-manager.exe') { Invoke-WebRequest "$base/$f" -OutFile (Join-Path $tmp $f) }
  $sums = @{}
  Get-Content (Join-Path $tmp 'SHA256SUMS') | ForEach-Object { if ($_ -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') { $sums[$Matches[2].Trim()] = $Matches[1].ToLower() } }
  foreach ($f in 'Mimi.exe', 'mimi-work-manager.exe') {
    $got = (Get-FileHash (Join-Path $tmp $f) -Algorithm SHA256).Hash.ToLower()
    if ($sums[$f] -ne $got) { throw "Checksum mismatch for $f - nothing was installed." }
  }
  Get-Process -Name 'Mimi', 'mimi-work-manager' -ErrorAction SilentlyContinue | Stop-Process -Force
  New-Item -ItemType Directory -Force -Path $dir | Out-Null
  foreach ($f in 'Mimi.exe', 'mimi-work-manager.exe') { Move-Item -Force (Join-Path $tmp $f) (Join-Path $dir $f) }
  Set-UserPath $dir $true
  $s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
  $s.TargetPath = Join-Path $dir 'Mimi.exe'; $s.WorkingDirectory = $dir; $s.Save()
  Write-Host "Installed to $dir"
  Write-Host 'Open a new terminal, then run:  mimi-work-manager --help     (or start "Mimi" from the Start menu)'
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
