use joons_vpn::{Action, BackendResult, Config, VpnServer, local_invocation};
use rmcp::{ServiceExt, transport::stdio};

#[tokio::main]
async fn main() {
    let code = match run().await {
        Ok(code) => code,
        Err(message) => {
            eprintln!("{message}");
            2
        }
    };
    std::process::exit(code);
}

async fn run() -> Result<i32, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 1 {
        return Err("usage: joons-vpn serve|status|on|off|exit".into());
    }
    if args[0] == "serve" {
        let server = if std::env::var("JOONS_CONTRACT_PROBE").as_deref() == Ok("1") {
            VpnServer::probe()
        } else {
            let path = std::env::var_os("JOONS_VPN_CONFIG")
                .ok_or("JOONS_VPN_CONFIG must name an operator-managed JSON configuration")?;
            if !std::path::Path::new(&path).is_absolute() {
                return Err("JOONS_VPN_CONFIG must be an absolute path".into());
            }
            let text = std::fs::read_to_string(path)
                .map_err(|_| "could not read VPN configuration".to_string())?;
            VpnServer::new(Config::parse(&text)?)?
        };
        server
            .serve(stdio())
            .await
            .map_err(|_| "MCP initialization failed".to_string())?
            .waiting()
            .await
            .map_err(|_| "MCP service failed".to_string())?;
        Ok(0)
    } else {
        let action = Action::parse(&args[0])?;
        let result = if cfg!(windows) {
            joons_vpn::execute_within(local_invocation(action), joons_vpn::DEADLINE)
                .await
                .unwrap_or_else(|error| BackendResult::error("", error.code, error.message))
        } else {
            BackendResult::failure("direct local CLI requires Windows; use serve for SSH routing")
        };
        println!(
            "{}",
            serde_json::to_string(&result).expect("serializable result")
        );
        Ok(if result.ok { 0 } else { 1 })
    }
}
