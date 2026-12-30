//! MCP（Model Context Protocol）客户端与本地脚本插件生态。
//! - MCP 配置：%APPDATA%\Shell\mcp.json，标准 stdio JSON-RPC 2.0（兼容按行 JSON 与 Content-Length 两种传输）；
//!   每个服务器按需启动为子进程（无控制台窗口），首次使用时执行 initialize / notifications/initialized / tools/list，
//!   通过 mcp_list 发现工具、mcp_call 调用工具，结果返回文本/结构化内容。
//! - 本地插件：%APPDATA%\Shell\plugins\*.json 清单（name/description/command/args/cwd/timeout_sec/enabled），
//!   调用时以环境变量 NOVA_PLUGIN_ARGS 与标准输入传入参数 JSON，捕获标准输出/错误，超时自动终止。
//! - 统一由 plugin_list / plugin_call 暴露给 AI；mcp_call 与 plugin_call 受权限等级限制并写入审计日志。

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

fn habilitado() -> bool {
    crate::shell::setting("ilha_mcp", "1") != "0"
}

fn pasta_shell() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Shell")
}
fn caminho_mcp() -> PathBuf {
    pasta_shell().join("mcp.json")
}
fn pasta_plugins() -> PathBuf {
    pasta_shell().join("plugins")
}

/// 确保配置目录/模板存在（设置页按钮与 mcp_list 都会调用）
pub(crate) fn garantir_modelo() -> (PathBuf, PathBuf) {
    let dir = pasta_shell();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::create_dir_all(pasta_plugins());
    let f = caminho_mcp();
    if !f.exists() {
        // 模板预置 Playwright / Chrome DevTools（默认 enabled=false：不下载、不启动）
        let _ = std::fs::write(&f, comum::mcp_modelo::MODELO_MCP);
    }
    (f, pasta_plugins())
}

#[derive(Clone)]
struct ConfigServidor {
    nome: String,
    comando: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    cwd: String,
    ativo: bool,
}

fn parsear_servidores(txt: &str) -> Vec<ConfigServidor> {
    let v: Value = serde_json::from_str(txt).unwrap_or(Value::Null);
    let mut out = Vec::new();
    let mut push_cfg = |nome: &str, o: &Value| {
        let Some(obj) = o.as_object() else { return };
        let comando = obj.get("command").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if comando.is_empty() || nome.trim().is_empty() {
            return;
        }
        let args: Vec<String> = match obj.get("args") {
            Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(|s| s.to_string()).unwrap_or_else(|| x.to_string())).collect(),
            Some(Value::String(s)) => s.split_whitespace().map(|x| x.to_string()).collect(),
            _ => Vec::new(),
        };
        let mut env: Vec<(String, String)> = Vec::new();
        if let Some(Value::Object(m)) = obj.get("env") {
            for (k, val) in m {
                let s = val.as_str().map(|x| x.to_string()).unwrap_or_else(|| val.to_string());
                env.push((k.clone(), s));
            }
        }
        let cwd = obj.get("cwd").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        let ativo = obj.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true);
        out.push(ConfigServidor { nome: nome.to_string(), comando, args, env, cwd, ativo });
    };
    if let Some(obj) = v.as_object() {
        if let Some(Value::Object(srv)) = obj.get("servers") {
            for (n, o) in srv {
                push_cfg(n, o);
            }
        } else {
            for (n, o) in obj {
                if o.is_object() {
                    push_cfg(n, o);
                }
            }
        }
    } else if let Some(arr) = v.as_array() {
        for o in arr {
            if let Some(n) = o.get("name").and_then(|x| x.as_str()) {
                push_cfg(n, o);
            }
        }
    }
    out
}

fn configs() -> Vec<ConfigServidor> {
    let txt = std::fs::read_to_string(caminho_mcp()).unwrap_or_default();
    parsear_servidores(&txt)
}

// ---------------- MCP stdio server process ----------------
#[derive(Clone, Debug)]
struct ToolMcp {
    nome: String,
    descricao: String,
    schema: Value,
}

struct Servidor {
    nome: String,
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    id: u64,
    tools: Vec<ToolMcp>,
}

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Servidor {
    fn enviar_pedido(&mut self, method: &str, params: Value) -> Result<u64, String> {
        self.id += 1;
        let id = self.id;
        let msg = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string();
        self.stdin.write_all(msg.as_bytes()).map_err(|e| format!("write stdin: {e}"))?;
        self.stdin.write_all(b"\n").map_err(|e| format!("write stdin: {e}"))?;
        self.stdin.flush().map_err(|e| format!("flush stdin: {e}"))?;
        Ok(id)
    }

    fn notificar(&mut self, method: &str, params: Option<Value>) -> Result<(), String> {
        let mut m = json!({"jsonrpc":"2.0","method":method});
        if let Some(p) = params {
            m["params"] = p;
        }
        let s = m.to_string();
        self.stdin.write_all(s.as_bytes()).map_err(|e| format!("write stdin: {e}"))?;
        self.stdin.write_all(b"\n").map_err(|e| format!("write stdin: {e}"))?;
        self.stdin.flush().map_err(|e| format!("flush stdin: {e}"))
    }

    fn esperar(&mut self, id: u64, timeout: Duration) -> Result<Value, String> {
        let t0 = Instant::now();
        loop {
            let resta = timeout.checked_sub(t0.elapsed()).unwrap_or(Duration::ZERO);
            if resta.is_zero() {
                return Err(format!("timeout waiting MCP response id={id}"));
            }
            let msg = match self.rx.recv_timeout(resta) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => return Err(format!("timeout waiting MCP response id={id}")),
                Err(RecvTimeoutError::Disconnected) => return Err("MCP server closed its stdout".into()),
            };
            let v: Value = match serde_json::from_str(&msg) {
                Ok(v) => v,
                Err(_) => continue, // 非 JSON 日志行忽略
            };
            let Some(obj) = v.as_object() else { continue };
            if let Some(rid) = obj.get("id") {
                if rid.as_u64() == Some(id) {
                    if let Some(err) = obj.get("error") {
                        return Err(format!("MCP error: {}", err.get("message").and_then(|x| x.as_str()).unwrap_or("unknown")));
                    }
                    return Ok(obj.get("result").cloned().unwrap_or(Value::Null));
                }
                // 服务器反向请求（sampling/roots 等）Nova 未实现：回 method not found 避免一直等
                if obj.get("method").is_some() {
                    let reply = json!({"jsonrpc":"2.0","id":rid,"error":{"code":-32601,"message":"not supported by Nova MCP client"}}).to_string();
                    let _ = self.stdin.write_all(reply.as_bytes());
                    let _ = self.stdin.write_all(b"\n");
                    let _ = self.stdin.flush();
                }
            }
        }
    }

    fn chamar(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.enviar_pedido(method, params)?;
        self.esperar(id, timeout)
    }
}

fn leitor_stdout(mut out: impl Read + Send + 'static, tx: std::sync::mpsc::Sender<String>) {
    let mut r = BufReader::new(&mut out);
    loop {
        let mut linha = String::new();
        match r.read_line(&mut linha) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let t = linha.trim_end_matches(['\r', '\n']);
        if t.starts_with("Content-Length:") || t.starts_with("content-length:") {
            let n = t.split(':').nth(1).and_then(|x| x.trim().parse::<usize>().ok()).unwrap_or(0);
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap_or(0) == 0 {
                    return;
                }
                if h.trim().is_empty() {
                    break;
                }
            }
            if n > 0 && n < 16 * 1024 * 1024 {
                let mut buf = vec![0u8; n];
                if r.read_exact(&mut buf).is_err() {
                    return;
                }
                if tx.send(String::from_utf8_lossy(&buf).to_string()).is_err() {
                    return;
                }
            }
        } else if !t.trim().is_empty() {
            if tx.send(t.to_string()).is_err() {
                return;
            }
        }
    }
}

fn iniciar_servidor(cfg: &ConfigServidor) -> Result<Servidor, String> {
    if cfg.comando.trim().is_empty() {
        return Err("empty command".into());
    }
    let mut cmd = Command::new(&cfg.comando);
    cmd.args(&cfg.args);
    if !cfg.cwd.trim().is_empty() {
        cmd.current_dir(&cfg.cwd);
    }
    for (k, v) in &cfg.env {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn {}: {e}", cfg.comando))?;
    let stdin = child.stdin.take().ok_or("no child stdin")?;
    let stdout = child.stdout.take().ok_or("no child stdout")?;
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || leitor_stdout(stdout, tx));
    let mut s = Servidor { nome: cfg.nome.clone(), child, stdin, rx, id: 0, tools: Vec::new() };
    let _init = s.chamar(
        "initialize",
        json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"Nova","version":"11.26"}}),
        Duration::from_secs(25),
    )?;
    s.notificar("notifications/initialized", None)?;
    // tools/list（支持 nextCursor 分页，最多 5 页）
    let mut cursor: Option<String> = None;
    for _ in 0..5 {
        let mut params = json!({});
        if let Some(c) = &cursor {
            params["cursor"] = json!(c);
        }
        let r = s.chamar("tools/list", params, Duration::from_secs(20))?;
        if let Some(Value::Array(arr)) = r.get("tools") {
            for t in arr {
                let nome = t.get("name").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                if nome.is_empty() {
                    continue;
                }
                let descricao = t.get("description").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let schema = t.get("inputSchema").cloned().unwrap_or_else(|| json!({}));
                s.tools.push(ToolMcp { nome, descricao, schema });
            }
        }
        cursor = r.get("nextCursor").and_then(|x| x.as_str()).map(|x| x.to_string());
        if cursor.is_none() {
            break;
        }
    }
    Ok(s)
}

fn servidores_slot() -> &'static Mutex<HashMap<String, Servidor>> {
    static M: OnceLock<Mutex<HashMap<String, Servidor>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

fn config_mudou_limpa() {
    // 配置或插件目录变化时间戳：变化时重启所有 MCP 服务器
    static ULT: OnceLock<Mutex<u64>> = OnceLock::new();
    let mtime = |p: &std::path::Path| -> u64 {
        std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
    };
    let mut m = mtime(&caminho_mcp());
    if let Ok(rd) = std::fs::read_dir(pasta_plugins()) {
        for e in rd.flatten() {
            if e.path().extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("json")) {
                m = m.wrapping_add(mtime(&e.path()));
            }
        }
    }
    let g = ULT.get_or_init(|| Mutex::new(0));
    if let Ok(mut ult) = g.lock() {
        if *ult != 0 && *ult != m {
            if let Ok(mut srv) = servidores_slot().lock() {
                srv.clear(); // Drop 会杀掉旧子进程
            }
        }
        *ult = m;
    }
}

fn achar_cfg(nome: &str) -> Option<ConfigServidor> {
    configs().into_iter().find(|c| c.nome.eq_ignore_ascii_case(nome.trim()))
}

fn com_servidor<T>(nome: &str, f: impl FnOnce(&mut Servidor) -> Result<T, String>) -> Result<T, String> {
    config_mudou_limpa();
    let cfg = achar_cfg(nome).ok_or_else(|| format!("MCP server \"{nome}\" is not configured in {}", caminho_mcp().to_string_lossy()))?;
    if !cfg.ativo {
        return Err(format!("MCP server \"{nome}\" is disabled in mcp.json"));
    }
    let mut guard = servidores_slot().lock().map_err(|_| "MCP state lock poisoned")?;
    if !guard.contains_key(&cfg.nome) {
        let s = iniciar_servidor(&cfg).map_err(|e| format!("could not start MCP server \"{}\": {e}", cfg.nome))?;
        guard.insert(cfg.nome.clone(), s);
    }
    let r = {
        let s = guard.get_mut(&cfg.nome).ok_or("server disappeared")?;
        f(s)
    };
    if r.is_err() {
        guard.remove(&cfg.nome); // 出错时丢弃，下次重新启动
    }
    r
}

fn garantir_servidor(nome: &str) -> Result<(), String> {
    // 审计要点：启动 MCP 服务器等同执行外部命令，只读权限下不允许拉起子进程
    if !crate::permissoes::pode_agir() {
        return Err("BLOCKED by permission level: starting MCP servers is not allowed in read-only mode".into());
    }
    com_servidor(nome, |_| Ok(()))
}

fn texto_resultado_mcp(result: &Value) -> (bool, String) {
    let is_err = result.get("isError").and_then(|x| x.as_bool()).unwrap_or(false);
    let mut partes: Vec<String> = Vec::new();
    if let Some(Value::Array(arr)) = result.get("content") {
        for it in arr {
            match it.get("type").and_then(|x| x.as_str()).unwrap_or("") {
                "text" => {
                    if let Some(t) = it.get("text").and_then(|x| x.as_str()) {
                        partes.push(t.to_string());
                    }
                }
                "image" => {
                    let mime = it.get("mimeType").and_then(|x| x.as_str()).unwrap_or("image");
                    partes.push(format!("[image {mime} returned by MCP tool; {} base64 chars]", it.get("data").and_then(|x| x.as_str()).map(|s| s.len()).unwrap_or(0)));
                }
                "resource" => {
                    let r = it.get("resource").cloned().unwrap_or(Value::Null);
                    let uri = r.get("uri").and_then(|x| x.as_str()).unwrap_or("");
                    let txt = r.get("text").and_then(|x| x.as_str()).map(|s| s.to_string()).unwrap_or_default();
                    partes.push(format!("[resource {uri}] {txt}"));
                }
                other => partes.push(format!("[{other}] {}", it.to_string().chars().take(500).collect::<String>())),
            }
        }
    }
    if let Some(sc) = result.get("structuredContent") {
        if !sc.is_null() {
            partes.push(format!("structuredContent: {sc}"));
        }
    }
    let mut txt = partes.join("\n");
    if txt.trim().is_empty() {
        txt = result.to_string();
    }
    (is_err, txt.chars().take(12000).collect())
}

fn chamar_tool_mcp(server: &str, tool: &str, args: Value) -> Result<String, String> {
    if !crate::permissoes::pode_agir() {
        return Err("BLOCKED by permission level: MCP tool calls are not allowed in read-only mode".into());
    }
    com_servidor(server, |s| {
        if !s.tools.iter().any(|t| t.nome == tool) {
            return Err(format!("tool \"{tool}\" not found on MCP server \"{}\"; available: {}", s.nome, s.tools.iter().map(|t| t.nome.as_str()).collect::<Vec<_>>().join(", ")));
        }
        let r = s.chamar("tools/call", json!({"name": tool, "arguments": args}), Duration::from_secs(60))?;
        let (is_err, txt) = texto_resultado_mcp(&r);
        if is_err {
            Err(format!("MCP tool returned error: {txt}"))
        } else {
            Ok(txt)
        }
    })
}

fn resumo_schema(schema: &Value) -> String {
    let mut req: Vec<String> = Vec::new();
    if let Some(Value::Array(a)) = schema.get("required") {
        for x in a {
            if let Some(s) = x.as_str() {
                req.push(s.to_string());
            }
        }
    }
    let mut props: Vec<String> = Vec::new();
    if let Some(Value::Object(o)) = schema.get("properties") {
        for (k, v) in o {
            let tipo = v.get("type").and_then(|x| x.as_str()).unwrap_or("any");
            props.push(format!("{k}:{tipo}"));
        }
    }
    format!(
        "{}{}",
        if props.is_empty() { String::new() } else { format!("params={{{}}}", props.join(", ")) },
        if req.is_empty() { String::new() } else { format!(" required=[{}]", req.join(", ")) }
    )
}

fn ferramenta_mcp_list() -> String {
    if !habilitado() {
        return "ERROR: MCP/plugin support is disabled in Settings > Siri & Jarvis > 浏览器与扩展".into();
    }
    let (cfg_path, plug_dir) = garantir_modelo();
    let cfgs = configs();
    let mut out = format!("MCP config: {}\nLocal script plugins dir: {}\n", cfg_path.to_string_lossy(), plug_dir.to_string_lossy());
    if cfgs.is_empty() {
        out.push_str("MCP servers: none configured. Add entries under \"servers\" in mcp.json, e.g.\n");
        out.push_str("{\"servers\":{\"filesystem\":{\"command\":\"npx\",\"args\":[\"-y\",\"@modelcontextprotocol/server-filesystem\",\"C:\\\\Users\\\\me\"],\"enabled\":true}}}\n");
    } else {
        out.push_str(&format!("MCP servers ({}):\n", cfgs.len()));
        for c in &cfgs {
            if !c.ativo {
                out.push_str(&format!("- {} [disabled] command={} {}\n", c.nome, c.comando, c.args.join(" ")));
                continue;
            }
            // 只读权限：只显示配置，不启动服务器；需要调用或发现工具时再提示切换权限
            if !crate::permissoes::pode_agir() {
                out.push_str(&format!("- {} [configured, not started: read-only permission level]\n", c.nome));
                continue;
            }
            match garantir_servidor(&c.nome).and_then(|_| {
                let g = servidores_slot().lock().map_err(|_| "lock".to_string())?;
                Ok(g.get(&c.nome).map(|s| s.tools.clone()).unwrap_or_default())
            }) {
                Ok(tools) => {
                    out.push_str(&format!("- {} [ready, {} tools]\n", c.nome, tools.len()));
                    for t in tools.iter().take(60) {
                        let desc: String = t.descricao.chars().take(160).collect();
                        out.push_str(&format!("  * {}/{} — {} {}\n", c.nome, t.nome, desc.replace('\n', " "), resumo_schema(&t.schema)));
                    }
                }
                Err(e) => out.push_str(&format!("- {} [failed: {}]\n", c.nome, e.replace('\n', " "))),
            }
        }
    }
    // 本地脚本插件
    let plugins = plugins_script();
    if plugins.is_empty() {
        out.push_str("\nLocal script plugins: none. Put a JSON manifest in the plugins folder:\n");
        out.push_str("{\"name\":\"hello\",\"description\":\"Say hello\",\"command\":\"powershell\",\"args\":[\"-NoProfile\",\"-File\",\"hello.ps1\"],\"enabled\":true}\n");
    } else {
        out.push_str(&format!("\nLocal script plugins ({}):\n", plugins.len()));
        for p in plugins {
            out.push_str(&format!("- {} — {} (command: {} {})\n", p.nome, p.descricao.chars().take(160).collect::<String>().replace('\n', " "), p.comando, p.args.join(" ")));
        }
    }
    out.push_str("\nUse mcp_call(server, tool, arguments) or plugin_call(server=..., tool=..., arguments=...) for MCP; plugin_call(plugin=..., arguments=...) for local script plugins.");
    out
}

fn ferramenta_mcp_call(args: &str) -> String {
    if !habilitado() {
        return "ERROR: MCP/plugin support is disabled in Settings > Siri & Jarvis > 浏览器与扩展".into();
    }
    let v: Value = serde_json::from_str(args).unwrap_or(Value::Null);
    let server = v.get("server").or_else(|| v.get("nome")).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let tool = v.get("tool").or_else(|| v.get("name")).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    if server.is_empty() || tool.is_empty() {
        return "ERROR: mcp_call needs server and tool (call mcp_list first)".into();
    }
    let params = match v.get("arguments").or_else(|| v.get("args")).or_else(|| v.get("params")) {
        Some(Value::String(s)) if !s.trim().is_empty() => match serde_json::from_str::<Value>(s) {
            Ok(x) => x,
            Err(e) => return format!("ERROR: arguments is not valid JSON: {e}"),
        },
        Some(other) if !other.is_null() => other.clone(),
        _ => json!({}),
    };
    let r = chamar_tool_mcp(&server, &tool, params.clone());
    let txt = match r {
        Ok(t) => t,
        Err(e) => format!("ERROR: {e}"),
    };
    crate::permissoes::auditar("mcp_call", args, &txt);
    crate::registro_live::passo("mcp_call", args, &txt, !txt.starts_with("ERROR"), 0);
    txt
}

// ---------------- local script plugins ----------------
#[derive(Clone)]
struct PluginScript {
    nome: String,
    descricao: String,
    comando: String,
    args: Vec<String>,
    cwd: String,
    env: Vec<(String, String)>,
    timeout_sec: u64,
    ativo: bool,
}

fn parsear_plugin(nome_arquivo: &str, txt: &str) -> Option<PluginScript> {
    let v: Value = serde_json::from_str(txt).ok()?;
    let nome = v.get("name").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let nome = if nome.is_empty() { nome_arquivo.trim_end_matches(".json").to_string() } else { nome };
    if nome.is_empty() {
        return None;
    }
    let comando = v.get("command").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    if comando.is_empty() {
        return None;
    }
    let args: Vec<String> = match v.get("args") {
        Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(|s| s.to_string()).unwrap_or_else(|| x.to_string())).collect(),
        _ => Vec::new(),
    };
    let mut env = Vec::new();
    if let Some(Value::Object(m)) = v.get("env") {
        for (k, val) in m {
            env.push((k.clone(), val.as_str().map(|x| x.to_string()).unwrap_or_else(|| val.to_string())));
        }
    }
    Some(PluginScript {
        nome,
        descricao: v.get("description").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(),
        comando,
        args,
        cwd: v.get("cwd").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(),
        env,
        timeout_sec: v.get("timeout_sec").and_then(|x| x.as_u64()).unwrap_or(30).clamp(1, 300),
        ativo: v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true),
    })
}

fn plugins_script() -> Vec<PluginScript> {
    let dir = pasta_plugins();
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(&dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("json")) {
            if let Some(nome) = p.file_name().and_then(|x| x.to_str()) {
                if let Ok(txt) = std::fs::read_to_string(&p) {
                    if let Some(pl) = parsear_plugin(nome, &txt) {
                        out.push(pl);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.nome.cmp(&b.nome));
    out
}

fn rodar_com_timeout(mut cmd: Command, stdin_data: Option<String>, timeout: Duration) -> Result<(i32, String, String), String> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn failed: {e}"))?;
    if let Some(mut si) = child.stdin.take() {
        if let Some(d) = stdin_data.as_deref() {
            let _ = si.write_all(d.as_bytes());
        }
    }
    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    // 读取上限：插件可能输出巨量内容，只保留前 1MB（继续排空管道，避免子进程写满管道卡死）
    const LIMITE_SAIDA: usize = 1024 * 1024;
    let t_out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = so.as_mut() {
            let mut tmp = [0u8; 8192];
            loop {
                match s.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf.len() < LIMITE_SAIDA {
                            let room = LIMITE_SAIDA - buf.len();
                            buf.extend_from_slice(&tmp[..n.min(room)]);
                        }
                    }
                }
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let t_err = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = se.as_mut() {
            let mut tmp = [0u8; 8192];
            loop {
                match s.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf.len() < 256 * 1024 {
                            let room = 256 * 1024 - buf.len();
                            buf.extend_from_slice(&tmp[..n.min(room)]);
                        }
                    }
                }
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let t0 = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if t0.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("plugin timed out after {} s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(e) => return Err(format!("wait failed: {e}")),
        }
    };
    let out = t_out.join().unwrap_or_default();
    let err = t_err.join().unwrap_or_default();
    Ok((status.code().unwrap_or(-1), out, err))
}

fn chamar_plugin_script(nome: &str, arguments: Value) -> Result<String, String> {
    if !crate::permissoes::pode_agir() {
        return Err("BLOCKED by permission level: plugin calls are not allowed in read-only mode".into());
    }
    let plugins = plugins_script();
    let p = plugins.iter().find(|p| p.nome.eq_ignore_ascii_case(nome.trim())).or_else(|| plugins.iter().find(|p| p.nome.to_lowercase().contains(&nome.trim().to_lowercase())));
    let Some(p) = p else {
        return Err(format!("plugin \"{nome}\" not found in {}", pasta_plugins().to_string_lossy()));
    };
    if !p.ativo {
        return Err(format!("plugin \"{}\" is disabled", p.nome));
    }
    let args_json = arguments.to_string();
    let mut cmd = if p.args.is_empty() && (p.comando.contains(' ') || p.comando.contains('\t')) {
        let mut c = Command::new("cmd");
        c.args(["/C", p.comando.as_str()]);
        c
    } else {
        let mut c = Command::new(&p.comando);
        c.args(&p.args);
        c
    };
    if !p.cwd.trim().is_empty() {
        cmd.current_dir(&p.cwd);
    }
    cmd.env("NOVA_PLUGIN_ARGS", &args_json);
    cmd.env("NOVA_PLUGIN_NAME", &p.nome);
    for (k, v) in &p.env {
        cmd.env(k, v);
    }
    let (code, out, err) = rodar_com_timeout(cmd, Some(args_json), Duration::from_secs(p.timeout_sec))?;
    let o: String = out.trim().chars().take(10000).collect();
    let e: String = err.trim().chars().take(4000).collect();
    if code != 0 {
        Err(format!("plugin \"{}\" exited with code {code}{}{}", p.nome, if o.is_empty() { String::new() } else { format!("; stdout: {o}") }, if e.is_empty() { String::new() } else { format!("; stderr: {e}") }))
    } else if o.is_empty() && !e.is_empty() {
        Ok(format!("(stderr) {e}"))
    } else if o.is_empty() {
        Ok(format!("plugin \"{}\" finished with no output", p.nome))
    } else {
        Ok(o)
    }
}

fn ferramenta_plugin_list() -> String {
    if !habilitado() {
        return "ERROR: MCP/plugin support is disabled in Settings > Siri & Jarvis > 浏览器与扩展".into();
    }
    let (cfg, plug_dir) = garantir_modelo();
    let mut out = ferramenta_mcp_list();
    out.push_str(&format!("\nPaths: mcp.json={} | plugins={}\n", cfg.to_string_lossy(), plug_dir.to_string_lossy()));
    out
}

fn ferramenta_plugin_call(args: &str) -> String {
    if !habilitado() {
        return "ERROR: MCP/plugin support is disabled in Settings > Siri & Jarvis > 浏览器与扩展".into();
    }
    let v: Value = serde_json::from_str(args).unwrap_or(Value::Null);
    let arguments = match v.get("arguments").or_else(|| v.get("args")).or_else(|| v.get("params")) {
        Some(Value::String(s)) if !s.trim().is_empty() => serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({ "input": s })),
        Some(other) if !other.is_null() => other.clone(),
        _ => json!({}),
    };
    let tem_mcp = v.get("server").is_some() || v.get("tool").is_some();
    let r = if tem_mcp {
        let server = v.get("server").and_then(|x| x.as_str()).unwrap_or("").trim();
        let tool = v.get("tool").and_then(|x| x.as_str()).unwrap_or("").trim();
        if server.is_empty() || tool.is_empty() {
            Err("plugin_call with MCP needs both server and tool".to_string())
        } else {
            chamar_tool_mcp(server, tool, arguments)
        }
    } else {
        let nome = v.get("plugin").or_else(|| v.get("name")).and_then(|x| x.as_str()).unwrap_or("").trim();
        if nome.is_empty() {
            Err("plugin_call needs plugin=<name> or server+tool".to_string())
        } else {
            chamar_plugin_script(nome, arguments)
        }
    };
    let txt = match r {
        Ok(t) => t,
        Err(e) => format!("ERROR: {e}"),
    };
    crate::permissoes::auditar("plugin_call", args, &txt);
    crate::registro_live::passo("plugin_call", args, &txt, !txt.starts_with("ERROR"), 0);
    txt
}

/// 工具入口：mcp_list / mcp_call / plugin_list / plugin_call
pub(crate) fn executar(nome: &str, args: &str) -> String {
    match nome {
        "mcp_list" => ferramenta_mcp_list(),
        "mcp_call" => ferramenta_mcp_call(args),
        "plugin_list" | "plugins" => ferramenta_plugin_list(),
        "plugin_call" => ferramenta_plugin_call(args),
        _ => format!("ERROR: unknown plugin tool {nome}"),
    }
}

/// --teste-mcp=<out>：用临时 mock MCP 服务器 + 临时脚本插件验证 MCP/插件闭环（不保留测试配置）
pub(crate) fn teste(saida: &str) -> i32 {
    let mut out = String::new();
    let dir = pasta_shell();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::create_dir_all(pasta_plugins());
    let f_mcp = caminho_mcp();
    let backup = std::fs::read_to_string(&f_mcp).ok();
    let script = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("teste-mcp.py");
    let _ = std::fs::create_dir_all(script.parent().unwrap());
    let py = r#"import sys, json
sys.stdin.reconfigure(encoding='utf-8')
sys.stdout.reconfigure(encoding='utf-8')
for line in sys.stdin:
    try: m = json.loads(line)
    except Exception: continue
    i = m.get("id"); method = m.get("method")
    if method == "initialize":
        r = {"jsonrpc":"2.0","id":i,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"mock","version":"1"}}}
    elif method == "tools/list":
        r = {"jsonrpc":"2.0","id":i,"result":{"tools":[{"name":"echo","description":"Echo text","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}}]}}
    elif method == "tools/call":
        r = {"jsonrpc":"2.0","id":i,"result":{"content":[{"type":"text","text":"ECHO:"+str(m.get("params",{}).get("arguments",{}).get("text",""))}]}}
    elif i is None:
        continue
    else:
        r = {"jsonrpc":"2.0","id":i,"result":{}}
    sys.stdout.write(json.dumps(r, ensure_ascii=False)+"\n"); sys.stdout.flush()
"#;
    let _ = std::fs::write(&script, py);
    // 模板预置自检：新装模板应带 playwright / chrome-devtools，且默认全部禁用（不下载、不启动）
    let cfg_modelo = parsear_servidores(comum::mcp_modelo::MODELO_MCP);
    let tpl_ok = cfg_modelo.len() == 2
        && cfg_modelo.iter().all(|c| !c.ativo)
        && cfg_modelo.iter().any(|c| c.nome == "playwright")
        && cfg_modelo.iter().any(|c| c.nome == "chrome-devtools");
    out.push_str(&format!(
        "template: {} (all disabled={})\n",
        cfg_modelo.iter().map(|c| c.nome.as_str()).collect::<Vec<_>>().join(", "),
        cfg_modelo.iter().all(|c| !c.ativo)
    ));
    let cfg_txt = json!({"servers":{"teste":{"command":"python","args":[script.to_string_lossy().to_string()],"enabled":true}}}).to_string();
    let _ = std::fs::write(&f_mcp, &cfg_txt);
    // 临时本地插件
    let plug_file = pasta_plugins().join("__nova_teste__.json");
    let plug_py = "import os,json; a=json.loads(os.environ.get('NOVA_PLUGIN_ARGS','{}')); print('PLUGIN:'+str(a.get('x','')))";
    let plug_cfg = json!({"name":"__nova_teste__","description":"test plugin","command":"python","args":["-c",plug_py],"enabled":true}).to_string();
    let _ = std::fs::write(&plug_file, &plug_cfg);
    config_mudou_limpa();
    let l = ferramenta_mcp_list();
    out.push_str(&format!("list:\n{l}\n"));
    let c1 = ferramenta_mcp_call(r#"{"server":"teste","tool":"echo","arguments":{"text":"你好"}}"#);
    out.push_str(&format!("mcp_call: {c1}\n"));
    let c2 = ferramenta_plugin_call(r#"{"plugin":"__nova_teste__","arguments":{"x":"ok"}}"#);
    out.push_str(&format!("plugin_call: {c2}\n"));
    let ok = l.contains("teste") && l.contains("echo") && c1.contains("ECHO:你好") && c2.contains("PLUGIN:ok") && tpl_ok;
    out.push_str(&format!("RESULT={}\n", if ok { "OK" } else { "FAIL" }));
    // 清理测试痕迹并恢复原配置
    if let Ok(mut srv) = servidores_slot().lock() {
        srv.clear();
    }
    let _ = std::fs::remove_file(&plug_file);
    let _ = std::fs::remove_file(&script);
    match backup {
        Some(b) => {
            let _ = std::fs::write(&f_mcp, b);
        }
        None => {
            // 本来没有配置（首次运行）：留下带预设的模板，和真实首次运行一致，而不是删掉文件
            let _ = std::fs::write(&f_mcp, comum::mcp_modelo::MODELO_MCP);
        }
    }
    if !saida.is_empty() {
        let _ = std::fs::write(saida, &out);
    }
    if ok { 0 } else { 1 }
}

/// 设置页按钮：打开/创建 mcp.json 与插件目录
pub(crate) fn abrir_arquivos() -> (String, String) {
    let (f, dir) = garantir_modelo();
    (f.to_string_lossy().to_string(), dir.to_string_lossy().to_string())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn parseia_config_mcp_em_varias_formas() {
        let txt = r#"{"servers":{"fs":{"command":"npx","args":["-y","@modelcontextprotocol/server-filesystem","C:\\tmp"],"env":{"A":"1"},"enabled":true},"off":{"command":"x","enabled":false}}}"#;
        let c = parsear_servidores(txt);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].nome, "fs");
        assert_eq!(c[0].args.len(), 3);
        assert_eq!(c[0].env[0], ("A".into(), "1".into()));
        assert!(!c[1].ativo);
        // 数组形式
        let c2 = parsear_servidores(r#"[{"name":"srv","command":"python","args":["mcp.py"]}]"#);
        assert_eq!(c2.len(), 1);
        assert_eq!(c2[0].nome, "srv");
        // 无 servers 包装的对象形式
        let c3 = parsear_servidores(r#"{"only":{"command":"node","args":"a.js --x"}}"#);
        assert_eq!(c3[0].nome, "only");
        assert_eq!(c3[0].args, vec!["a.js".to_string(), "--x".to_string()]);
        assert!(parsear_servidores("not json").is_empty());
    }

    #[test]
    fn modelo_presetado_tem_playwright_e_chrome_devtools_desligados() {
        let c = parsear_servidores(comum::mcp_modelo::MODELO_MCP);
        assert_eq!(c.len(), 2, "o modelo deve ter os dois presets");
        let nomes: Vec<&str> = c.iter().map(|s| s.nome.as_str()).collect();
        assert!(nomes.contains(&"playwright"));
        assert!(nomes.contains(&"chrome-devtools"));
        // 默认关闭：新装时不能自动拉起 npx（既不下载也不占资源）
        assert!(c.iter().all(|s| !s.ativo));
        let pw = c.iter().find(|s| s.nome == "playwright").unwrap();
        assert_eq!(pw.comando, "npx");
        assert!(pw.args.iter().any(|a| a.contains("@playwright/mcp")));
    }

    #[test]
    fn texto_resultado_mcp_extrai_texto_e_erro() {
        let r = json!({"content":[{"type":"text","text":"hello"},{"type":"text","text":"world"}],"isError":false});
        let (err, txt) = texto_resultado_mcp(&r);
        assert!(!err);
        assert_eq!(txt, "hello\nworld");
        let r2 = json!({"content":[{"type":"text","text":"boom"}],"isError":true});
        let (err2, txt2) = texto_resultado_mcp(&r2);
        assert!(err2);
        assert!(txt2.contains("boom"));
    }

    #[test]
    fn parseia_manifest_de_plugin_script() {
        let p = parsear_plugin("meu.json", r#"{"name":"hello","description":"Say hi","command":"powershell","args":["-NoProfile","-File","hello.ps1"],"timeout_sec":999}"#).unwrap();
        assert_eq!(p.nome, "hello");
        assert_eq!(p.args.len(), 3);
        assert_eq!(p.timeout_sec, 300);
        assert!(p.ativo);
        let p2 = parsear_plugin("fallback.json", r#"{"command":"cmd"}"#).unwrap();
        assert_eq!(p2.nome, "fallback");
        assert!(parsear_plugin("bad.json", r#"{"args":[]}"#).is_none());
    }

    #[test]
    fn resumo_schema_lista_parametros_e_obrigatorios() {
        let s = json!({"type":"object","properties":{"path":{"type":"string"},"limit":{"type":"integer"}},"required":["path"]});
        let r = resumo_schema(&s);
        assert!(r.contains("path:string"));
        assert!(r.contains("required=[path]"));
    }
}
