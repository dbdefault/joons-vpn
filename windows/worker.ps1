param([Parameter(Mandatory)][ValidateSet('on','off','status','engine')][string]$Action)
$ErrorActionPreference = 'Stop'
$started = [datetime]::UtcNow.Ticks
$runtime = Join-Path $PSScriptRoot 'runtime'
$exe = Join-Path $runtime 'mihomo.exe'
$intent = Join-Path $runtime 'enabled'
$taskName = 'JOONS3_VPN_engine'
$resume = Join-Path $runtime 'resume-proxy'
$proxy = Join-Path $runtime 'proxy.ps1'
function ProxyAction([string]$Operation) {
    $pin = [IO.File]::ReadAllText("$runtime\proxy.sha256").Trim()
    if ((Get-FileHash -LiteralPath $proxy).Hash -ne $pin) { throw 'Proxy adapter integrity failure' }
    & $proxy -Action $Operation
}
$expected = (Get-Content "$runtime\expected.txt" -Raw).Trim()
function Engine {
    Get-Process -Name mihomo -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
}
function Tunnel {
    (Get-NetAdapter -Name 'JOONS-TUN' -ErrorAction SilentlyContinue).Status -eq 'Up'
}
function Integrity {
    $manifest = Get-Content "$runtime\manifest.json" -Raw | ConvertFrom-Json
    foreach ($name in 'mihomo.exe','geosite.dat','geoip.dat','config.yaml') {
        if ((Get-FileHash "$runtime\$name").Hash -ne $manifest.files.$name) { throw 'Asset integrity check failed' }
    }
}
function ControllerReply($web, [int]$timeoutMs) {
    if ($timeoutMs -le 0) { return $false }
    $request = $web.DownloadStringTaskAsync([Uri]'http://127.0.0.1:19091/proxies/EXIT')
    if (!$request.Wait($timeoutMs)) { $web.CancelAsync(); return $false }
    return (($request.Result | ConvertFrom-Json).now -ceq 'SEATTLE')
}
function Selected([int]$timeoutMs = 3000) {
    $p = @(Engine)
    if ($p.Count -ne 1 -or !(Tunnel)) { return $false }
    $listener = Get-NetTCPConnection -State Listen -LocalAddress 127.0.0.1 -LocalPort 19091 -ErrorAction SilentlyContinue
    if (!$listener -or $listener.OwningProcess -ne $p[0].Id) { return $false }
    $line = Get-Content "$runtime\config.yaml" | Where-Object { $_ -cmatch '^secret: ' }
    $auth = $line.Substring(8).Trim().Trim([char]39,[char]34)
    $web = New-Object Net.WebClient
    try {
        $web.Proxy = $null
        $web.Headers['Authorization'] = "Bearer $auth"
        ControllerReply $web $timeoutMs
    } catch { $false } finally { $web.Dispose() }
}
function Probe {
    if (!(Selected)) { return '' }
    foreach ($url in 'https://api.ipify.org','https://ipv4.icanhazip.com') {
        $ip = & "$env:SystemRoot\System32\curl.exe" -q -4 -fs --noproxy '*' --max-time 7 $url
        if ($LASTEXITCODE -eq 0 -and $ip -is [string] -and $ip.Trim() -match '^\d{1,3}(\.\d{1,3}){3}$') { return $ip.Trim() }
    }
    return ''
}
function Wait-TunnelDown {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ((Tunnel) -and $timer.Elapsed.TotalSeconds -lt 10) { Start-Sleep -Milliseconds 300 }
    if ((Engine) -or (Tunnel)) { throw 'Tunnel shutdown not confirmed' }
}
function Resume-Proxy {
    if (Test-Path $resume) {
        ProxyAction restore | Out-Null
        [IO.File]::Delete($resume)
    }
}
function Disable-Managed {
    [IO.File]::Delete($intent)
    Stop-ScheduledTask -TaskName $taskName
    foreach ($p in @(Engine)) { if (!$p.HasExited) { $p.Kill(); $null = $p.WaitForExit(5000) } }
    Wait-TunnelDown
    if ((Get-ScheduledTask $taskName).State -eq 'Running') { throw 'Engine task still running' }
    Resume-Proxy
}
if ($Action -eq 'engine') {
    try {
    for ($attempt=0; $attempt -lt 2 -and (Test-Path $intent); $attempt++) {
        Integrity
        if ((Engine) -or (Tunnel) -or (Get-NetAdapter -Name UCSS -ErrorAction SilentlyContinue).Status -eq 'Up') { exit 1 }
        $p = Start-Process $exe -WorkingDirectory $runtime -ArgumentList "-d `"$runtime`" -f `"$runtime\config.yaml`"" -PassThru -WindowStyle Hidden
        try {
            $failures = 0
            while (!$p.WaitForExit(30000) -and (Test-Path $intent)) {
                if ((Probe) -eq $expected) { $failures = 0 } else { $failures++ }
                if ($failures -ge 2) { break }
            }
        } finally {
            if (!$p.HasExited) { $p.Kill(); $null = $p.WaitForExit(5000) }
        }
    }
    } finally {
        $unexpected = Test-Path $intent
        [IO.File]::Delete($intent)
        if ($unexpected -and (Test-Path $resume)) {
            Wait-TunnelDown
            Resume-Proxy
        }
    }
    exit 1
}
$reply = [ordered]@{id=[guid]::NewGuid().ToString('N');started=$started;ok=$false;connected=$false;mode='unknown';ip='';message='Operation failed'}
$lock = $null
$initiated = $false
try {
    $reply.message = 'Another operation is running'
    $lock = [IO.File]::Open("$runtime\switch.lock",'OpenOrCreate','ReadWrite','None')
    $reply.message = 'Tunnel check failed'
    if ($Action -eq 'off') {
        $reply.message = 'Tunnel shutdown not confirmed'
        Disable-Managed
    }
    if ($Action -eq 'on' -and !(Engine)) {
        $reply.message = 'Conflicting tunnel or listener'
        $handoff = (Test-Path $proxy) -and (ProxyAction active)
        if ((Tunnel) -or (!$handoff -and (Get-NetAdapter -Name UCSS -ErrorAction SilentlyContinue).Status -eq 'Up') -or
            (Get-NetTCPConnection -State Listen -LocalPort 17891,19091 -ErrorAction SilentlyContinue)) { throw 'conflict' }
        $reply.message = 'Runtime integrity check failed'
        Integrity
        if ($handoff) {
            $reply.message = 'Proxy handoff failed'
            [IO.File]::WriteAllText($resume,$reply.id)
            $initiated = $true
            ProxyAction pause | Out-Null
        }
        $reply.message = 'Engine startup failed'
        $initiated = $true
        [IO.File]::WriteAllText($intent,$reply.id)
        Start-ScheduledTask $taskName
        $timer = [Diagnostics.Stopwatch]::StartNew()
        while ($timer.Elapsed.TotalSeconds -lt 35) {
            $remaining = [int](35000 - $timer.ElapsedMilliseconds)
            if (Selected ([Math]::Min(3000, $remaining))) { break }
            if (!(Test-Path $intent)) { throw 'stopped' }
            Start-Sleep -Milliseconds 500
        }
    }
    if ($Action -ne 'on' -and !(Engine) -and !(Tunnel) -and (Get-ScheduledTask $taskName).State -eq 'Ready' -and !(Test-Path $resume)) {
        $reply.mode = 'off'; $reply.ok = $true; $reply.message = 'JOONS VPN off'
    } else {
        $reply.mode = 'unverified'
        $reply.message = 'Seattle exit not verified'
        $reply.ip = Probe
        if ($reply.ip -ne $expected -or !(Selected)) { throw 'unverified' }
        $reply.mode = 'seattle'; $reply.ok = $true; $reply.connected = $true; $reply.message = 'Seattle verified'
    }
} catch {
    if ($initiated) {
        try { Disable-Managed; $reply.mode='off'; $reply.message += '; rolled back' }
        catch { $reply.mode='unknown'; $reply.message='Check tunnel: rollback not confirmed' }
    }
} finally {
    if ($lock) { $lock.Dispose() }
    $file = "$PSScriptRoot\$Action.json"
    $temp = "$file.$($reply.id)"
    [IO.File]::WriteAllText($temp, ($reply | ConvertTo-Json -Compress))
    if (Test-Path $file) { [IO.File]::Replace($temp,$file,[System.Management.Automation.Language.NullString]::Value) } else { [IO.File]::Move($temp,$file) }
}
