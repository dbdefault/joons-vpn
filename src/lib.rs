use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
    },
    service::RequestContext,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command, sync::Mutex};

pub const REVISION: &str = "261220";
pub const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
pub const SCRIPT: &str = r"C:\Program Files\JOONS VPN 3\control.ps1";
pub const LINUX_CONTROL: &str = "/opt/joons-vpn-3/control.sh";
pub const DEADLINE: Duration = Duration::from_secs(150);
pub const PROBE_DEADLINE: Duration = Duration::from_secs(20);
pub const SSH_CONNECT_TIMEOUT_SECS: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Status,
    On,
    Off,
    Exit,
}

impl Action {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "status" => Ok(Self::Status),
            "on" => Ok(Self::On),
            "off" => Ok(Self::Off),
            "exit" => Ok(Self::Exit),
            _ => Err("expected status|on|off|exit".into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::On => "on",
            Self::Off => "off",
            Self::Exit => "exit",
        }
    }

    pub fn read_only(self) -> bool {
        matches!(self, Self::Status | Self::Exit)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub targets: Vec<Target>,
    pub ssh: Option<SshConfig>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SshConfig {
    pub executable: PathBuf,
    pub config_file: PathBuf,
    pub known_hosts_file: PathBuf,
    pub identity_file: PathBuf,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    #[default]
    Windows,
    Linux,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Target {
    pub target_pc: String,
    #[serde(default)]
    pub platform: Platform,
    #[serde(flatten)]
    pub backend: Backend,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "transport", rename_all = "lowercase", deny_unknown_fields)]
pub enum Backend {
    Local,
    Ssh { ssh_alias: String },
}

fn safe_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn validate_path(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path
            .to_str()
            .is_none_or(|s| s.chars().any(|c| c.is_control()) || s.contains(['%', '~', '"']))
    {
        return Err("configuration paths must be absolute, literal, Unicode paths".into());
    }
    Ok(())
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Self =
            serde_json::from_str(text).map_err(|_| "invalid VPN configuration JSON".to_string())?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 || self.targets.is_empty() {
            return Err("configuration requires schema_version 1 and explicit targets".into());
        }
        let mut names = std::collections::BTreeSet::new();
        for target in &self.targets {
            if !safe_name(&target.target_pc) || !names.insert(&target.target_pc) {
                return Err("target_pc names must be unique literal identifiers".into());
            }
            match &target.backend {
                Backend::Local if target.platform == Platform::Windows && !cfg!(windows) => {
                    return Err("local Windows backend requires Windows".into());
                }
                Backend::Local
                    if target.platform == Platform::Linux && !cfg!(target_os = "linux") =>
                {
                    return Err("local Linux backend requires Linux".into());
                }
                Backend::Ssh { ssh_alias } if !safe_name(ssh_alias) || self.ssh.is_none() => {
                    return Err("SSH target requires a literal alias and SSH configuration".into());
                }
                _ => {}
            }
        }
        if let Some(ssh) = &self.ssh {
            for path in [
                &ssh.executable,
                &ssh.config_file,
                &ssh.known_hosts_file,
                &ssh.identity_file,
            ] {
                validate_path(path)?;
            }
        }
        Ok(())
    }

    pub fn target(&self, name: &str) -> Result<&Target, String> {
        self.targets
            .iter()
            .find(|target| target.target_pc == name)
            .ok_or_else(|| "target_pc is not explicitly allowed; no fallback".into())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackendResult {
    pub ok: bool,
    pub connected: bool,
    pub mode: String,
    pub ip: String,
    pub message: String,
    #[serde(skip_deserializing, skip_serializing_if = "String::is_empty")]
    pub error_code: String,
    #[serde(skip_deserializing, skip_serializing_if = "String::is_empty")]
    pub host: String,
}

impl BackendResult {
    pub fn failure(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            connected: false,
            mode: "unknown".into(),
            ip: String::new(),
            message: message.into(),
            error_code: String::new(),
            host: String::new(),
        }
    }

    pub fn error(host: &str, error_code: &str, message: impl Into<String>) -> Self {
        Self {
            error_code: error_code.into(),
            host: host.into(),
            ..Self::failure(message)
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "backend stdout must be UTF-8 JSON".to_string())?
            .trim_start_matches('\u{feff}');
        let result: Self = serde_json::from_str(text)
            .map_err(|_| "backend stdout does not match the JSON contract".to_string())?;
        if result.mode == "seattle" && result.ip.is_empty() {
            return Err("verified Seattle mode requires a nonempty IP address".into());
        }
        if !result.ip.is_empty() && result.ip.parse::<std::net::IpAddr>().is_err() {
            return Err("backend ip must be an IP address or empty".into());
        }
        if !matches!(
            result.mode.as_str(),
            "off" | "seattle" | "unknown" | "unverified"
        ) {
            return Err("backend mode must be off|seattle|unknown|unverified".into());
        }
        Ok(result)
    }
}

#[derive(Debug)]
pub struct Invocation {
    pub executable: PathBuf,
    pub args: Vec<String>,
}

pub fn local_invocation(action: Action) -> Invocation {
    Invocation {
        executable: POWERSHELL.into(),
        args: [
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "RemoteSigned",
            "-File",
            SCRIPT,
            "-Action",
            action.as_str(),
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
    }
}

pub fn local_linux_invocation(action: Action) -> Invocation {
    Invocation {
        executable: "/usr/bin/sudo".into(),
        args: vec!["-n".into(), LINUX_CONTROL.into(), action.as_str().into()],
    }
}

pub fn invocation(config: &Config, name: &str, action: Action) -> Result<Invocation, String> {
    let target = config.target(name)?;
    match &target.backend {
        Backend::Local => match target.platform {
            Platform::Windows => {
                if !cfg!(windows) {
                    return Err("local Windows backend requires Windows".into());
                }
                Ok(local_invocation(action))
            }
            Platform::Linux => {
                if !cfg!(target_os = "linux") {
                    return Err("local Linux backend requires Linux".into());
                }
                Ok(local_linux_invocation(action))
            }
        },
        Backend::Ssh { ssh_alias } => {
            let ssh = config.ssh.as_ref().ok_or("SSH configuration is required")?;
            let mut args = vec![
                "-F".into(),
                ssh.config_file.to_string_lossy().into_owned(),
                "-T".into(),
            ];
            for option in [
                "BatchMode=yes".into(),
                "StrictHostKeyChecking=yes".into(),
                "IdentitiesOnly=yes".into(),
                "PasswordAuthentication=no".into(),
                "KbdInteractiveAuthentication=no".into(),
                "ConnectionAttempts=1".into(),
                format!("ConnectTimeout={SSH_CONNECT_TIMEOUT_SECS}"),
                "ForwardAgent=no".into(),
                "ClearAllForwardings=yes".into(),
                "PermitLocalCommand=no".into(),
                format!("UserKnownHostsFile=\"{}\"", ssh.known_hosts_file.display()),
                format!("IdentityFile=\"{}\"", ssh.identity_file.display()),
            ] {
                args.extend(["-o".into(), option]);
            }
            args.push(ssh_alias.clone());
            match target.platform {
                Platform::Windows => args.push(format!(
                    "{POWERSHELL} -NoLogo -NoProfile -NonInteractive -WindowStyle Hidden \
                     -ExecutionPolicy RemoteSigned -File \"{SCRIPT}\" -Action {}",
                    action.as_str()
                )),
                Platform::Linux => {
                    args.push(format!("sudo -n {LINUX_CONTROL} {}", action.as_str()))
                }
            }
            Ok(Invocation {
                executable: ssh.executable.clone(),
                args,
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionError {
    pub code: &'static str,
    pub message: String,
}

impl ExecutionError {
    fn timeout(deadline: Duration) -> Self {
        Self {
            code: "TIMEOUT",
            message: format!(
                "no result within {} seconds; not retried; outcome may be unknown",
                deadline.as_secs().max(1)
            ),
        }
    }

    fn unreachable() -> Self {
        Self {
            code: "HOST_UNREACHABLE",
            message:
                "connection failed (exit 255); host is unreachable or refused SSH; not retried"
                    .into(),
        }
    }

    fn backend(message: impl Into<String>) -> Self {
        Self {
            code: "BACKEND_FAILED",
            message: message.into(),
        }
    }
}

pub async fn execute(call: Invocation) -> Result<BackendResult, String> {
    execute_within(call, DEADLINE).await.map_err(|e| e.message)
}

pub async fn execute_within(
    call: Invocation,
    deadline: Duration,
) -> Result<BackendResult, ExecutionError> {
    let mut command = Command::new(call.executable);
    command
        .args(call.args)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        command.creation_flags(0x08000000);
        for key in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
    }
    let mut child = command
        .spawn()
        .map_err(|_| ExecutionError::backend("backend process could not be started"))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| ExecutionError::backend("backend stdout unavailable"))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| ExecutionError::backend("backend stderr unavailable"))?;
    let mut output = Vec::new();
    let mut sink = tokio::io::sink();
    let result = tokio::time::timeout(deadline, async {
        tokio::try_join!(
            child.wait(),
            stdout.read_to_end(&mut output),
            tokio::io::copy(&mut stderr, &mut sink)
        )
    })
    .await;
    match result {
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            Err(ExecutionError::timeout(deadline))
        }
        Ok(Err(_)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            Err(ExecutionError::backend(
                "backend process I/O failed; not retried; outcome may be unknown",
            ))
        }
        Ok(Ok((status, _, _))) => {
            if status.code() == Some(255) {
                return Err(ExecutionError::unreachable());
            }
            let parsed = BackendResult::parse(&output).map_err(ExecutionError::backend)?;
            if !status.success() && parsed.ok {
                return Err(ExecutionError::backend(
                    "backend exited unsuccessfully despite ok:true",
                ));
            }
            Ok(parsed)
        }
    }
}

fn structured(result: BackendResult) -> CallToolResult {
    let failed = !result.ok;
    let mut response = CallToolResult::structured(
        serde_json::to_value(result).expect("serializable backend result"),
    );
    response.is_error = Some(failed);
    response
}

#[derive(Clone)]
pub struct VpnServer {
    config: Option<Arc<Config>>,
    locks: Arc<Vec<Mutex<()>>>,
}

impl VpnServer {
    pub fn new(config: Config) -> Result<Self, String> {
        config.validate()?;
        let locks = config.targets.iter().map(|_| Mutex::new(())).collect();
        Ok(Self {
            config: Some(Arc::new(config)),
            locks: Arc::new(locks),
        })
    }

    pub fn probe() -> Self {
        Self {
            config: None,
            locks: Arc::new(Vec::new()),
        }
    }

    pub fn tools(&self) -> Vec<Tool> {
        let hosts: Vec<&str> = match &self.config {
            Some(cfg) => cfg.targets.iter().map(|t| t.target_pc.as_str()).collect(),
            None => vec!["TEST-PC"],
        };
        [
            (Action::Status, "Read VPN connection status. Only ok=true with mode=off confirms disconnection. A failed or timed-out query leaves state unknown even when connected=false. A prior operation on the host can delay the query. Check ok and mode. With mode=off, ip may be empty and does not establish the direct public IP. In mode=unverified, even a reported IP does not verify Seattle egress."),
            (Action::On, "Connect the configured VPN."),
            (Action::Off, "Disconnect the configured VPN."),
            (
                Action::Exit,
                "Read the Seattle VPN exit information without changes. Check ok and mode. With mode=off, ip may be empty and does not establish the direct public IP. In mode=unverified, even a reported IP does not verify Seattle egress.",
            ),
        ]
        .into_iter()
        .map(|(action, description)| {
            let mut schema = json!({
                "type":"object",
                "properties":{"host":{"type":"string","enum":hosts}},
                "additionalProperties":false
            });
            if self.config.is_some() || !action.read_only() {
                schema["required"] = json!(["host"]);
            }
            let mut tool = Tool::new(
                format!("vpn.{}", action.as_str()),
                description,
                schema
                    .as_object()
                    .expect("literal object")
                    .clone(),
            );
            if !action.read_only() {
                Arc::make_mut(&mut tool.input_schema)
                    .get_mut("properties")
                    .and_then(Value::as_object_mut)
                    .expect("literal properties")
                    .insert(
                        "approval_ticket".into(),
                        json!({
                            "type":"string",
                            "description":"Gateway-only ticket consumed before forwarding; direct module calls must omit it."
                        }),
                    );
            }
            tool.output_schema = Some(Arc::new(
                json!({
                    "type":"object",
                    "properties":{
                        "ok":{"type":"boolean"},
                        "connected":{"type":"boolean"},
                        "mode":{"type":"string","enum":["off","seattle","unknown","unverified"]},
                        "ip":{"type":"string"},
                        "message":{"type":"string"},
                        "error_code":{"type":"string"},
                        "host":{"type":"string"}
                    },
                    "required":["ok","connected","mode","ip","message"],
                    "additionalProperties":false
                })
                .as_object()
                .expect("literal object")
                .clone(),
            ));
            tool.with_annotations(
                ToolAnnotations::new()
                    .read_only(action.read_only())
                    .destructive(!action.read_only()),
            )
        })
        .collect()
    }

    pub async fn invoke(&self, name: &str, arguments: Value) -> Result<CallToolResult, ErrorData> {
        let action = name
            .strip_prefix("vpn.")
            .and_then(|v| Action::parse(v).ok())
            .ok_or_else(|| ErrorData::invalid_params("unknown VPN tool", None))?;
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Arguments {
            #[serde(default)]
            host: Option<String>,
        }
        let args: Arguments = serde_json::from_value(arguments).map_err(|_| {
            ErrorData::invalid_params("only explicit string host is accepted", None)
        })?;
        let Some(config) = &self.config else {
            let probe_host = args.host.as_deref().unwrap_or("TEST-PC");
            if !action.read_only() || probe_host != "TEST-PC" {
                return Err(ErrorData::invalid_params("invalid VPN probe", None));
            }
            return Ok(CallToolResult::structured(json!({
                "ok":true,"connected":false,"mode":"unknown","ip":"",
                "message":"isolated contract probe"
            })));
        };
        let Some(host) = args.host.as_deref() else {
            return Err(ErrorData::invalid_params(
                "only explicit string host is accepted",
                None,
            ));
        };
        let call =
            invocation(config, host, action).map_err(|e| ErrorData::invalid_params(e, None))?;
        let index = config
            .targets
            .iter()
            .position(|t| t.target_pc == host)
            .expect("validated target");
        let deadline = if action.read_only() {
            PROBE_DEADLINE
        } else {
            DEADLINE
        };
        let started = tokio::time::Instant::now();
        let _guard = match tokio::time::timeout(deadline, self.locks[index].lock()).await {
            Ok(guard) => guard,
            Err(_) => {
                let error = BackendResult::error(
                    host,
                    "TIMEOUT",
                    format!(
                        "another operation on this host held the lock for {} seconds; not retried; outcome may be unknown",
                        deadline.as_secs()
                    ),
                );
                return Ok(structured(error));
            }
        };
        let remaining = deadline.saturating_sub(started.elapsed());
        let result = match execute_within(call, remaining).await {
            Ok(result) => result,
            Err(error) => BackendResult::error(host, error.code, error.message),
        };
        Ok(structured(result))
    }
}

impl ServerHandler for VpnServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("joons-vpn", REVISION).with_title("JOONS VPN 261220"),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        self.invoke(
            request.name.as_ref(),
            Value::Object(request.arguments.unwrap_or_default()),
        )
        .await
        .map(Into::into)
    }
}
