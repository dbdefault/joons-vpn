# JOONS VPN: operator and repair manual

Implementation baseline: [261220, commit 8368c32](https://github.com/dbdefault/joons-vpn/tree/8368c3229cfc78ea2664112e7e36590ccdb9b2d3). Examples use synthetic names and documentation addresses. This is a controller for an **existing, trusted Windows VPN runtime**, not a VPN service, free exit, subscription manager, network kill switch or Linux tunnel driver.

## Start here during an incident

1. Identify the requested Windows machine and the machine that actually ran the command. On the target use `hostname`. If they differ, stop. There is no implicit substitute target.
2. Record the original user-visible state, current UTC time, last completed action and whether an existing proxy must return. Do not change routes to find out which route is active.
3. Check the [passive evidence](#collect-evidence-without-switching). If a task is still running, let it finish. A disconnected transport is not evidence that the Windows task stopped.
4. Ask for **one** status refresh. A live query can contact external IP services. Do not use `on`, `off` or a repeated button click as a probe.
5. If the local result differs from the tray, debug the display and result channel first. If the local result is correct but MCP fails, debug routing and permissions. If both report unverified egress, debug the engine and the actual system path.
6. Only after identifying a failing layer, agree on a recovery path with the operator. An active tunnel can carry the only management connection.

Never publish a real profile, controller header, relay configuration, inventory, SSH identity, remote address list, raw result file or unredacted process command line. Use a synthetic reproduction. A successful diagnostic from an elevated session does not prove that the desktop user can invoke the same task.

## Ownership and request path

| Layer | Code to read first | Contract and repair boundary |
|---|---|---|
| Desktop navigation | [tray/src/main.rs](tray/src/main.rs), `main`, `wndproc`, `icon` | The process owns the window and notification icon, not the engine. `--tray` starts hidden. Relaunch without it to show an existing window. Closing the window hides it. |
| UI state | Same file, `start`, `run`, `parse_reply`, `complete` | The worker thread runs the sibling CLI and returns one result through a channel. The 150 ms timer services the channel; it is not a network refresh loop. A remote switch can leave an open window stale. |
| CLI bootstrap | [src/main.rs](src/main.rs), `run` | Exactly one action. `serve` reads an absolute operator configuration path. Local actions invoke the fixed Windows backend; Linux is not a local Windows target. |
| Launch and wire checks | [src/lib.rs](src/lib.rs), `Config::validate`, `invocation`, `execute`, `BackendResult::parse` | Allowlisted target, fixed action, explicit arguments, environment isolation, process deadline and JSON validation. Never accept a client-provided command, controller secret or filesystem path. |
| Tool discovery | [module.json](module.json), `VpnServer::tools`, `VpnServer::invoke` | The manifest advertises names. Runtime schemas, annotations, configured host enumeration and per-host locking are built by Rust. Keep them in sync. |
| Windows request | [windows/control.ps1](windows/control.ps1) | Maps `exit` to `status`, starts a scheduled task, waits for a fresh result, strips internal fields, sets the process exit code. |
| Windows execution | [windows/worker.ps1](windows/worker.ps1) | Serializes operations, validates assets, establishes actual state, manages the engine, handles optional proxy handoff and publishes results. |
| Provisioning | [windows/install.ps1](windows/install.ps1), [windows/profile.ps1](windows/profile.ps1) | Stages isolated assets, transforms a specific profile layout, registers fixed tasks and a desktop shortcut. The operator supplies all network credentials. |

Two routes converge on the same Windows tasks:

```text
Interactive tray -> sibling joons-vpn.exe -> control.ps1
MCP client -> joons-vpn serve -> allowlisted local or SSH target -> control.ps1
control.ps1 -> JOONS3_VPN_{on,off,status} -> worker.ps1
worker.ps1 -> JOONS3_VPN_engine -> managed mihomo -> controller + system IPv4 probe
worker.ps1 -> action-specific result file -> control.ps1 -> typed result -> caller
```

The tray does not need a running MCP server. A Linux gateway uses a fixed remote Windows PowerShell command, not the local tray. An SSH target still requires the Windows scripts and tasks. Do not fix a desktop problem by widening gateway permissions.

## Build a reproducible baseline

### Handoff when starting from GitHub

1. Select the installed tag or commit in GitHub before opening the affected file. Press `y` while viewing a file to pin the URL. For a stale window, start at `complete` and trace back through `run` to `control.ps1`. For a missing tool, compare `module.json` with `VpnServer::tools` at the same revision.
2. Compare that revision to the active default branch. Open a new branch or a fork, not the release tag. Use GitHub's file editor for small documentation fixes or an isolated checkout for coupled code and test edits. Keep public fixtures synthetic.
3. In the pull request describe the failing layer, sanitized reproduction, expected versus observed state, previous working commit and rollback trigger. In **Files changed**, inspect scripts, task identities, allowed arguments and credential handling as well as Rust. Check for accidentally added profiles or binaries.
4. Inspect **Checks** for the exact head commit. A missing job is not a pass. Ask a trusted operator to run the native commands below and attach sanitized results by target. A GitHub preview cannot establish a real Windows route, scheduled-task access, proxy restoration or tray behavior.
5. After review, merge under repository policy. A source merge does not change installed binaries. If the patch regresses, submit a reviewed revert PR and separately restore the last working installation using the rollback procedure below. Validate both the source and the deployed state.

Start with `git status -sb`, `git rev-parse HEAD`, `git rev-parse 'HEAD^{tree}'`, `rustc -Vv` and `cargo -V`. Save the exact commit, target triple, toolchain and previous working artifact hashes privately. The six-digit revision alone is not a binary identifier. Use an isolated checkout, not the active installation.

Both platforms, repository root:

```sh
cargo fmt --all -- --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
cargo build --release --locked
```

Windows also needs the **independent** tray project and Windows PowerShell. The root build does not build the tray.

```powershell
cargo fmt --manifest-path tray/Cargo.toml -- --check
cargo clippy --manifest-path tray/Cargo.toml --release --locked --all-targets -- -D warnings
cargo test --manifest-path tray/Cargo.toml --release --locked
cargo build --manifest-path tray/Cargo.toml --release --locked
powershell.exe -NoProfile -NonInteractive -File .\windows\profile.test.ps1
```

Stop at the first unexpected failure. `cargo deny --locked check` and `cargo deny --manifest-path tray/Cargo.toml --locked check` require cargo-deny, the advisory database and cached or accessible dependencies. A missing advisory database is not a clean audit. See [deny.toml](deny.toml).

| Regression target | What the checked-in test proves | What it cannot prove |
|---|---|---|
| [tests/contract.rs](tests/contract.rs) | Config validation, action arguments, SSH options, response shape and tool contract | Remote SSH access, real keys or DNS |
| [tests/process.rs](tests/process.rs) | Process exit status and JSON agreement using a fixture | Windows Task Scheduler privileges |
| [tests/stdio.rs](tests/stdio.rs) | Real MCP initialization, tool discovery, validation and backend failure reporting | A live tunnel or production authorization |
| [windows/profile.test.ps1](windows/profile.test.ps1) | Expected transformation, preserved management exception, idempotence and rejection cases | A complete production YAML or live endpoint |
| Tray tests in [main.rs](tray/src/main.rs) | Reply classification, malformed data and unverified exit handling | Explorer icon placement, DPI, interactive account access or a click |

Run `cargo test --locked --test stdio` for discovery regressions, `cargo test --locked --test process` for process output regressions, and the tray tests for presentation errors. Add a failing case at the narrowest boundary before changing code. Repeat the full relevant suite after a shared-contract change.

## Installation contract and trust boundary

Follow [the installation instructions](README.md#install-on-windows-x64). Confirm the archive hash from a trusted channel and extract into an administrator-controlled location. Verify the entire archive, not just its executable. The package includes unsigned code; the checksum is not a signature. An internet-origin PowerShell policy warning is not a reason to relax system policy. Use an approved distribution path.

The operator must supply a trusted profile and engine assets from a compatible installation:

| Input | Validation to perform before elevation |
|---|---|
| `mihomo.exe`, `geoip.dat`, `geosite.dat` | Verify the provenance and independent SHA-256 of each. `manifest.json` must map each exact name to its digest under `files`. A digest next to an untrusted file is not a trust anchor. |
| `config.yaml` | Review locally. It must be the supported rule-mode profile with loopback controller, a strong nonempty secret, a Seattle outbound, explicit exclusions and a compatible group layout. Never attach it to an issue. |
| Expected public IPv4 | Obtain from the authorized exit operator. It is not necessarily the address dialed by the client. Do not learn it from a failing status check. |
| `control.ps1`, `worker.ps1`, `profile.ps1`, `install.ps1` and two Windows executables | From one verified package. The installer reads the files beside it. Replacing only the tray cannot repair a worker bug. |

`New-SeattleProfile` is a constrained line-oriented transform, **not** a general YAML editor. It normalizes newlines, checks the expected markers, removes the legacy `listeners:` section before `tun:` and replaces the group block up to `rules:` with a single `EXIT` selector containing `SEATTLE`. Other outbound definitions may still exist. Confirm that the source does not depend on removed groups. Do not move sections or introduce new group dependencies without fixtures. Keep private networks, management paths and the server's own route outside recursive tunneling. The engine's `-t` check tests configuration acceptance, not traffic.

The fixed installation is `C:\Program Files\JOONS VPN 3`. The installer creates the `joons-vpn-v3.install` marker, a protected `runtime` directory, a new asset manifest including the transformed profile, `expected.txt`, tasks and a shared desktop shortcut. It does not promise per-user login startup. The public UI and CLI remain outside `runtime`. If `icacls` or engine validation fails, stop: the installation can be partial. Do not create the marker manually to claim an unrelated directory.

| Task | Caller / effect |
|---|---|
| `JOONS3_VPN_status` | Runs the worker as SYSTEM; may contact external IPv4 services when connected. Does not request a switch. |
| `JOONS3_VPN_on` | Checks conflicts and hashes, optionally suspends the pre-existing proxy, starts the managed engine and verifies egress. |
| `JOONS3_VPN_off` | Stops the managed engine and attempts any pending proxy restoration. It does not mean “stop all VPN software”. |
| `JOONS3_VPN_engine` | Long-running supervisor. Not the interactive entry point. Do not start it by hand. |

The installer gives interactive users read/execute access to the first three fixed tasks. The runtime contains sensitive material and is restricted to administrators and SYSTEM. On shared desktops, review this authorization decision before installing. Do not grant general users write access to scripts launched by SYSTEM.

### Optional existing proxy

No proprietary proxy adapter ships here. With no adapter, an already active conflicting tunnel can block startup. If a reviewed adapter is necessary, an administrator can provision `runtime\proxy.ps1` and `runtime\proxy.sha256` in the protected directory. `ProxyAction` checks the file hash. A local login session may be needed for the desktop application: an app started as SYSTEM is not automatically running in the user's desktop.

- `active`: return exactly one Boolean, without incidental stdout. Returning a string such as `"False"` can be truthy in PowerShell.
- `pause`: suspend only the managed conflicting proxy. Throw on failure. Do not edit global startup policy.
- `restore`: idempotently restore the earlier proxy. Verify its listener and, separately, actual connectivity. Throw rather than silently claiming recovery.
- `resume-proxy` is written before the pause. Do not clear it by hand to suppress a pending restoration. If the adapter digest is stale, inspect the change before accepting a replacement digest.

Test both starting states: a host with an active proxy should resume it after normal shutdown or failed startup; a host with no proxy should not acquire one. A powered-off proxy is different from a proxy service that is idle but registered for startup.

## MCP contract

Use the [configuration examples](README.md#mcp). The `JOONS_VPN_CONFIG` value is an absolute path to an operator-owned JSON file. The server reads it on startup. Reconfigure and restart only the affected instance through its approved lifecycle. `target_pc` is the **configuration field**; `host` is the **tool argument**. A gateway's reserved routing field is not a substitute.

| Method | Example `arguments` | Expected behavior |
|---|---|---|
| `vpn.status` | `{"host":"desktop"}` | Confirm current state. No universal empty-object default. |
| `vpn.exit` | `{"host":"desktop"}` | Uses the same status task; does not select a different country or terminate anything. |
| `vpn.on` | `{"host":"desktop"}` | Authorized change. If already running, check the existing engine rather than starting another. |
| `vpn.off` | `{"host":"desktop"}` | Authorized change. Verify shutdown and any pending restoration. |

Start a normal MCP session (`initialize`, then `notifications/initialized`), call `tools/list` and check the four names, annotations, input enum and output schema. For example, after initialization:

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vpn.status","arguments":{"host":"desktop"}}}
```

An illustrative disconnected `structuredContent` value:

```json
{"ok":true,"connected":false,"mode":"off","ip":"","message":"JOONS VPN off"}
```

The five properties are required. `BackendResult` rejects unexpected fields, invalid nonempty IP strings and unknown modes. `id` and `started` belong to the local task result only. A JSON-RPC response arriving is not success: check `isError`, `structuredContent.ok`, `connected`, `mode` and the operator's expected IP. An invalid tool name or host can produce a protocol error instead of a five-field result.

`vpn.on` and `vpn.off` advertise an optional `approval_ticket` for a gateway that consumes it before dispatch. Direct module invocation accepts **only** `host`; a ticket sent directly is rejected. A direct-mode gateway can reject a legacy ticket too. Keep approval logic in the authorized gateway; never treat an arbitrary client string as authorization.

SSH must resolve an explicit configured alias. `invocation` sets batch mode, strict host-key checking, identity restrictions and explicit paths. Use a noninteractive gateway service identity and verify the intended hostname with a harmless check before accepting switches. A newly changed host key needs out-of-band verification. Do not disable verification or silently use a second host. A Windows SSH login need not be the interactive desktop user.

### Process and timing boundaries

- `execute` clears inherited environment variables, drains stdout and stderr concurrently and parses only stdout. Windows gets selected system and temporary-directory variables. Debugging a program that works in a terminal but fails under MCP should start with its executable path, account and explicit configuration, not the user's shell profile.
- The Rust process deadline is 150 seconds for `on` and `off`, and 20 seconds for read-only `status` and `exit`, including any wait for the per-host lock. A timeout, SSH connection failure (exit 255) or backend failure returns the five-field result with `ok:false` plus `error_code` (`TIMEOUT`, `HOST_UNREACHABLE`, `BACKEND_FAILED`) and the requested `host`. The control script waits up to 125 seconds for a new result; the non-engine scheduled tasks have a 120-second execution limit. A parent transport can time out sooner. Killing a local SSH client does not undo a remote operation.
- The server has a per-target mutex within one process. Different gateway instances and the desktop are not covered by that mutex. `switch.lock` is opened exclusively by the worker. Its mere existence does not mean it is currently locked.
- The control script checks the old ID and a UTC tick threshold, then reads the result every 250 ms. This is freshness detection, not a durable client-assigned idempotency key. Do not issue simultaneous switches to discover the outcome.

## Collect evidence without switching

Run these on the **actual Windows target**, first as the affected user. Avoid printing configuration files, full event messages or process arguments.

```powershell
$dir = 'C:\Program Files\JOONS VPN 3'
hostname
Get-Date -Format o
Get-Process -Name joons-vpn-tray,mihomo -ErrorAction SilentlyContinue |
  Select-Object Name,Id,SessionId,CPU,WorkingSet64
Get-NetAdapter -Name JOONS-TUN -ErrorAction SilentlyContinue |
  Select-Object Name,Status,ifIndex
Get-NetTCPConnection -State Listen -LocalPort 17891,19091 -ErrorAction SilentlyContinue |
  Select-Object LocalAddress,LocalPort,OwningProcess
Get-ScheduledTask -TaskName 'JOONS3_VPN_*' | Select-Object TaskName,State
Get-ScheduledTask -TaskName 'JOONS3_VPN_*' | Get-ScheduledTaskInfo |
  Select-Object TaskName,LastRunTime,LastTaskResult
foreach ($action in 'on','off','status') {
  $path = Join-Path $dir "$action.json"
  if (Test-Path -LiteralPath $path) {
    $r = [IO.File]::ReadAllText($path) | ConvertFrom-Json
    [pscustomobject]@{action=$action; modified=(Get-Item $path).LastWriteTimeUtc
      started=[datetime]::new([long]$r.started,[DateTimeKind]::Utc)
      ok=$r.ok; connected=$r.connected; mode=$r.mode}
  }
}
```

Each file describes the last action of that **type**. A successful `on.json` can be newer than an older disconnected `status.json`. A later `off.json` supersedes prior connection evidence. `LastTaskResult=0` means the task finished, not necessarily that the VPN reached its intended state. A missing task in a limited user's listing can also be a visibility issue.

When the previous request has finished, get a fresh result (can make an external HTTPS request):

```powershell
$cli = 'C:\Program Files\JOONS VPN 3\joons-vpn.exe'
$json = & $cli status
$exitCode = $LASTEXITCODE
$reply = $json | ConvertFrom-Json
$reply | Select-Object ok,connected,mode,message
"CLI exit: $exitCode"
```

Compare IPs locally, not in a public support ticket. `Selected` checks for exactly one managed engine, an up tunnel, the controller listener owned by that process, and `SEATTLE` selected on `EXIT`. `Probe` uses IPv4 HTTPS without an explicit proxy via `api.ipify.org` and, when necessary, `ipv4.icanhazip.com`. Each request is limited to seven seconds. A valid but unexpected IP must not be reclassified as success. A proxy-specific check does not establish system egress.

## When the window reports failure

**Diagnostic scenario:** suppose a switch completed and the target's egress is correct, yet the tray displays `Cannot access the installed VPN task or result (line )`. The latest status file predates the switch. A subsequent CLI query and a manual refresh both report the correct exit. This is consistent with a successful switch and a failed first response path; it does not identify the original exception.

1. Compare the latest action timestamps before refreshing. Record which file was newer, not its private contents.
2. Check whether the caller can read the relevant file and access its scheduled task. Confirm the worker wrote a new ID. If necessary inspect only the event ID, timestamp, exception class and sanitized stage.
3. If the CLI now succeeds, use the refresh button, not the power button. `complete` exposes a disconnect action even when the connection state is unknown. The button caption is not proof of connectivity.
4. The empty line number is a separate diagnostic bug in the baseline: inside `switch ($_.Exception.Message)`, `$_` refers to the switch input rather than the original error record. A future fix should capture the record before entering the switch. Do not claim that this explains the original exception.
5. To reproduce safely, isolate the scheduler and filesystem boundary. Supply a previous result, a busy task, denied reads, a changed ID with an old timestamp, a valid fresh result and malformed output. Check both the process code and the five JSON fields. Test that a lost reply does not send a second mutation.

### Other failure signatures

| Signal | Isolate the cause | Repair and verify |
|---|---|---|
| No tray icon | Check the logged-in session, hidden notification area, shortcut target and running instance. | Launch the installed tray without `--tray` to reveal the existing window. Check the `NIM_ADD` failure path. Do not restart the engine to repair Explorer. |
| `backend process could not be started` | Inspect the fixed PowerShell path or SSH executable and execution identity. | Restore the intended executable or path in operator config. Check `status` under the original account. |
| `backend stdout does not match the JSON contract` | Check for banners, extra properties, invalid types or more than one JSON document. | Fix the producer. Do not strip arbitrary log lines in the parser. Run `tests/process.rs` and the stdio test. |
| `Request already running` or `Another operation is running` | Identify the task and previous request, including other clients. | Wait for the operation's actual completion. Never delete `switch.lock` to override a live operation. |
| `Conflicting tunnel or listener` | Identify the owning process on ports 17891 and 19091, and any existing tunnel. | Resolve the collision under operator policy. Never terminate a process by port number alone. |
| `Runtime integrity check failed` | Compare protected asset hashes to an independently reviewed package. | Restore a coherent runtime and profile. Do not regenerate hashes from suspect files. |
| Tunnel up, all HTTPS probes fail | Distinguish server route, explicit proxy, DNS, TCP, TLS and system redirector. A loopback listener alone proves little. | In an approved window compare with the conflicting proxy suspended, preserving a recovery path. Verify independent traffic and actual IP before adopting an adapter. |
| `Seattle exit not verified` | Separate controller ownership, actual selection, reachable probes and expected-IP mismatch. | Validate the expected address with the operator. Do not silently widen the exit policy or change the expected IP to the observed value. |
| `Check tunnel: rollback not confirmed` | Inspect `engine`, `JOONS-TUN`, any pending restoration marker and independently reachable management channel. | Escalate to a local operator if necessary. Confirm tunnel shutdown before restoring the original proxy. |
| CLI works, tool absent | Compare direct `tools/list`, gateway registration, transport, profile and client cache. | Verify the same module revision and environment in the service account. Refresh discovery; do not modify endpoint credentials to repair a stale catalog. |

## Supervision, recovery and release

The supervisor waits 30 seconds between process checks, then probes. Two consecutive failures lead to cleanup; there are at most two launches in that supervisor run. These are not a wall-clock recovery guarantee. An orderly `off` removes the intent, stops the supervisor, checks for a remaining managed child, waits for tunnel shutdown and handles pending restoration. An abrupt OS or process termination can skip cleanup. Verify the process, tunnel, task state, original proxy and real traffic separately.

### Controlled end-to-end acceptance

1. Use a disposable or explicitly approved target with a second management path. Verify the owner, baseline route, proxy state, trusted expected IP and ability to restore the prior installation.
2. Exercise one interface at a time: `status`, authorized `on`, `exit`, independent HTTPS, authorized `off`, `status`. Do not leave a route changed simply because a later probe failed. Restore the original user state, which may not have been disconnected.
3. Repeat through a separately authorized MCP session. Run the observer outside the switched route. Preserve timestamped results on the observer if the administrative connection drops.
4. In a lab, cover missing assets, wrong expected address, another listener, concurrent requests, a lost SSH response, shutdown with an orphaned managed child, failure to restore the previous proxy and stale UI state. Use mocks for conditions that would lock out the operator.
5. For a sustained test, collect process IDs, CPU seconds, working set, interface status, management reachability, ICMP counters and independent HTTPS outcomes. Compute cores as the difference in CPU seconds divided by monotonic elapsed seconds for the same PID. Do not mix tray, engine and system costs. Never treat the absence of an ICMP storm as proof of universal connectivity.

The [preview release notes](https://github.com/dbdefault/joons-vpn/releases/tag/261220-8368c32) report a two-host test spanning about 30 minutes with the tunnel up at all sampled points and matching exit IPs at 7/7 checks per host. One of fourteen external web checks returned no HTTP response (`000`), so **the full acceptance run failed**. A curl status of `000` does not identify the failing layer: capture its exit code and DNS/connect/TLS times on the next diagnostic run. Do not convert one later success into a passing historical run.

### Upgrade or roll back one target

- Keep the prior binaries, task definitions, permissions, protected runtime and optional proxy adapter as one recoverable set. Check the install marker, actual task states and operator recovery path. An installer rerun is not transactionally atomic.
- Use the approved shutdown procedure and exit the tray, not just its window. Pause new calls, let one-shot CLI processes finish and stop any local `joons-vpn serve` instance through its owning service or client. `install.ps1` refuses an update while any `joons-vpn` or `joons-vpn-tray` process is running. The installer checks running `JOONS3_VPN_*` tasks too. Investigate auxiliary tasks before touching them; do not stop every matching task. Never replace private data with an example profile.
- Rebuild from the pinned source, verify the complete archive, then install on one target. Restart only the previously active MCP service or client, with its original configuration. Confirm fresh CLI state, tool discovery and the controlled sequence above. Only then move to the next target. A changed README alone does not require redeployment.
- If validation fails, stop the rollout, recover the previous matched set and service configuration, and repeat the read-only checks before making another change. Preserve unrelated updates to a shared gateway. A runtime-only registration is not proof of permanent registration.
- For publication, use a revision plus commit suffix, include `module.json`, license, README, receipt and checksums and the appropriate Windows companions. The generic Release probe assumes empty-object read-only calls; this module needs a configured `host`, and the tray is a separate Cargo project. Test actual transport and packaging compatibility, not just manifest syntax.
- Remap private build paths before compilation and scan the actual archive contents, including binaries and receipt metadata. Download published assets again, verify digests, extract to an approved executable location, test the Windows CLI and use the Linux server for a safe configured status call. Keep public test results separate from private deployment notes.

### Assemble a local candidate and verify it

There is no bundled VPN packaging command at this baseline. The following is a **local staging recipe**, not proof of release certification. Build both Windows projects or the Linux root project as described above. Run from a clean source tree with default target directories, one native system at a time. Use a new trusted staging directory outside the checkout. Do not copy the contents of a live installation.

| Platform | Files to place flat at the archive root |
|---|---|
| Both | `LICENSE`, `README.md`, `module.json` and the operator-generated `receipt.json` and `SHA256SUMS` |
| Windows | `target/release/joons-vpn.exe`, `tray/target/release/joons-vpn-tray.exe`, and `control.ps1`, `worker.ps1`, `install.ps1`, `profile.ps1`, `profile.test.ps1` from `windows/` |
| Linux | `target/release/joons-vpn` with executable permission |

Before adding the receipt, compare each staged binary against the exact file that passed tests. Record `product`, `module`, `revision`, `repository` and `executable` from the manifest, the full Git `commit` and `tree`, compiler and target, `os` (`windows` or `linux`), `arch` (`x86_64`), actual checks and outcomes. The preview's receipt uses `companions: ["joons-vpn-tray"]` on Windows and an empty array on Linux. Its `files` object maps each platform binary, `module.json` and `LICENSE` to lowercase SHA-256 hex. Do not claim a passing check you did not perform. See the [Release verifier](https://github.com/dbdefault/joons-release/blob/main/release/src/main.rs) and [file selection](https://github.com/dbdefault/joons-release/blob/main/release/src/manifest.rs); compare against the actual verifier revision in use. A receipt is not a signature or a guarantee of network reliability.

After placing and reviewing `receipt.json`, run this Python 3 snippet **inside the new staging directory**. It refuses extra files and checks the receipt file digests before creating a new checksum list. For a previously downloaded archive use the verification commands below instead of generating new checksums.

```python
from hashlib import sha256
from pathlib import Path
import json

root = Path.cwd()
receipt = json.loads((root / "receipt.json").read_text(encoding="utf-8"))
assert receipt["os"] in ("windows", "linux") and receipt["arch"] == "x86_64"
windows = receipt["os"] == "windows"
bins = {"joons-vpn.exe", "joons-vpn-tray.exe"} if windows else {"joons-vpn"}
bound = bins | {"module.json", "LICENSE"}
expected = bound | {"receipt.json", "README.md"}
if windows:
    expected |= {"control.ps1", "worker.ps1", "install.ps1", "profile.ps1", "profile.test.ps1"}
assert {p.name for p in root.iterdir()} == expected
assert all((root / name).is_file() and not (root / name).is_symlink() for name in expected)
digests = {n: sha256((root / n).read_bytes()).hexdigest() for n in expected}
assert receipt["files"] == {n: digests[n] for n in bound}
with (root / "SHA256SUMS").open("x", encoding="ascii", newline="\n") as out:
    for n in sorted(expected):
        out.write(f"{digests[n]}  {n}\n")
```

Archive the staged files, not the containing source directory. Write output outside staging. Example from staging, replacing `REV-SHA` with the reviewed revision and short commit:

```powershell
Compress-Archive -LiteralPath (Get-ChildItem -File | Select-Object -ExpandProperty FullName) -DestinationPath ..\joons-vpn-REV-SHA-windows-x86_64.zip
Get-FileHash ..\joons-vpn-REV-SHA-windows-x86_64.zip -Algorithm SHA256
```

```sh
tar -czf ../joons-vpn-REV-SHA-linux-x86_64.tar.gz LICENSE README.md module.json receipt.json SHA256SUMS joons-vpn
sha256sum ../joons-vpn-REV-SHA-linux-x86_64.tar.gz
```

Create the **outer** `SHA256SUMS` from the two archive digests, not from extracted files. Each line is the hex digest, two spaces and the published basename. For verification, obtain a trusted expected digest independently and check the outer file and archives first. In a directory with both archives and the outer list, Linux uses `sha256sum -c SHA256SUMS`; run it again inside a fresh trusted extraction for the inner list. Windows can use the following from the same two directories in turn:

```powershell
foreach ($line in [IO.File]::ReadAllLines((Resolve-Path .\SHA256SUMS).Path)) {
    if ($line -notmatch '^([0-9a-fA-F]{64})  ([A-Za-z0-9][A-Za-z0-9._-]*)$') { throw 'Invalid checksum entry' }
    $digest = $Matches[1]
    $name = $Matches[2]
    if ((Get-FileHash -LiteralPath $name -Algorithm SHA256 -ErrorAction Stop).Hash -ne $digest) {
        throw "Hash mismatch: $name"
    }
}
```

Reject missing, extra or duplicate members independently of the digest check. Inspect the archive before extraction for unsafe paths or links. Verify that `receipt.json` matches the intended Git commit, OS, architecture and manifest, not just the filename. Do not run an installer during archive inspection.

## Reading status

A status request can wait for another operation on the same host before its execution timeout starts. Treat failed or timed-out requests as unknown even when connected is false. Confirm disconnection only with ok=true and mode=off. After the earlier operation finishes, obtain an authorized status check before taking further action.
