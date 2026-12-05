<#
.SYNOPSIS
  Stores the Azure DevOps PAT in YOUR user environment variable (default ADO_PAT).
  The token is typed at a hidden prompt: it is never put on a command line, in a file,
  in config.yaml or in the logs. Scheduled tasks started after this pick it up at next logon
  (or restart the task: Stop-ScheduledTask / Start-ScheduledTask).
#>
param([string]$Name = 'ADO_PAT')
$secure = Read-Host "Paste the PAT for $Name (Work Items: Read only)" -AsSecureString
$bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
try { $plain = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr) } finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
if (-not $plain) { throw "Empty token; nothing saved." }
[Environment]::SetEnvironmentVariable($Name, $plain, 'User')
Write-Host "Saved to the user environment as $Name. Open a new terminal to see it."
