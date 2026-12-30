use joons_vpn::{BackendResult, Invocation, execute, execute_within};
use std::time::{Duration, Instant};

fn fixture(stdout: &str, exit: i32) -> Invocation {
    #[cfg(windows)]
    {
        Invocation {
            executable: joons_vpn::POWERSHELL.into(),
            args: vec![
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into(),
                format!("[Console]::Out.Write('{stdout}'); exit {exit}"),
            ],
        }
    }
    #[cfg(not(windows))]
    {
        Invocation {
            executable: "/bin/sh".into(),
            args: vec!["-c".into(), format!("printf '%s' '{stdout}'; exit {exit}")],
        }
    }
}

fn sleeping(seconds: u32) -> Invocation {
    #[cfg(windows)]
    {
        Invocation {
            executable: joons_vpn::POWERSHELL.into(),
            args: vec![
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into(),
                format!("Start-Sleep -Seconds {seconds}"),
            ],
        }
    }
    #[cfg(not(windows))]
    {
        Invocation {
            executable: "/bin/sh".into(),
            args: vec!["-c".into(), format!("sleep {seconds}")],
        }
    }
}

#[tokio::test]
async fn hung_backend_is_bounded_by_deadline_and_reports_timeout() {
    let started = Instant::now();
    let error = execute_within(sleeping(30), Duration::from_millis(400))
        .await
        .expect_err("sleeping backend must not return a result");
    assert_eq!(error.code, "TIMEOUT");
    assert!(error.message.contains("seconds"), "{}", error.message);
    assert!(error.message.contains("not retried"), "{}", error.message);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn ssh_exit_255_reports_host_unreachable() {
    let error = execute_within(fixture("", 255), Duration::from_secs(30))
        .await
        .expect_err("ssh exit 255 is not a backend result");
    assert_eq!(error.code, "HOST_UNREACHABLE");
}

#[test]
fn timeout_payload_names_host_and_stays_inside_client_timeout() {
    let result = BackendResult::error("JOONS-BRAIN", "TIMEOUT", "no result within 20 seconds");
    let value = serde_json::to_value(&result).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "ok": false,
            "connected": false,
            "mode": "unknown",
            "ip": "",
            "message": "no result within 20 seconds",
            "error_code": "TIMEOUT",
            "host": "JOONS-BRAIN"
        })
    );
    assert_eq!(joons_vpn::PROBE_DEADLINE, Duration::from_secs(20));
    assert!(joons_vpn::PROBE_DEADLINE < Duration::from_secs(45));
    let clean = BackendResult::parse(
        br#"{"ok":true,"connected":false,"mode":"off","ip":"","message":"JOONS VPN off"}"#,
    )
    .unwrap();
    let clean = serde_json::to_value(clean).unwrap();
    assert!(clean.get("error_code").is_none());
    assert!(clean.get("host").is_none());
}

#[tokio::test]
async fn process_stdout_and_exit_status_must_agree() {
    let success =
        r#"{"ok":true,"connected":true,"mode":"seattle","ip":"203.0.113.4","message":"fixture"}"#;
    let failure = r#"{"ok":false,"connected":false,"mode":"unknown","ip":"","message":"fixture"}"#;
    assert!(execute(fixture(success, 0)).await.unwrap().ok);
    assert!(!execute(fixture(failure, 1)).await.unwrap().ok);
    assert!(execute(fixture(success, 1)).await.is_err());
    assert!(execute(fixture("not JSON", 0)).await.is_err());
}

#[test]
fn linux_ssh_target_uses_linux_control_script() {
    let root = if cfg!(windows) {
        "C:/fixture"
    } else {
        "/fixture"
    };
    let fixture = serde_json::json!({
        "schema_version": 1,
        "targets": [
            {"target_pc": "WIN-PC", "transport": "ssh", "ssh_alias": "win-pc"},
            {"target_pc": "LINUX-PC", "transport": "ssh", "ssh_alias": "linux-pc", "platform": "linux"}
        ],
        "ssh": {
            "executable": format!("{root}/ssh"),
            "config_file": format!("{root}/config"),
            "known_hosts_file": format!("{root}/known_hosts"),
            "identity_file": format!("{root}/id_ed25519")
        }
    });
    let cfg = joons_vpn::Config::parse(&fixture.to_string()).expect("valid mixed config");

    let win = joons_vpn::invocation(&cfg, "WIN-PC", joons_vpn::Action::Status).unwrap();
    assert!(win.args.last().unwrap().contains("control.ps1"));

    let lin = joons_vpn::invocation(&cfg, "LINUX-PC", joons_vpn::Action::Status).unwrap();
    assert_eq!(
        lin.args.last().unwrap(),
        "sudo -n /opt/joons-vpn-3/control.sh status"
    );
}
