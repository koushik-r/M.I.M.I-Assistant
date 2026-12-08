param([string]$Version = 'latest', [string]$Repo = 'koushik-r/M.I.M.I-Assistant', [switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$app = Join-Path $env:LOCALAPPDATA 'Work Management'
$procs = 'Work Management', 'work-management', 'work-manager', 'Mimi', 'mimi-app', 'mimi-work-manager'

function Set-UserPath([string]$entry, [bool]$add) {
  $cur = [Environment]::GetEnvironmentVariable('Path', 'User'); if (-not $cur) { $cur = '' }
  $parts = @($cur -split ';' | Where-Object { $_ -and ($_.TrimEnd('\') -ne $entry.TrimEnd('\')) })
  if ($add) { $parts += $entry }
  [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User')
}

if ($Uninstall) {
  Get-Process -Name $procs -ErrorAction SilentlyContinue | Stop-Process -Force
  $u = Join-Path $app 'uninstall.exe'
  if (Test-Path $u) { Start-Process $u -ArgumentList '/S' -Wait }
  Set-UserPath $app $false
  Write-Host 'Work Management removed. Your settings and data (%APPDATA%\WorkManagement, %LOCALAPPDATA%\WorkManagement) were left in place.'
  return
}

if ($Version -notmatch '^(latest|v?[0-9A-Za-z.\-+]{1,40})$') { throw "Invalid -Version '$Version'." }
$base = if ($Version -eq 'latest') { "https://github.com/$Repo/releases/latest/download" } else { "https://github.com/$Repo/releases/download/$Version" }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("workmgmt-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
  foreach ($name in 'SHA256SUMS', 'WorkManagement-Setup.exe') {
    Write-Host "Downloading $name..."
    Invoke-WebRequest "$base/$name" -OutFile (Join-Path $tmp $name) -UseBasicParsing
  }
  $want = $null
  Get-Content (Join-Path $tmp 'SHA256SUMS') | ForEach-Object { if ($_ -match '^([0-9a-fA-F]{64})\s+\*?WorkManagement-Setup\.exe\s*$') { $want = $Matches[1].ToLower() } }
  $got = (Get-FileHash (Join-Path $tmp 'WorkManagement-Setup.exe') -Algorithm SHA256).Hash.ToLower()
  if (-not $want -or $want -ne $got) { throw 'Checksum mismatch for WorkManagement-Setup.exe - nothing was installed.' }

  $sig = Get-AuthenticodeSignature (Join-Path $tmp 'WorkManagement-Setup.exe')
  Write-Host ("Installer signature: {0}" -f $(if ($sig.Status -eq 'Valid') { $sig.SignerCertificate.Subject } else { $sig.Status }))
  Get-Process -Name $procs -ErrorAction SilentlyContinue | Stop-Process -Force
  try {
    Start-Process (Join-Path $tmp 'WorkManagement-Setup.exe') -ArgumentList '/S', '/R' -Wait
  } catch {
    Write-Host ''
    Write-Host 'Windows blocked the installer from running (likely Defender Attack Surface Reduction or AppLocker set by your administrator).' -ForegroundColor Yellow
    Write-Host "Ask IT to allow it, giving them this SHA256: $got" -ForegroundColor Yellow
    Write-Host "Release: https://github.com/$Repo/releases" -ForegroundColor Yellow
    throw
  }
  Set-UserPath $app $true
  Write-Host 'Installed Work Management. It starts now; the first run opens Settings so you can connect Azure DevOps.'
  Write-Host 'Open a new terminal to use:  work-manager --help'
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
