# Signs files with Azure Trusted Signing (Artifact Signing) via signtool + the Azure.CodeSigning.Dlib.
# Used by package-release.ps1 through MIMI_SIGN_COMMAND; can also be run by hand:  .\sign.ps1 -Setup   or   .\sign.ps1 file.exe
# Needs env vars:  MIMI_TS_ENDPOINT (e.g. https://eus.codesigning.azure.net)  MIMI_TS_ACCOUNT  MIMI_TS_PROFILE
# Auth is the normal Azure chain (az login, or AZURE_CLIENT_ID/AZURE_TENANT_ID/AZURE_CLIENT_SECRET) for an identity holding
# the "Trusted Signing Certificate Profile Signer" role on the account.
param([Parameter(ValueFromRemainingArguments)][string[]]$Files, [switch]$Setup)
$ErrorActionPreference = 'Stop'
$tools = Join-Path $env:LOCALAPPDATA 'mimi-signing'

function Get-SignTool {
  $c = Get-Command signtool.exe -ErrorAction SilentlyContinue
  if ($c) { return $c.Source }
  $f = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1
  if ($f) { return $f.FullName }
  throw 'signtool.exe not found. Run: winget install Microsoft.WindowsSDK.10.0.22621  (or .\sign.ps1 -Setup)'
}
function Get-Dlib {
  Get-ChildItem $tools -Recurse -Filter Azure.CodeSigning.Dlib.dll -ErrorAction SilentlyContinue | Where-Object FullName -match 'x64' | Select-Object -First 1 -ExpandProperty FullName
}

if ($Setup) {
  New-Item -ItemType Directory -Force $tools | Out-Null
  if (-not (Get-Dlib)) {
    $nupkg = Join-Path $tools 'dlib.zip'
    Invoke-WebRequest 'https://www.nuget.org/api/v2/package/Microsoft.Trusted.Signing.Client' -OutFile $nupkg -UseBasicParsing
    Expand-Archive $nupkg (Join-Path $tools 'dlib') -Force; Remove-Item $nupkg
  }
  try { Get-SignTool | Out-Null } catch { winget install --id Microsoft.WindowsSDK.10.0.22621 -e --accept-package-agreements --accept-source-agreements }
  Write-Host "Ready. signtool: $(Get-SignTool)`nDlib: $(Get-Dlib)"
  return
}

foreach ($v in 'MIMI_TS_ENDPOINT', 'MIMI_TS_ACCOUNT', 'MIMI_TS_PROFILE') { if (-not (Get-Item "env:$v" -ErrorAction SilentlyContinue)) { throw "$v is not set." } }
$dlib = Get-Dlib; if (-not $dlib) { throw 'Azure.CodeSigning.Dlib.dll not found. Run: .\sign.ps1 -Setup' }
$meta = Join-Path $tools 'metadata.json'
@{ Endpoint = $env:MIMI_TS_ENDPOINT; CodeSigningAccountName = $env:MIMI_TS_ACCOUNT; CertificateProfileName = $env:MIMI_TS_PROFILE } | ConvertTo-Json | Set-Content $meta -Encoding ascii
$st = Get-SignTool
foreach ($f in $Files) {
  & $st sign /v /fd SHA256 /tr 'http://timestamp.acs.microsoft.com' /td SHA256 /dlib $dlib /dmdf $meta $f
  if ($LASTEXITCODE) { throw "Signing failed for $f" }
}
