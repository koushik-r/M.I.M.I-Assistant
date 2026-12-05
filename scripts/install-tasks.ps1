<#
.SYNOPSIS
  Registers two Windows scheduled tasks for the CURRENT user (no admin needed):
    <Prefix>Dispatcher : poller + queue worker, started at logon, restarted if it stops
    Mimi              : the desktop character, started at logon (skip with -SkipCompanion)
  Runs only while you are logged on, because Claude Code, git credentials and the repos live in
  your user profile.  Nothing is started unless you pass -StartNow.

.EXAMPLE
  .\install-tasks.ps1 -WhatIf          # show what would be registered
  .\install-tasks.ps1 -StartNow        # register and start
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [string]$ProjectDir = (Split-Path $PSScriptRoot -Parent),
    [string]$ConfigPath = (Join-Path (Split-Path $PSScriptRoot -Parent) 'config.yaml'),
    [string]$Prefix = 'Allstar',
    [switch]$SkipCompanion,
    [switch]$StartNow,
    [switch]$Force   # register even if `doctor` reports failures
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path $ConfigPath)) { throw "Config not found: $ConfigPath. Copy config.example.yaml to config.yaml and fill it in." }

# pythonw.exe = no console window
$py = (& py -c "import sys,os;print(os.path.join(os.path.dirname(sys.executable),'pythonw.exe'))").Trim()
if (-not (Test-Path $py)) { throw "pythonw.exe not found next to the Python interpreter ($py)." }

Write-Host "Running preflight (doctor)..."
Push-Location $ProjectDir
try { & py -m dispatcher --config $ConfigPath doctor; $doctorExit = $LASTEXITCODE } finally { Pop-Location }
if ($doctorExit -ne 0 -and -not $Force) { throw "doctor reported failures. Fix them, or re-run with -Force." }

$user = "$env:USERDOMAIN\$env:USERNAME"
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
$settings = New-ScheduledTaskSettingsSet `
    -MultipleInstances IgnoreNew `
    -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -StartWhenAvailable `
    -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) `
    -ExecutionTimeLimit ([TimeSpan]::Zero)

# ---- dispatcher ----
$dispName = "${Prefix}Dispatcher"
$dispAction = New-ScheduledTaskAction -Execute $py -WorkingDirectory $ProjectDir `
    -Argument "-m dispatcher --config `"$ConfigPath`" run --loop"
$dispTrigger = New-ScheduledTaskTrigger -AtLogOn -User $user
if ($PSCmdlet.ShouldProcess($dispName, "Register scheduled task: $py -m dispatcher run --loop")) {
    Register-ScheduledTask -TaskName $dispName -Action $dispAction -Trigger $dispTrigger `
        -Settings $settings -Principal $principal -Force `
        -Description "Azure DevOps card dispatcher (poller + one-at-a-time queue worker)." | Out-Null
    Write-Host "Registered $dispName"
}

# ---- companion (Mimi: the Electron app in companion.dir) ----
if (-not $SkipCompanion) {
    $mimiDir = (& py -c "import sys,yaml;print((yaml.safe_load(open(sys.argv[1])).get('companion') or {}).get('dir',''))" $ConfigPath).Trim()
    $electron = Join-Path $mimiDir 'node_modules\electron\dist\electron.exe'
    if (-not $mimiDir -or -not (Test-Path $electron)) { Write-Warning "Mimi's Electron app not found (companion.dir='$mimiDir'). Run 'npm ci' there first. Skipping the Mimi task." }
    else {
        Push-Location $ProjectDir
        try { & py -m dispatcher --config $ConfigPath companion setup | Out-Null } finally { Pop-Location }   # point her at events.jsonl
        $compAction = New-ScheduledTaskAction -Execute $electron -Argument '.' -WorkingDirectory $mimiDir
        $compTrigger = New-ScheduledTaskTrigger -AtLogOn -User $user
        $compTrigger.Delay = 'PT20S'
        $compSettings = New-ScheduledTaskSettingsSet -MultipleInstances IgnoreNew -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
        if ($PSCmdlet.ShouldProcess('Mimi', "Register scheduled task: $electron . (in $mimiDir)")) {
            Register-ScheduledTask -TaskName 'Mimi' -Action $compAction -Trigger $compTrigger `
                -Settings $compSettings -Principal $principal -Force `
                -Description "Mimi desktop companion (read-only view of the dispatcher)." | Out-Null
            Write-Host "Registered Mimi"
        }
    }
}

if ($StartNow -and -not $WhatIfPreference) {
    Start-ScheduledTask -TaskName $dispName
    if (-not $SkipCompanion -and (Get-ScheduledTask -TaskName 'Mimi' -ErrorAction SilentlyContinue)) { Start-ScheduledTask -TaskName 'Mimi' }
    Write-Host "Started."
}
Write-Host "Done. Check with:  Get-ScheduledTask -TaskName '${Prefix}*' | Get-ScheduledTaskInfo"
