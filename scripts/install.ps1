param([string]$Version = 'latest', [string]$Repo = 'koushik-r/M.I.M.I-Assistant', [switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$app = Join-Path $env:LOCALAPPDATA 'Mimi'                   # the installer's per-user folder
$cli = $app                                                 # mimi-work-manager.exe sits next to Mimi.exe

function Set-UserPath([string]$entry, [bool]$add) {
  $cur = [Environment]::GetEnvironmentVariable('Path', 'User'); if (-not $cur) { $cur = '' }
  $parts = @($cur -split ';' | Where-Object { $_ -and ($_.TrimEnd('\') -ne $entry.TrimEnd('\')) })
  if ($add) { $parts += $entry }
  [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User')
}

if ($Uninstall) {
  Get-Process -Name 'Mimi', 'mimi-app', 'mimi-work-manager' -ErrorAction SilentlyContinue | Stop-Process -Force
  $u = Join-Path $app 'uninstall.exe'
  if (Test-Path $u) { Start-Process $u -ArgumentList '/S' -Wait }
  Set-UserPath $cli $false
  Write-Host 'Mimi removed. Your settings and data (%APPDATA%\Mimi, %LOCALAPPDATA%\Mimi) were left in place.'
  return
}

$token = $env:GITHUB_TOKEN
if (-not $token -and (Get-Command gh -ErrorAction SilentlyContinue)) { $token = (& gh auth token 2>$null) }
if (-not $token) { throw 'Not signed in to GitHub. Run `gh auth login` (or set GITHUB_TOKEN) and try again.' }
$h = @{ Authorization = "Bearer $token"; 'X-GitHub-Api-Version' = '2022-11-28'; 'User-Agent' = 'mimi-installer' }
$api = "https://api.github.com/repos/$Repo/releases/" + $(if ($Version -eq 'latest') { 'latest' } else { "tags/$Version" })

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("mimi-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
  Write-Host "Finding Mimi ($Version)..."
  $rel = Invoke-RestMethod $api -Headers $h
  foreach ($name in 'SHA256SUMS', 'Mimi-Setup.exe') {
    $a = $rel.assets | Where-Object name -eq $name
    if (-not $a) { throw "Release $($rel.tag_name) has no $name." }
    Write-Host "Downloading $name..."
    Invoke-WebRequest $a.url -Headers ($h + @{ Accept = 'application/octet-stream' }) -OutFile (Join-Path $tmp $name)
  }
  $want = $null
  Get-Content (Join-Path $tmp 'SHA256SUMS') | ForEach-Object { if ($_ -match '^([0-9a-fA-F]{64})\s+\*?Mimi-Setup\.exe\s*$') { $want = $Matches[1].ToLower() } }
  $got = (Get-FileHash (Join-Path $tmp 'Mimi-Setup.exe') -Algorithm SHA256).Hash.ToLower()
  if (-not $want -or $want -ne $got) { throw 'Checksum mismatch for Mimi-Setup.exe - nothing was installed.' }

  Get-Process -Name 'Mimi', 'mimi-app', 'mimi-work-manager' -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Process (Join-Path $tmp 'Mimi-Setup.exe') -ArgumentList '/S' -Wait
  Set-UserPath $cli $true
  Write-Host "Installed Mimi $($rel.tag_name). Open a new terminal and run:  mimi-work-manager --help"
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
