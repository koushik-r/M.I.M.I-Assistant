$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'msvc-env.ps1')
$out = Join-Path $root 'release'
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path $out | Out-Null

& (Join-Path $root 'server\build-release.ps1')
if ($LASTEXITCODE) { throw 'Server build failed' }
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:USERPROFILE 'wm-tauri-target' }
$cv = [regex]::Match((Get-Content (Join-Path $root 'client\src-tauri\Cargo.toml') -Raw), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
$tv = (Get-Content (Join-Path $root 'client\src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
if ($cv -ne $tv) { throw "Version mismatch: Cargo.toml says $cv but tauri.conf.json says $tv. The app compares its own version (Cargo.toml) with the latest release, so they must match." }
Push-Location (Join-Path $root 'client')
try { npm ci; if ($LASTEXITCODE) { throw 'npm ci failed' }; npm run app:build; if ($LASTEXITCODE) { throw 'tauri build failed' } } finally { Pop-Location }

$setup = Get-ChildItem (Join-Path $env:CARGO_TARGET_DIR 'release\bundle\nsis') -Filter '*-setup.exe' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $setup) { throw 'The installer was not produced.' }
Copy-Item $setup.FullName (Join-Path $out 'WorkManagement-Setup.exe')   # the install script looks for this name
Copy-Item (Join-Path $PSScriptRoot 'install.ps1') $out
Get-ChildItem $out -Filter WorkManagement-Setup.exe | ForEach-Object { '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name } | Set-Content (Join-Path $out 'SHA256SUMS') -Encoding ascii
# Release notes for this version, taken from CHANGELOG.md (falls back to the Unreleased section)
$ver = (Get-Content (Join-Path $root 'client\src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
$log = Get-Content (Join-Path $root 'CHANGELOG.md') -Raw
$m = [regex]::Match($log, '(?ms)^## \[?' + [regex]::Escape($ver) + '\]?[^\r\n]*\r?\n(.*?)(?=^## |\z)')
if (-not $m.Success) { $m = [regex]::Match($log, '(?ms)^## \[?Unreleased\]?[^\r\n]*\r?\n(.*?)(?=^## |\z)') }
if ($m.Success) { $m.Groups[1].Value.Trim() | Set-Content (Join-Path $out 'RELEASE_NOTES.md') -Encoding utf8 } else { Write-Warning "No release notes found for $ver in CHANGELOG.md" }
Get-ChildItem $out | Select-Object Name, @{n='MB';e={[math]::Round($_.Length/1MB,1)}}
