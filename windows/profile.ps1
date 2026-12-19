function New-SeattleProfile([string]$Text) {
    $s = $Text.Replace("`r`n","`n")
    foreach ($pattern in @('^mode: rule$', '^allow-lan: false$', '^mixed-port: 17891$', '^external-controller: 127\.0\.0\.1:19091$', '^secret: .+$', '^tun:$', '^  device: JOONS-TUN$', '^  - name: SEATTLE$', '^proxy-groups:$', '^  - name: EXIT$', '^rules:$', '^  - MATCH,EXIT$')) {
        if ([regex]::Matches($s, "(?m)$pattern").Count -ne 1) { throw 'Unsupported local profile layout' }
    }
    $s = $s -creplace '(?ms)^listeners:\n.*?(?=^tun:\n)', ''
    $s = $s -creplace '(?ms)^proxy-groups:\n.*?(?=^rules:\n)', "proxy-groups:`n  - name: EXIT`n    type: select`n    proxies: [SEATTLE]`n"
    if ($s -cmatch '(?m)^listeners:|^  - name: AUTO$' -or !$s.Contains('    proxies: [SEATTLE]')) { throw 'Failed to isolate profile' }
    $s
}
