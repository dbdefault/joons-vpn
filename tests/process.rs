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
