$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\profile.ps1"
$fixture = @'
mode: rule
mixed-port: 17891
allow-lan: false
external-controller: 127.0.0.1:19091
secret: example
listeners:
  - name: legacy
    port: 7890
tun:
  device: JOONS-TUN
  route-exclude-address:
    - 100.64.0.0/10
proxies:
  - name: SEATTLE
proxy-groups:
  - name: EXIT
    type: select
    proxies: [AUTO, SEATTLE]
  - name: AUTO
    type: fallback
rules:
  - MATCH,EXIT
'@
$output = New-SeattleProfile $fixture
if ($output -match 'AUTO|legacy|listeners:' -or !$output.Contains('proxies: [SEATTLE]')) { throw 'Failover or legacy listener retained' }
if (!$output.Contains('100.64.0.0/10')) { throw 'Management exception missing' }
if ((New-SeattleProfile $output) -cne $output) { throw 'Not idempotent' }
foreach ($invalid in @($fixture.Replace('SEATTLE','OTHER'),$fixture.Replace('allow-lan: false','allow-lan: true'),$fixture.Replace('127.0.0.1','0.0.0.0'))) {
    try { $null = New-SeattleProfile $invalid } catch { continue }
    throw 'Accepted unsupported input'
}
'Profile tests passed'
