use serde_json::{Value, json};
use std::{
    process::Stdio,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::test]
async fn stdio_handshake_discovery_validation_and_backend_failure() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("joons-vpn-test-{}-{unique}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let config = root.join("config.json");
    std::fs::write(
        &config,
        json!({
            "schema_version":1,
            "targets":[{"target_pc":"TEST-PC","transport":"ssh","ssh_alias":"fixture"}],
            "ssh":{
                "executable":root.join("missing-ssh"),
                "config_file":root.join("config"),
                "known_hosts_file":root.join("known_hosts"),
                "identity_file":root.join("identity")
            }
        })
        .to_string(),
    )
    .unwrap();
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_joons-vpn"))
        .arg("serve")
        .env("JOONS_VPN_CONFIG", &config)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let result = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        input
            .write_all(
                format!(
                    "{}\n",
                    json!({
                        "jsonrpc":"2.0","id":1,"method":"initialize",
                        "params":{"protocolVersion":"2024-11-05","capabilities":{},
                            "clientInfo":{"name":"contract-test","version":"1"}}
                    })
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let response: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(response["id"], 1);
        assert_eq!(response["result"]["serverInfo"]["name"], "joons-vpn");
        input
            .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
            .await
            .unwrap();
        for (id, method, params) in [
            (2, "tools/list", json!({})),
            (
                3,
                "tools/call",
                json!({"name":"vpn.on","arguments":{"host":"UNKNOWN"}}),
            ),
            (
                4,
                "tools/call",
                json!({"name":"vpn.status","arguments":{"host":"TEST-PC"}}),
            ),
        ] {
            input
                .write_all(
                    format!(
                        "{}\n",
                        json!({
                            "jsonrpc":"2.0","id":id,"method":method,"params":params
                        })
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            let response: Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(response["id"], id);
            match id {
                2 => {
                    assert_eq!(response["result"]["tools"].as_array().unwrap().len(), 4);
                    for tool in response["result"]["tools"].as_array().unwrap() {
                        assert_eq!(tool["inputSchema"]["required"], json!(["host"]));
                        assert!(tool["inputSchema"]["properties"].get("target_pc").is_none());
                    }
                }
                3 => assert_eq!(response["error"]["code"], -32602),
                4 => {
                    assert_eq!(response["result"]["isError"], true);
                    assert_eq!(response["result"]["structuredContent"]["ok"], false);
                }
                _ => unreachable!(),
            }
        }
        drop(input);
        assert!(child.wait().await.unwrap().success());
    })
    .await;
    if result.is_err() {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
    std::fs::remove_dir_all(root).unwrap();
    result.expect("stdio lifecycle timed out");
}
