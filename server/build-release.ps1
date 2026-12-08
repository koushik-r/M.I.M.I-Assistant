$ErrorActionPreference = 'Stop'
$proj   = $PSScriptRoot
. (Join-Path $proj '..\scripts\msvc-env.ps1')
$cargo  = if ($env:CARGO_HOME)  { $env:CARGO_HOME }  else { Join-Path $env:USERPROFILE '.cargo' }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
$home_  = $env:USERPROFILE
$flags = @('-C', 'target-feature=+crt-static',
           "--remap-path-prefix=$proj=mimi",
           "--remap-path-prefix=$cargo=cargo",
           "--remap-path-prefix=$rustup=rustup",
           "--remap-path-prefix=$home_=home")
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
Push-Location $proj
try { cargo build --release --locked; if ($LASTEXITCODE) { exit $LASTEXITCODE } } finally { Pop-Location }
Get-Item (Join-Path $proj 'target\release\mimi-work-manager.exe') | Select-Object Name, @{n='MB';e={[math]::Round($_.Length/1MB,2)}}

# Optional Authenticode signing. Unsigned, low-reputation executables are what Defender's ASR ransomware rule blocks.
# MIMI_SIGN_COMMAND is a command line with %1 where the file path goes, e.g.
#   signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /sha1 <thumbprint> "%1"
if ($env:MIMI_SIGN_COMMAND) {
  $exe = Join-Path $proj 'target\release\mimi-work-manager.exe'
  cmd /c ($env:MIMI_SIGN_COMMAND.Replace('%1', $exe))
  if ($LASTEXITCODE) { throw 'Signing mimi-work-manager.exe failed' }
}
