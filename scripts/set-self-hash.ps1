# Records the SHA-256 of the just-compiled work-management.exe into client\src-tauri\self.sha256, a
# resource bundled next to work-manager.exe (see tauri.conf.json). sentinel.rs reads it at runtime and
# compares it against its own running bytes, the same self-tamper check work-manager.exe already gets
# from integrity_hash.rs -- except this one can't be compiled in (embedding it would change the exe,
# and so its own hash), so it ships as a plain file instead.
#
# Wired in automatically as tauri.conf.json's build.beforeBundleCommand: it runs after `tauri build`
# compiles work-management.exe and before the NSIS bundler packages the resources, so nothing else
# needs to call this by hand.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'client\src-tauri\target' }
$exe = Join-Path $targetDir 'release\work-management.exe'
if (-not (Test-Path $exe)) { throw "Not found: $exe (expected the client exe to already be built at this point)" }
$hash = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
Set-Content -Path (Join-Path $root 'client\src-tauri\self.sha256') -Value $hash -NoNewline -Encoding ascii
Write-Host "self.sha256 -> $hash"
