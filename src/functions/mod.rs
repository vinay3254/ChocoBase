//! Serverless Edge Functions Runtime for ChocoBase.
//! Provides deployment, lifecycle management, and isolated sandboxed execution of serverless functions
//! with timeout enforcement, subprocess isolation, environment sandboxing, and stdout/stderr capture.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::auth::ExecutionContext;
use crate::engine::SharedDatabase;
use crate::error::{DbError, Result};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FunctionMetadata {
    pub name: String,
    pub runtime: String,
    pub entrypoint: String,
    pub timeout_ms: u64,
    pub env: HashMap<String, String>,
    pub verify_jwt: bool,
    pub created_at: u64,
}

#[derive(Debug, Clone)]
pub struct DeployedFunction {
    pub metadata: FunctionMetadata,
    pub script: String,
}

#[derive(Clone, Default)]
pub struct FunctionRegistry {
    functions: Arc<RwLock<HashMap<String, DeployedFunction>>>,
}

pub fn ensure_functions_table(db: &SharedDatabase) {
    let sql = "CREATE TABLE _functions (name TEXT PRIMARY KEY, runtime TEXT, entrypoint TEXT, timeout_ms INTEGER, env_json TEXT, verify_jwt BOOLEAN, script TEXT, created_at INTEGER)";
    let _ = db.execute_with_context(sql, &ExecutionContext::admin());
}

pub fn is_trusted_local_enabled() -> bool {
    match std::env::var("CHOCOBASE_TRUSTED_LOCAL_FUNCTIONS") {
        Ok(val) => val == "true" || val == "1" || val == "yes",
        Err(_) => false,
    }
}

pub fn is_command_in_path(cmd_name: &str) -> bool {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let p = dir.join(cmd_name);
            if p.is_file() {
                return true;
            }
            #[cfg(windows)]
            if dir.join(format!("{cmd_name}.exe")).is_file() {
                return true;
            }
        }
    }
    false
}

impl FunctionRegistry {
    pub fn new() -> Self {
        Self {
            functions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn load_from_db(db: &SharedDatabase) -> Self {
        ensure_functions_table(db);
        let registry = Self::new();
        let sql = "SELECT name, runtime, entrypoint, timeout_ms, env_json, verify_jwt, script, created_at FROM _functions";
        if let Ok(crate::engine::ExecResult::Rows { rows, .. }) =
            db.execute_with_context(sql, &ExecutionContext::admin())
        {
            let mut map = registry.functions.write().unwrap();
            for r in rows {
                let name = match &r[0] {
                    crate::types::value::Value::Text(s) => s.clone(),
                    _ => continue,
                };
                let runtime = match &r[1] {
                    crate::types::value::Value::Text(s) => s.clone(),
                    _ => "process".into(),
                };
                let entrypoint = match &r[2] {
                    crate::types::value::Value::Text(s) => s.clone(),
                    _ => "index.ts".into(),
                };
                let timeout_ms = match &r[3] {
                    crate::types::value::Value::Integer(i) => *i as u64,
                    _ => 5000,
                };
                let env_str = match &r[4] {
                    crate::types::value::Value::Text(s) => s.as_str(),
                    _ => "{}",
                };
                let env: HashMap<String, String> =
                    serde_json::from_str(env_str).unwrap_or_default();
                let verify_jwt = match &r[5] {
                    crate::types::value::Value::Boolean(b) => *b,
                    _ => false,
                };
                let script = match &r[6] {
                    crate::types::value::Value::Text(s) => s.clone(),
                    _ => String::new(),
                };
                let created_at = match &r[7] {
                    crate::types::value::Value::Integer(i) => *i as u64,
                    _ => 0,
                };

                let meta = FunctionMetadata {
                    name: name.clone(),
                    runtime,
                    entrypoint,
                    timeout_ms,
                    env,
                    verify_jwt,
                    created_at,
                };
                map.insert(name, DeployedFunction { metadata: meta, script });
            }
        }
        registry
    }

    pub fn deploy(&self, meta: FunctionMetadata, script: String) -> Result<()> {
        if meta.name.trim().is_empty() {
            return Err(DbError::Plan(crate::error::PlanError::InvalidSchema(
                "function name cannot be empty".into(),
            )));
        }
        let valid_runtimes = [
            "deno", "node", "python", "python3", "process", "shell", "sh", "bash",
        ];
        if !valid_runtimes.contains(&meta.runtime.as_str()) {
            return Err(DbError::Plan(crate::error::PlanError::InvalidSchema(
                format!("runtime '{}' is not supported; supported runtimes are: deno (permission-restricted), or node, python3, shell under explicit trusted-local opt-in", meta.runtime)
            )));
        }

        let mut map = self.functions.write().unwrap();
        map.insert(
            meta.name.clone(),
            DeployedFunction {
                metadata: meta,
                script,
            },
        );
        Ok(())
    }

    pub fn deploy_and_persist(
        &self,
        meta: FunctionMetadata,
        script: String,
        db: &SharedDatabase,
    ) -> Result<()> {
        ensure_functions_table(db);
        let esc_name = meta.name.replace('\'', "''");
        let esc_rt = meta.runtime.replace('\'', "''");
        let esc_ep = meta.entrypoint.replace('\'', "''");
        let env_json = serde_json::to_string(&meta.env).unwrap_or_else(|_| "{}".into());
        let esc_env = env_json.replace('\'', "''");
        let esc_script = script.replace('\'', "''");
        let v_jwt = if meta.verify_jwt { "TRUE" } else { "FALSE" };

        let del_sql = format!("DELETE FROM _functions WHERE name = '{esc_name}'");
        db.execute_with_context(&del_sql, &ExecutionContext::admin())?;
        let insert_sql = format!(
            "INSERT INTO _functions (name, runtime, entrypoint, timeout_ms, env_json, verify_jwt, script, created_at) VALUES ('{esc_name}', '{esc_rt}', '{esc_ep}', {}, '{esc_env}', {v_jwt}, '{esc_script}', {})",
            meta.timeout_ms,
            meta.created_at
        );
        db.execute_with_context(&insert_sql, &ExecutionContext::admin())?;
        self.deploy(meta, script)
    }

    pub fn get(&self, name: &str) -> Option<DeployedFunction> {
        self.functions.read().unwrap().get(name).cloned()
    }

    pub fn list(&self) -> Vec<FunctionMetadata> {
        self.functions
            .read()
            .unwrap()
            .values()
            .map(|f| f.metadata.clone())
            .collect()
    }

    pub fn delete(&self, name: &str) -> bool {
        self.functions.write().unwrap().remove(name).is_some()
    }

    pub fn delete_and_persist(&self, name: &str, db: &SharedDatabase) -> Result<bool> {
        let esc_name = name.replace('\'', "''");
        let del_sql = format!("DELETE FROM _functions WHERE name = '{esc_name}'");
        db.execute_with_context(&del_sql, &ExecutionContext::admin())?;
        Ok(self.delete(name))
    }

    pub async fn execute(
        &self,
        name: &str,
        payload: &serde_json::Value,
        ctx: &ExecutionContext,
        _db: &SharedDatabase,
    ) -> Result<serde_json::Value> {
        let func = match self.get(name) {
            Some(f) => f,
            None => {
                return Err(DbError::Plan(crate::error::PlanError::NoSuchTable(
                    format!("function '{name}' not found"),
                )))
            }
        };

        if func.metadata.verify_jwt && !ctx.is_authenticated() && !ctx.is_admin {
            return Err(DbError::Exec(crate::error::ExecError::InvalidValue(
                "authentication required to invoke function".into(),
            )));
        }

        let timeout_duration = Duration::from_millis(if func.metadata.timeout_ms == 0 {
            5000
        } else {
            func.metadata.timeout_ms
        });

        let runtime = func.metadata.runtime.as_str();
        let script = func.script.trim();

        if script.is_empty() {
            return Err(DbError::Plan(crate::error::PlanError::InvalidSchema(
                "function script is empty".into(),
            )));
        }

        let valid_runtimes = [
            "deno", "node", "python", "python3", "process", "shell", "sh", "bash",
        ];
        if !valid_runtimes.contains(&runtime) {
            return Err(DbError::Plan(crate::error::PlanError::InvalidSchema(
                format!("runtime '{runtime}' is not supported; supported runtimes are: deno (permission-restricted), or node, python3, shell under explicit trusted-local opt-in")
            )));
        }

        if runtime != "deno" && !is_trusted_local_enabled() {
            return Err(DbError::Plan(crate::error::PlanError::InvalidSchema(
                format!("runtime '{runtime}' is an un-sandboxed host runtime and is disabled by default for security; set CHOCOBASE_TRUSTED_LOCAL_FUNCTIONS=true to enable trusted-local runtimes or use permission-restricted 'deno'")
            )));
        }

        if runtime == "deno" && !is_command_in_path("deno") {
            return Err(DbError::Exec(crate::error::ExecError::InvalidValue(
                "deno runtime is not installed or unavailable in PATH; please install Deno to execute permission-restricted functions".into()
            )));
        }

        let temp_dir_path = std::env::temp_dir().join(format!(
            "chocobase_fn_{}_{}_{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir_path);

        let mut cmd = match runtime {
            "deno" => {
                let handler_path = temp_dir_path.join("handler.ts");
                let _ = std::fs::write(&handler_path, script);
                let runner_ts = r#"
let capturedHandler: any = null;
(Deno as any).serve = (opt: any, h: any) => { capturedHandler = typeof opt === "function" ? opt : h; };
let fn: any = null;
try {
  const mod = await import("./handler.ts");
  fn = capturedHandler || mod.default;
} catch (e: any) {
  console.error("Module load error:", e?.message || String(e));
  Deno.exit(1);
}
if (typeof fn === "function") {
  const payloadStr = Deno.env.get("CHOCOBASE_FUNCTION_PAYLOAD") || "{}";
  let payload: any = {};
  try { payload = JSON.parse(payloadStr); } catch { payload = { raw: payloadStr }; }
  const req = new Request("http://localhost/function", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload)
  });
  try {
    const res = await fn(req);
    if (res instanceof Response) {
      console.log(await res.text());
    } else if (typeof res === "object") {
      console.log(JSON.stringify(res));
    } else {
      console.log(String(res));
    }
  } catch (e: any) {
    console.error("Execution error:", e?.message || String(e));
    Deno.exit(1);
  }
}
"#;
                let runner_path = temp_dir_path.join("_runner.ts");
                let _ = std::fs::write(&runner_path, runner_ts);
                let mut allow_env = "CHOCOBASE_FUNCTION_PAYLOAD,CHOCOBASE_USER_ID,CHOCOBASE_USER_ROLE,TMPDIR,HOME".to_string();
                for k in func.metadata.env.keys() {
                    allow_env.push(',');
                    allow_env.push_str(k);
                }
                let mut c = Command::new("deno");
                c.args([
                    "run",
                    "--no-prompt",
                    &format!("--allow-env={allow_env}"),
                    "--allow-read=.",
                    "--allow-write=.",
                    "--v8-flags=--max-old-space-size=128",
                    "_runner.ts",
                ]);
                c
            }
            "node" => {
                let handler_path = temp_dir_path.join("handler.js");
                let runner_js = format!(
                    r#"
const payload = JSON.parse(process.env.CHOCOBASE_FUNCTION_PAYLOAD || '{{}}');
const run = () => {{
  {script}
}};
const res = run();
if (res !== undefined && res !== null) {{
  console.log(typeof res === 'object' ? JSON.stringify(res) : String(res));
}}
"#
                );
                let _ = std::fs::write(&handler_path, &runner_js);
                let mut c = Command::new("node");
                c.args(["--max-old-space-size=128", "handler.js"]);
                c
            }
            "python" | "python3" => {
                let handler_path = temp_dir_path.join("handler.py");
                let _ = std::fs::write(&handler_path, script);
                let mut c = Command::new("python3");
                c.args(["handler.py"]);
                c
            }
            "process" | "shell" | "sh" | "bash" => {
                if cfg!(windows) {
                    let mut c = Command::new("cmd");
                    c.args(["/C", script]);
                    c
                } else {
                    let mut c = Command::new("sh");
                    c.args(["-c", script]);
                    c
                }
            }
            _ => {
                let _ = std::fs::remove_dir_all(&temp_dir_path);
                return Err(DbError::Plan(crate::error::PlanError::InvalidSchema(
                    format!("runtime '{runtime}' is not supported")
                )));
            }
        };

        // Enforce strict environment isolation: do NOT leak host daemon environment
        cmd.env_clear();
        let safe_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".into());
        cmd.env("PATH", &safe_path);
        cmd.env("TMPDIR", &temp_dir_path);
        cmd.env("HOME", &temp_dir_path);
        cmd.current_dir(&temp_dir_path);

        let payload_str = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
        cmd.env("CHOCOBASE_FUNCTION_PAYLOAD", &payload_str);
        if let Some(user_id) = ctx.user_id {
            cmd.env("CHOCOBASE_USER_ID", user_id.to_string());
        }
        if let Some(role) = &ctx.role {
            cmd.env("CHOCOBASE_USER_ROLE", role);
        }
        for (k, v) in &func.metadata.env {
            cmd.env(k, v);
        }

        #[cfg(unix)]
        {
            cmd.process_group(0);
        }

        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&temp_dir_path);
                return Err(DbError::Exec(crate::error::ExecError::InvalidValue(format!(
                    "failed to spawn function process: {e}"
                ))));
            }
        };

        if let Some(mut stdin) = child.stdin.take() {
            let input_bytes = serde_json::to_vec(payload).unwrap_or_default();
            let _ = stdin.write_all(&input_bytes).await;
            let _ = stdin.flush().await;
        }

        let exec_future = async {
            let mut stdout_buf = Vec::new();
            let mut stderr_buf = Vec::new();

            if let Some(stdout) = child.stdout.take() {
                let mut limited = stdout.take(1_048_576);
                let _ = limited.read_to_end(&mut stdout_buf).await;
            }
            if let Some(stderr) = child.stderr.take() {
                let mut limited = stderr.take(1_048_576);
                let _ = limited.read_to_end(&mut stderr_buf).await;
            }

            let status = child.wait().await?;
            Ok::<(std::process::ExitStatus, Vec<u8>, Vec<u8>), std::io::Error>((
                status, stdout_buf, stderr_buf,
            ))
        };

        let result = match tokio::time::timeout(timeout_duration, exec_future).await {
            Ok(Ok((status, stdout, stderr))) => {
                if !status.success() {
                    let err_msg = String::from_utf8_lossy(&stderr);
                    Err(DbError::Exec(crate::error::ExecError::InvalidValue(
                        format!(
                            "function execution failed with exit code {:?}: {}",
                            status.code(),
                            err_msg.trim()
                        ),
                    )))
                } else {
                    let output_str = String::from_utf8_lossy(&stdout).trim().to_string();
                    if let Ok(json_val) = serde_json::from_str::<serde_json::Value>(&output_str) {
                        Ok(json_val)
                    } else {
                        Ok(serde_json::json!({
                            "status": "ok",
                            "output": output_str
                        }))
                    }
                }
            }
            Ok(Err(e)) => Err(DbError::Exec(crate::error::ExecError::InvalidValue(
                format!("function I/O error: {e}"),
            ))),
            Err(_) => {
                #[cfg(unix)]
                {
                    if let Some(pid) = child.id() {
                        unsafe {
                            libc::kill(-(pid as i32), libc::SIGKILL);
                        }
                    }
                }
                let _ = child.kill().await;
                Err(DbError::Exec(crate::error::ExecError::InvalidValue(
                    format!(
                        "function execution timed out after {}ms",
                        func.metadata.timeout_ms
                    ),
                )))
            }
        };

        let _ = std::fs::remove_dir_all(&temp_dir_path);
        result
        }
    }
