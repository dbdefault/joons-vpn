#Requires -RunAsAdministrator
param(
    [Parameter(Mandatory)][ipaddress]$ExpectedIP,
    [string]$SourceRuntime = 'C:\Program Files\JOONS VPN\runtime'
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\profile.ps1"
if ($ExpectedIP.AddressFamily -ne 'InterNetwork') { throw 'Expected an IPv4 address' }
$dir = 'C:\Program Files\JOONS VPN 3'
$runtime = "$dir\runtime"
$files = 'worker.ps1','control.ps1','joons-vpn.exe','joons-vpn-tray.exe'
foreach ($file in $files) {
    if (!(Test-Path -LiteralPath "$PSScriptRoot\$file" -PathType Leaf)) { throw "Missing $file" }
}
$names = 'mihomo.exe','geoip.dat','geosite.dat'
$old = Get-Content -LiteralPath "$SourceRuntime\manifest.json" -Raw | ConvertFrom-Json
$profile = New-SeattleProfile ([IO.File]::ReadAllText("$SourceRuntime\config.yaml"))
if (Test-Path $dir) {
    if (!(Test-Path "$dir\joons-vpn-v3.install") -or (Get-Item $dir).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) { throw 'Unmanaged install directory' }
    if ((Get-Process joons-vpn-tray,joons-vpn -ErrorAction SilentlyContinue) -or (Get-ScheduledTask -TaskName 'JOONS3_VPN_*' | Where-Object State -eq Running)) { throw 'Stop the VPN and tray before updating' }
} else {
    if (Get-ScheduledTask -TaskName 'JOONS3_VPN_*' -ErrorAction SilentlyContinue) { throw 'Task name conflict' }
    $null = New-Item $dir -ItemType Directory
    [IO.File]::WriteAllText("$dir\joons-vpn-v3.install",'3')
}
if (!(Test-Path $runtime)) { $null = New-Item $runtime -ItemType Directory }
& "$env:SystemRoot\System32\icacls.exe" $runtime /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' | Out-Null
if ($LASTEXITCODE) { throw 'Cannot secure runtime' }
$hashes = @{}
foreach ($name in $names) {
    Copy-Item -LiteralPath "$SourceRuntime\$name" -Destination "$runtime\$name" -Force
    $hashes[$name] = (Get-FileHash "$runtime\$name").Hash
    if ($hashes[$name] -ne $old.files.$name) { throw "Invalid $name" }
}
[IO.File]::WriteAllText("$runtime\config.yaml",$profile)
[IO.File]::WriteAllText("$runtime\expected.txt",$ExpectedIP.IPAddressToString)
$hashes['config.yaml'] = (Get-FileHash "$runtime\config.yaml").Hash
[IO.File]::WriteAllText("$runtime\manifest.json",(@{files=$hashes} | ConvertTo-Json))
& "$runtime\mihomo.exe" -t -d $runtime -f "$runtime\config.yaml" *> $null
if ($LASTEXITCODE) { throw 'Engine refused the isolated profile' }
foreach ($file in $files) { Copy-Item -LiteralPath "$PSScriptRoot\$file" -Destination "$dir\$file" -Force }
$scheduler = New-Object -ComObject Schedule.Service
$scheduler.Connect()
$folder = $scheduler.GetFolder('\')
$shell = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
foreach ($action in 'engine','status','off','on') {
    $name = "JOONS3_VPN_$action"
    $run = New-ScheduledTaskAction -Execute $shell -WorkingDirectory $dir -Argument "-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File `"$dir\worker.ps1`" -Action $action"
    $limit = if ($action -eq 'engine') { [TimeSpan]::Zero } else { [TimeSpan]::FromSeconds(120) }
    $settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit $limit -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
    $null = Register-ScheduledTask -TaskName $name -User SYSTEM -RunLevel Highest -Action $run -Settings $settings -Force
    if ($action -ne 'engine') {
        $task = $folder.GetTask($name)
        $task.SetSecurityDescriptor('D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;IU)',0)
    }
}
$desktop = [Environment]::GetFolderPath('CommonDesktopDirectory')
$link = (New-Object -ComObject WScript.Shell).CreateShortcut("$desktop\JOONS VPN 3.lnk")
$link.TargetPath = "$dir\joons-vpn-tray.exe"
$link.WorkingDirectory = $dir
$link.Save()
'Installed JOONS VPN 3. No tunnel started.'
