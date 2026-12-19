param([Parameter(Mandatory)][ValidateSet('on','off','status','exit')][string]$Action)
$ErrorActionPreference = 'Stop'
try {
    if ($Action -eq 'exit') { $Action = 'status' }
    $file = Join-Path $PSScriptRoot "$Action.json"
    $old = if (Test-Path $file) { ([IO.File]::ReadAllText($file) | ConvertFrom-Json).id }
    $scheduler = New-Object -ComObject Schedule.Service
    $scheduler.Connect()
    $task = $scheduler.GetFolder('\').GetTask("JOONS3_VPN_$Action")
    if ($task.State -eq 4) { throw 'busy' }
    $start = [DateTime]::UtcNow
    $null = $task.Run($null)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.Elapsed.TotalSeconds -lt 125) {
        Start-Sleep -Milliseconds 250
        if (!(Test-Path $file)) { continue }
        $text = [IO.File]::ReadAllText($file)
        $result = $text | ConvertFrom-Json
        if ($result.id -and $result.id -ne $old -and $result.started -ge $start.Ticks) {
            $result | Select-Object ok,connected,mode,ip,message | ConvertTo-Json -Compress
            if (!$result.ok) { exit 1 }
            exit 0
        }
    }
    throw 'timeout'
} catch {
    $reason = switch ($_.Exception.Message) {
        busy { 'Request already running; check status' }
        timeout { 'Result unknown; check status before retrying' }
        default { "Cannot access the installed VPN task or result (line $($_.InvocationInfo.ScriptLineNumber))" }
    }
    @{ok=$false;connected=$false;mode='unknown';ip='';message=$reason} | ConvertTo-Json -Compress
    exit 1
}
