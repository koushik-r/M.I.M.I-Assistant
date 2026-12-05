<#
.SYNOPSIS  Stops and removes the scheduled tasks. Does not delete the queue, logs or summary file.
#>
[CmdletBinding(SupportsShouldProcess)]
param([string]$Prefix = 'Allstar')
$ErrorActionPreference = 'Stop'
foreach ($n in "${Prefix}Dispatcher", "Mimi") {
    $t = Get-ScheduledTask -TaskName $n -ErrorAction SilentlyContinue
    if (-not $t) { Write-Host "$n : not registered"; continue }
    if ($PSCmdlet.ShouldProcess($n, 'Stop and unregister')) {
        Stop-ScheduledTask -TaskName $n -ErrorAction SilentlyContinue
        Unregister-ScheduledTask -TaskName $n -Confirm:$false
        Write-Host "$n : removed"
    }
}
Write-Host "A card that was Running when the task stopped becomes Failed on the next start (crash recovery)."
