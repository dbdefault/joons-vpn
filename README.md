# JOONS VPN

**Maintaining this module?** Start with the [operator and repair manual](MAINTENANCE.md). It maps the tray, CLI, MCP server, Windows tasks and engine, and includes a [status-error decision tree](MAINTENANCE.md#when-the-window-reports-failure). If a switch loses its reply, inspect the target before sending another switch. `exit` reads egress; it is not a disconnect command.

JOONS 3.0 · Windows tray, CLI and stdio MCP module. The Windows host runs an operator-supplied mihomo engine. The MCP server runs locally on Windows or dispatches fixed actions from Linux via OpenSSH. This repository contains no subscription, credentials, VPN servers or bundled engine.

## Build

Use Rust 2024 and Cargo. From the repository root:

```sh
cargo test --locked
cargo build --release --locked
```

On Windows also run:

```powershell
cargo test --locked --manifest-path tray/Cargo.toml
cargo build --release --locked --manifest-path tray/Cargo.toml
.\windows\profile.test.ps1
```

## Install on Windows x64

Use a trusted, administrator-controlled staging folder. Put `install.ps1`, `profile.ps1`, `worker.ps1`, `control.ps1`, `target/release/joons-vpn.exe` and `tray/target/release/joons-vpn-tray.exe` side by side. Do not run an elevated installer from a shared writable directory.

Supply a trusted runtime directory with `mihomo.exe`, `geoip.dat`, `geosite.dat`, a `manifest.json` mapping those three filenames to their SHA-256 digests under `files`, and a private `config.yaml`. Verify the source and hashes independently. These assets are governed by their own licenses.

The installer targets the JOONS Windows profile layout, not arbitrary YAML. Use rule mode, `allow-lan: false`, mixed port 17891, a loopback controller on port 19091 with a nonempty secret, a `JOONS-TUN` device and a `SEATTLE` outbound. Preserve management and VPN server route exclusions. The `EXIT` group immediately precedes any fallback groups; the rules section follows the groups and ends with `MATCH,EXIT`. The isolated profile replaces the groups with a single Seattle selection and removes legacy listeners preceding `tun`. No alternate exit is selected.

Run as administrator with the actual expected public IPv4 and local runtime path:

```powershell
.\install.ps1 -ExpectedIP 192.0.2.1 -SourceRuntime 'C:\Private\VpnRuntime'
```

The example IP is a documentation address, not a server. Installation creates a public desktop shortcut and fixed Windows tasks. Interactive local users can request status, on or off; only administrators and SYSTEM can access the private runtime. Do not install on shared machines where interactive users should not control routing. Installation alone does not start the tunnel.

Open **JOONS VPN 3** or use `joons-vpn.exe status`, `on`, `off` or `exit` from `C:\Program Files\JOONS VPN 3`. `exit` inspects egress; it does not stop the app. By default `off` stops only the managed tunnel. No automatic startup settings are changed.

For an incompatible desktop proxy, an administrator may provision an optional, trusted `runtime\proxy.ps1` and its expected plain hexadecimal SHA-256 in `runtime\proxy.sha256` inside the protected installation. The adapter executes as SYSTEM. Never install one from an untrusted source. `-Action active` must return one Boolean. Only if true, `-Action pause` must suspend the proxy before tunneling. `-Action restore` must idempotently resume it after disconnect or startup failure. Throw on failure. The module does not accept adapter paths or command lines from clients.

## MCP

Set `JOONS_VPN_CONFIG` to an absolute path outside this repository, then run `joons-vpn serve`. For a local Windows server:

```json
{"schema_version":1,"targets":[{"target_pc":"desktop","transport":"local"}]}
```

For a Linux gateway, use preconfigured SSH aliases with pinned host keys:

```json
{
  "schema_version": 1,
  "ssh": {
    "executable": "/usr/bin/ssh",
    "config_file": "/etc/vpn/ssh_config",
    "known_hosts_file": "/etc/vpn/known_hosts",
    "identity_file": "/etc/vpn/identity"
  },
  "targets": [{"target_pc":"desktop","transport":"ssh","ssh_alias":"desktop"}]
}
```

Restrict write access to the configuration and SSH files. Authorize only trusted clients to change routing. `vpn.status`, `vpn.exit`, `vpn.on` and `vpn.off` require `{"host":"desktop"}` with a configured name. `host` is a module argument, not the gateway's reserved `target_pc`. No automatic fallback to a different computer occurs. If a response is interrupted, inspect status before attempting another switch.

## Verification boundaries

Use `joons-release ci --contract vpn.contract.json` with a contract-aware Release. For `serve` only, `JOONS_CONTRACT_PROBE=1` selects a synthetic `TEST-PC` catalog instead of loading operator configuration. Only status and exit return isolated responses; on and off are metadata-only and rejected by the probe server. No tunnel or exit IP is tested. Never set this variable on the live service. Normal operation still requires the operator's configured host names.

Verified means the managed engine owns the controller, the tunnel is up, the selected outbound is Seattle and a direct IPv4 HTTPS probe matches the operator's expected IP. A connected check contacts api.ipify.org or ipv4.icanhazip.com. This does not test IPv6, every DNS path, or apps with explicit proxies. It is not a kill switch. A failed start attempts to remove the managed tunnel; ordinary routes can then carry traffic. Keep independent management access available during testing.
