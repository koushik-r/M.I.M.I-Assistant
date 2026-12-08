$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'msvc-env.ps1')
$out = Join-Path $root 'release'
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path $out | Out-Null

if (-not $env:MIMI_SIGN_COMMAND -and $env:MIMI_TS_ACCOUNT) {   # Azure Trusted Signing configured: sign through scripts\sign.ps1
  $env:MIMI_SIGN_COMMAND = 'powershell -NoProfile -ExecutionPolicy Bypass -File "' + (Join-Path $PSScriptRoot 'sign.ps1') + '" "%1"'
}
& (Join-Path $root 'server\build-release.ps1')
if ($LASTEXITCODE) { throw 'Server build failed' }
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:USERPROFILE 'mimi-tauri-target' }
if ($env:MIMI_SIGN_COMMAND) {   # tauri signs mimi-app.exe and the installer with this command ("%1" = the file)
  $env:TAURI_CONFIG = (@{ bundle = @{ windows = @{ signCommand = $env:MIMI_SIGN_COMMAND } } } | ConvertTo-Json -Depth 5 -Compress)
} else {
  Write-Warning 'MIMI_SIGN_COMMAND is not set: the installer will be UNSIGNED and Windows Defender ASR (ransomware rule) may block it on managed machines.'
}
Push-Location (Join-Path $root 'client')
try { npm ci; if ($LASTEXITCODE) { throw 'npm ci failed' }; npm run app:build; if ($LASTEXITCODE) { throw 'tauri build failed' } } finally { Pop-Location }

$setup = Get-ChildItem (Join-Path $env:CARGO_TARGET_DIR 'release\bundle\nsis') -Filter '*-setup.exe' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $setup) { throw 'The installer was not produced.' }
$sig = (Get-AuthenticodeSignature $setup.FullName).Status
Write-Host "Installer signature: $sig"
if ($env:MIMI_SIGN_COMMAND -and $sig -ne 'Valid') { throw "Installer is not validly signed ($sig)." }
Copy-Item $setup.FullName (Join-Path $out 'Mimi-Setup.exe')   # the install script looks for this name
Copy-Item (Join-Path $PSScriptRoot 'install.ps1') $out
Get-ChildItem $out -Filter Mimi-Setup.exe | ForEach-Object { '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name } | Set-Content (Join-Path $out 'SHA256SUMS') -Encoding ascii
Get-ChildItem $out | Select-Object Name, @{n='MB';e={[math]::Round($_.Length/1MB,1)}}
