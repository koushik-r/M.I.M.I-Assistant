# Builds the hardened release binary: static C runtime (no VC++ redistributable needed), symbols stripped, and the
# build machine's folder names (user name, cargo home, project path) remapped out of the binary's embedded strings.
$ErrorActionPreference = 'Stop'
$proj   = $PSScriptRoot
$cargo  = if ($env:CARGO_HOME)  { $env:CARGO_HOME }  else { Join-Path $env:USERPROFILE '.cargo' }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
$home_  = $env:USERPROFILE
# CARGO_ENCODED_RUSTFLAGS (0x1f-separated) instead of RUSTFLAGS: the paths below may contain spaces.
$flags = @('-C', 'target-feature=+crt-static',
           "--remap-path-prefix=$proj=mimi",
           "--remap-path-prefix=$cargo=cargo",
           "--remap-path-prefix=$rustup=rustup",
           "--remap-path-prefix=$home_=home")
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
Push-Location $proj
try { cargo build --release --locked; if ($LASTEXITCODE) { exit $LASTEXITCODE } } finally { Pop-Location }
Get-Item (Join-Path $proj 'target\release\mimi-work-manager.exe') | Select-Object Name, @{n='MB';e={[math]::Round($_.Length/1MB,2)}}
