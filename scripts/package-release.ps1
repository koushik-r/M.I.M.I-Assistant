<# Builds the files to attach to a GitHub release: release\Mimi.exe, release\mimi-work-manager.exe, release\install.ps1, release\SHA256SUMS.
   Nothing is uploaded; create the release yourself (or with `gh release create vX.Y.Z release\*`). #>
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root 'release'
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path $out | Out-Null

& (Join-Path $root 'server\build-release.ps1')
if ($LASTEXITCODE) { throw 'Server build failed' }
Push-Location (Join-Path $root 'client')
try { npm ci; if ($LASTEXITCODE) { throw 'npm ci failed' }; npx electron-builder --win; if ($LASTEXITCODE) { throw 'electron-builder failed' } } finally { Pop-Location }

Copy-Item (Join-Path $root 'client\dist\Mimi.exe') $out
Copy-Item (Join-Path $root 'server\target\release\mimi-work-manager.exe') $out
Copy-Item (Join-Path $PSScriptRoot 'install.ps1') $out
Get-ChildItem $out -Filter *.exe | ForEach-Object { '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name } | Set-Content (Join-Path $out 'SHA256SUMS') -Encoding ascii
Get-ChildItem $out | Select-Object Name, @{n='MB';e={[math]::Round($_.Length/1MB,1)}}
