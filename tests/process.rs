use joons_vpn::{Invocation, execute};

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
