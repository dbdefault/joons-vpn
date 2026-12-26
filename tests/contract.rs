use joons_vpn::{Action, BackendResult, Config, VpnServer, invocation, local_invocation};
use serde_json::json;

fn fixture() -> Config {
    let root = std::env::current_dir().unwrap();
    Config::parse(
        &json!({
            "schema_version":1,
            "targets":[{"target_pc":"TEST-PC","transport":"ssh","ssh_alias":"vpn-fixture"}],
            "ssh":{
                "executable":root.join("ssh"),
                "config_file":root.join("ssh_config"),
                "known_hosts_file":root.join("known_hosts"),
                "identity_file":root.join("identity")
            }
        })
        .to_string(),
    )
    .unwrap()
}

#[test]
fn fixed_powershell_contract_and_secure_ssh_arguments() {
    let config = fixture();
    for action in [Action::Status, Action::On, Action::Off, Action::Exit] {
        let local = local_invocation(action);
        assert_eq!(local.executable.to_str().unwrap(), joons_vpn::POWERSHELL);
        assert_eq!(
            local.args,
            [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "RemoteSigned",
                "-File",
                r"C:\Program Files\JOONS VPN 3\control.ps1",
                "-Action",
                action.as_str()
            ]
        );
        let call = invocation(&config, "TEST-PC", action).unwrap();
        assert!(call.args.contains(&"StrictHostKeyChecking=yes".into()));
        assert!(call.args.contains(&"BatchMode=yes".into()));
        assert!(call.args.contains(&"ConnectionAttempts=1".into()));
        assert_eq!(call.args[call.args.len() - 2], "vpn-fixture");
        assert!(
            call.args
                .last()
                .unwrap()
                .ends_with(&format!("-Action {}", action.as_str()))
        );
    }
    assert!(invocation(&config, "test-pc", Action::On).is_err());
    assert!(invocation(&config, "UNKNOWN", Action::On).is_err());
}

#[test]
fn ssh_key_paths_with_spaces_remain_one_identity() {
    let mut config = fixture();
    let key = std::env::current_dir()
        .unwrap()
        .join("identity with spaces");
    config.ssh.as_mut().unwrap().identity_file = key.clone();
    config.validate().unwrap();
    let call = invocation(&config, "TEST-PC", Action::On).unwrap();
    assert!(
        call.args
            .contains(&format!("IdentityFile=\"{}\"", key.display()))
    );
}

#[test]
fn configuration_rejects_untrusted_routes_and_paths() {
    let valid = fixture();
    for name in ["-option", "pc;whoami", "pc\nother", "pc other", ""] {
        let mut config = valid.clone();
        config.targets[0].target_pc = name.into();
        assert!(config.validate().is_err());
    }
    let mut config = valid.clone();
    config.targets.push(config.targets[0].clone());
    assert!(config.validate().is_err());
    let mut config = valid.clone();
    config.ssh.as_mut().unwrap().config_file = "relative".into();
    assert!(config.validate().is_err());
    let mut config = valid;
    config.targets[0].backend = joons_vpn::Backend::Ssh {
        ssh_alias: "alias;command".into(),
    };
    assert!(config.validate().is_err());
}

#[test]
fn backend_stdout_is_a_strict_typed_contract() {
    assert!(BackendResult::parse(br#"{"ok":true,"connected":true,"mode":"seattle","ip":"203.0.113.4","message":"ready"}"#).unwrap().ok);
    for output in [
        r#"{"ok":true,"connected":true,"mode":"seattle","ip":"","message":"verified"}"#,
        r#"{"ok":"true","connected":true,"mode":"seattle","ip":"","message":""}"#,
        r#"{"ok":true,"connected":true,"mode":"seattle","ip":"not-ip","message":""}"#,
        r#"{"ok":true,"connected":true,"mode":"arbitrary","ip":"","message":""}"#,
        r#"{"ok":true,"connected":false,"mode":"off","ip":"","message":"","id":"fixture","started":true}"#,
        r#"{"ok":true}"#,
        "banner\n{}",
    ] {
        assert!(BackendResult::parse(output.as_bytes()).is_err());
    }
}

#[tokio::test]
async fn isolated_probe_rejects_changes_and_unknown_hosts() {
    let server = VpnServer::probe();
    for name in ["vpn.on", "vpn.off"] {
        assert!(
            server
                .invoke(name, json!({"host":"TEST-PC"}))
                .await
                .is_err()
        );
    }
    for name in ["vpn.status", "vpn.exit"] {
        assert!(server.invoke(name, json!({"host":"OTHER"})).await.is_err());
        let reply = server
            .invoke(name, json!({"host":"TEST-PC"}))
            .await
            .unwrap();
        let value = reply.structured_content.unwrap();
        assert_eq!(value["message"], "isolated contract probe");
        assert_eq!(value["mode"], "unknown");
    }
}

#[tokio::test]
async fn tools_require_explicit_target_and_reject_shell_input() {
    let server = VpnServer::new(fixture()).unwrap();
    let tools = serde_json::to_value(server.tools()).unwrap();
    assert_eq!(tools.as_array().unwrap().len(), 4);
    for tool in tools.as_array().unwrap() {
        let read_only = matches!(tool["name"].as_str().unwrap(), "vpn.status" | "vpn.exit");
        if read_only {
            let description = tool["description"].as_str().unwrap();
            for term in ["mode=off", "empty", "unverified", "Seattle"] {
                assert!(
                    description.contains(term),
                    "missing {term} for {}",
                    tool["name"]
                );
            }
        }
        assert_eq!(tool["annotations"]["readOnlyHint"], read_only);
        assert_eq!(tool["inputSchema"]["required"], json!(["host"]));
        assert_eq!(
            tool["inputSchema"]["properties"]
                .get("approval_ticket")
                .is_some(),
            !read_only
        );
    }
    for args in [
        json!({}),
        json!({"host":null}),
        json!({"host":"UNKNOWN"}),
        json!({"host":"TEST-PC","command":"whoami"}),
        json!({"target_pc":"TEST-PC"}),
        json!({"host":"TEST-PC","approval_ticket":"synthetic-gateway-only-ticket"}),
    ] {
        assert!(server.invoke("vpn.on", args).await.is_err());
    }
    let result = server
        .invoke("vpn.status", json!({"host":"TEST-PC"}))
        .await
        .unwrap();
    assert_eq!(result.is_error, Some(true));
    assert_eq!(result.structured_content.unwrap()["ok"], false);
}
