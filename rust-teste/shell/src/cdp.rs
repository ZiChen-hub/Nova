//! 浏览器 DOM/CDP 深度接入：通过 Chrome DevTools Protocol 读取网页 DOM/文本并执行真实点击、输入、导航。
//! - 自动发现本机已开启远程调试的 Edge/Chrome（默认扫描 9222-9232，可用 browser_cdp_port 指定）；
//! - 找不到时由 browser_act action=open 启动独立配置目录（%LOCALAPPDATA%\Nova\browser-profile）的浏览器，
//!   带 --remote-debugging-port，不修改用户日常浏览器资料；
//! - 读取 DOM 时给可见交互元素编号 b1..bN 并缓存选择器，browser_act 可用 target_id=bN 精确操作；
//! - 所有工具由 ilha_browser_cdp 开关控制，受助手权限等级约束并写入审计日志。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

fn habilitado() -> bool {
    crate::shell::setting("ilha_browser_cdp", "1") != "0"
}

fn agora_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

fn porta_configurada() -> u16 {
    if let Ok(p) = std::env::var("NOVA_CDP_TEST_PORT") {
        if let Ok(n) = p.trim().parse::<u16>() {
            return n.clamp(1024, 65535);
        }
    }
    crate::shell::setting("browser_cdp_port", "9222").trim().parse::<u16>().unwrap_or(9222).clamp(1024, 65535)
}

fn pasta_perfil() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("browser-profile")
}

// ---------------- HTTP local (127.0.0.1) ----------------
fn http_local(porta: u16, metodo: &str, caminho: &str) -> Result<(u32, String), String> {
    let addr: SocketAddr = ([127, 0, 0, 1], porta).into();
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).map_err(|e| format!("connect 127.0.0.1:{porta}: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_millis(3500)));
    let _ = s.set_write_timeout(Some(Duration::from_millis(1500)));
    let req = format!("{metodo} {caminho} HTTP/1.1\r\nHost: 127.0.0.1:{porta}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
    s.write_all(req.as_bytes()).map_err(|e| format!("write: {e}"))?;
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let t = String::from_utf8_lossy(&buf).to_string();
    let Some((head, body)) = t.split_once("\r\n\r\n") else {
        return Err("invalid HTTP response".into());
    };
    let status = head.split_whitespace().nth(1).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
    Ok((status, body.to_string()))
}

fn http_ok(porta: u16, metodo: &str, caminho: &str) -> Result<String, String> {
    let (st, body) = http_local(porta, metodo, caminho)?;
    if !(200..300).contains(&st) {
        return Err(format!("HTTP {st}"));
    }
    Ok(body)
}

/// 快速探测某个端口是否是开着 CDP 的 Chromium（超时压到 70ms，失败时不会像 connect_timeout=500ms 那样白等数秒）
fn sonda_cdp(porta: u16) -> bool {
    let addr: SocketAddr = ([127, 0, 0, 1], porta).into();
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(70)) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(350)));
    let _ = s.set_write_timeout(Some(Duration::from_millis(120)));
    let req = format!("GET /json/version HTTP/1.1\r\nHost: 127.0.0.1:{porta}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let t = String::from_utf8_lossy(&buf);
    (t.starts_with("HTTP/1.1 200") || t.starts_with("HTTP/1.0 200")) && t.contains("webSocketDebuggerUrl")
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ---------------- WebSocket local (RFC6455) ----------------
struct WsLocal {
    s: TcpStream,
    rng: u64,
}

fn ler_exato(s: &mut TcpStream, n: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; n];
    s.read_exact(&mut out).map_err(|e| format!("read ws: {e}"))?;
    Ok(out)
}

impl WsLocal {
    fn conectar(url: &str) -> Result<WsLocal, String> {
        let resto = url.strip_prefix("ws://").ok_or("only ws:// URLs are supported")?;
        let (hostport, path) = match resto.find('/') {
            Some(i) => (&resto[..i], &resto[i..]),
            None => (resto, "/"),
        };
        let (host, porta) = match hostport.rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().unwrap_or(80)),
            None => (hostport, 80u16),
        };
        let host = if host.is_empty() || host == "localhost" { "127.0.0.1" } else { host };
        let addr: SocketAddr = format!("{host}:{porta}").parse().map_err(|e| format!("bad ws address: {e}"))?;
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(1200)).map_err(|e| format!("ws connect: {e}"))?;
        let _ = s.set_read_timeout(Some(Duration::from_millis(12000)));
        let _ = s.set_write_timeout(Some(Duration::from_millis(3000)));
        let seed = (agora_ms() as u64) ^ ((std::process::id() as u64) << 17) ^ 0x9E3779B97F4A7C15;
        let rng = seed | 1;
        let chave_bytes: Vec<u8> = (0..16).map(|i| ((seed >> ((i % 8) * 8)) as u8) ^ (i as u8 * 37)).collect();
        let chave = crate::visao::base64(&chave_bytes);
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{porta}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {chave}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        s.write_all(req.as_bytes()).map_err(|e| format!("ws handshake write: {e}"))?;
        let mut resp = Vec::new();
        let mut tmp = [0u8; 1];
        while resp.len() < 8192 {
            if s.read_exact(&mut tmp).is_err() {
                return Err("ws handshake read failed".into());
            }
            resp.push(tmp[0]);
            if resp.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let cab = String::from_utf8_lossy(&resp);
        let linha = cab.lines().next().unwrap_or("");
        if !linha.contains(" 101 ") {
            return Err(format!("ws handshake refused: {}", linha.trim()));
        }
        Ok(WsLocal { s, rng })
    }

    fn prox(&mut self) -> u32 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.rng >> 32) as u32
    }

    fn enviar_quadro(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mut out = Vec::with_capacity(payload.len() + 14);
        out.push(0x80 | (opcode & 0x0f));
        let len = payload.len();
        if len < 126 {
            out.push(0x80 | len as u8);
        } else if len <= 65535 {
            out.push(0x80 | 126);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            out.push(0x80 | 127);
            out.extend_from_slice(&(len as u64).to_be_bytes());
        }
        let m = self.prox().to_le_bytes();
        out.extend_from_slice(&m);
        for (i, b) in payload.iter().enumerate() {
            out.push(b ^ m[i % 4]);
        }
        self.s.write_all(&out).map_err(|e| format!("ws write: {e}"))
    }

    fn enviar_texto(&mut self, texto: &str) -> Result<(), String> {
        self.enviar_quadro(1, texto.as_bytes())
    }

    fn ler_quadro(&mut self) -> Result<(u8, bool, Vec<u8>), String> {
        let h = ler_exato(&mut self.s, 2)?;
        let fin = h[0] & 0x80 != 0;
        let opcode = h[0] & 0x0f;
        let masked = h[1] & 0x80 != 0;
        let mut len = (h[1] & 0x7f) as usize;
        if len == 126 {
            let b = ler_exato(&mut self.s, 2)?;
            len = u16::from_be_bytes([b[0], b[1]]) as usize;
        } else if len == 127 {
            let b = ler_exato(&mut self.s, 8)?;
            len = u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as usize;
        }
        if len > 32 * 1024 * 1024 {
            return Err("ws frame too large".into());
        }
        let mask = if masked { Some(ler_exato(&mut self.s, 4)?) } else { None };
        let mut payload = if len > 0 { ler_exato(&mut self.s, len)? } else { Vec::new() };
        if let Some(m) = mask {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= m[i % 4];
            }
        }
        Ok((opcode, fin, payload))
    }

    fn receber_texto(&mut self) -> Result<String, String> {
        let mut acumulado: Vec<u8> = Vec::new();
        loop {
            let (op, fin, payload) = self.ler_quadro()?;
            match op {
                1 | 0 => {
                    acumulado.extend_from_slice(&payload);
                    if fin {
                        return Ok(String::from_utf8_lossy(&acumulado).to_string());
                    }
                }
                8 => return Err("ws closed by server".into()),
                9 => {
                    let _ = self.enviar_quadro(10, &payload);
                }
                10 => {}
                _ => {}
            }
        }
    }
}

// ---------------- CDP session ----------------
struct Cdp {
    ws: WsLocal,
    id: u64,
}

impl Cdp {
    fn abrir(ws_url: &str) -> Result<Cdp, String> {
        Ok(Cdp { ws: WsLocal::conectar(ws_url)?, id: 0 })
    }

    fn chamar(&mut self, metodo: &str, params: Value) -> Result<Value, String> {
        self.id += 1;
        let id = self.id;
        let msg = json!({"id": id, "method": metodo, "params": params}).to_string();
        self.ws.enviar_texto(&msg)?;
        let deadline = Instant::now() + Duration::from_secs(14);
        loop {
            if Instant::now() > deadline {
                return Err(format!("CDP timeout on {metodo}"));
            }
            let txt = self.ws.receber_texto()?;
            let v: Value = serde_json::from_str(&txt).unwrap_or(Value::Null);
            if v.get("id").and_then(|x| x.as_u64()) == Some(id) {
                if let Some(e) = v.get("error") {
                    return Err(format!("CDP error: {e}"));
                }
                return Ok(v.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    fn eval(&mut self, js: &str) -> Result<Value, String> {
        let r = self.chamar("Runtime.evaluate", json!({"expression": js, "returnByValue": true, "awaitPromise": true, "userGesture": true}))?;
        if let Some(ex) = r.get("exceptionDetails") {
            return Err(format!("JS exception: {}", ex.get("text").and_then(|x| x.as_str()).unwrap_or("error")));
        }
        Ok(r.get("result").and_then(|x| x.get("value")).cloned().unwrap_or(Value::Null))
    }

    fn eval_json(&mut self, js: &str) -> Result<Value, String> {
        let v = self.eval(js)?;
        match v {
            Value::String(s) => serde_json::from_str(&s).map_err(|e| format!("parse JS JSON: {e}: {}", s.chars().take(120).collect::<String>())),
            other => Ok(other),
        }
    }

    fn aguardar_carregar(&mut self, max_ms: u64) {
        let t0 = Instant::now();
        loop {
            if t0.elapsed().as_millis() as u64 >= max_ms {
                return;
            }
            if let Ok(Value::String(st)) = self.eval("document.readyState") {
                if st == "complete" || st == "interactive" {
                    std::thread::sleep(Duration::from_millis(160));
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    }
}

// ---------------- targets/discovery ------------
#[derive(Clone)]
struct Alvo {
    id: String,
    titulo: String,
    url: String,
    ws: String,
}

fn alvos(porta: u16) -> Result<Vec<Alvo>, String> {
    let body = http_ok(porta, "GET", "/json/list")?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("parse /json/list: {e}"))?;
    let mut out = Vec::new();
    if let Value::Array(a) = v {
        for item in a {
            let tipo = item.get("type").and_then(|x| x.as_str()).unwrap_or("");
            if tipo != "page" {
                continue;
            }
            let ws = item.get("webSocketDebuggerUrl").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if ws.is_empty() {
                continue;
            }
            out.push(Alvo {
                id: item.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                titulo: item.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                url: item.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                ws,
            });
        }
    }
    Ok(out)
}

fn porta_cache() -> &'static Mutex<Option<(Instant, Option<u16>)>> {
    static C: OnceLock<Mutex<Option<(Instant, Option<u16>)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}
fn porta_cache_def(v: Option<u16>) {
    if let Ok(mut g) = porta_cache().lock() {
        *g = Some((Instant::now(), v));
    }
}

fn achar_porta() -> Option<u16> {
    // 2 秒缓存：连续的工具调用不必每次都扫描 11 个端口（无浏览器时每次扫描最坏会多等数秒）
    if let Ok(g) = porta_cache().lock() {
        if let Some((t, v)) = g.as_ref() {
            if t.elapsed() < Duration::from_secs(2) {
                return *v;
            }
        }
    }
    let r = achar_porta_agora();
    porta_cache_def(r);
    r
}

fn achar_porta_agora() -> Option<u16> {
    let cfg = porta_configurada();
    if std::env::var("NOVA_CDP_TEST_PORT").is_ok() {
        // 自检模式只连接专用测试端口，绝不干扰用户正在使用的浏览器
        return if sonda_cdp(cfg) { Some(cfg) } else { None };
    }
    // 先单独探测配置端口（最常见的情况，一步到位），再并行扫描 9222-9232
    if sonda_cdp(cfg) {
        return Some(cfg);
    }
    let portas: Vec<u16> = (9222u16..=9232).filter(|p| *p != cfg).collect();
    let (tx, rx) = std::sync::mpsc::channel::<u16>();
    let achou = std::thread::scope(|scope| {
        for p in portas {
            let tx = tx.clone();
            scope.spawn(move || {
                if sonda_cdp(p) {
                    let _ = tx.send(p);
                }
            });
        }
        drop(tx);
        rx.recv().ok()
    });
    achou
}

fn exe_navegador() -> Option<PathBuf> {
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_default();
    let pf = std::env::var("ProgramFiles").unwrap_or_default();
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let candidatos = [
        format!("{pf86}\\Microsoft\\Edge\\Application\\msedge.exe"),
        format!("{pf}\\Microsoft\\Edge\\Application\\msedge.exe"),
        format!("{pf}\\Google\\Chrome\\Application\\chrome.exe"),
        format!("{pf86}\\Google\\Chrome\\Application\\chrome.exe"),
        format!("{local}\\Google\\Chrome\\Application\\chrome.exe"),
    ];
    candidatos.into_iter().map(PathBuf::from).find(|p| p.exists())
}

fn iniciar_navegador(url: Option<&str>) -> Result<u16, String> {
    let exe = exe_navegador().ok_or("no Microsoft Edge or Google Chrome found")?;
    let perfil = pasta_perfil();
    let _ = std::fs::create_dir_all(&perfil);
    let porta = porta_configurada();
    let mut cmd = Command::new(&exe);
    if std::env::var("NOVA_CDP_TEST_PORT").is_ok() {
        cmd.arg("--headless=new");
    }
    cmd.arg(format!("--remote-debugging-port={porta}"))
        .arg("--remote-allow-origins=*")
        .arg(format!("--user-data-dir={}", perfil.to_string_lossy()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-sync")
        .arg("--disable-features=Translate,msEdgeSyncPromo,msEdgeOnRamp")
        .arg(url.filter(|u| !u.trim().is_empty()).unwrap_or("about:blank"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn().map_err(|e| format!("could not start {}: {e}", exe.display()))?;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(12) {
        if sonda_cdp(porta) {
            std::thread::sleep(Duration::from_millis(350));
            porta_cache_def(Some(porta));
            return Ok(porta);
        }
        std::thread::sleep(Duration::from_millis(180));
    }
    Err(format!("browser started but CDP port {porta} did not answer within 12s"))
}

fn garantir(permitir_abrir: bool) -> Result<(u16, Vec<Alvo>), String> {
    if !habilitado() {
        return Err("ERROR: browser CDP integration is disabled in Settings > Siri & Jarvis > 浏览器与扩展".into());
    }
    let porta = match achar_porta() {
        Some(p) => p,
        None => {
            if permitir_abrir {
                iniciar_navegador(None)?
            } else {
                return Err(format!(
                    "ERROR: no Chromium browser with a CDP debugging port is running (scanned {}–{}). Call browser_act action=open url=\"https://...\" to launch Nova's dedicated Edge/Chrome profile with CDP enabled.",
                    porta_configurada(),
                    (porta_configurada() as u32 + 10).min(9232)
                ));
            }
        }
    };
    let mut a = alvos(porta)?;
    if a.is_empty() {
        let _ = http_ok(porta, "PUT", "/json/new?about:blank");
        std::thread::sleep(Duration::from_millis(350));
        a = alvos(porta)?;
    }
    if a.is_empty() {
        return Err("ERROR: browser is running but has no inspectable page tabs".into());
    }
    Ok((porta, a))
}

fn pagina_atual_slot() -> &'static Mutex<String> {
    static P: OnceLock<Mutex<String>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(String::new()))
}
fn pagina_atual_def(id: &str) {
    if let Ok(mut g) = pagina_atual_slot().lock() {
        *g = id.to_string();
    }
}
fn pagina_atual() -> String {
    pagina_atual_slot().lock().map(|g| g.clone()).unwrap_or_default()
}

fn escolher<'a>(alvos: &'a [Alvo], v: &Value) -> &'a Alvo {
    let pedido = v.get("page").or_else(|| v.get("target")).or_else(|| v.get("tab")).and_then(|x| x.as_str()).unwrap_or("").trim();
    if !pedido.is_empty() {
        let low = pedido.to_lowercase();
        if let Some(a) = alvos.iter().find(|a| a.id == pedido) {
            return a;
        }
        if let Some(a) = alvos.iter().find(|a| a.titulo.to_lowercase().contains(&low) || a.url.to_lowercase().contains(&low)) {
            return a;
        }
    }
    // 没指定页面时优先回到最近一次操作的页面（避免浏览器自带同步/欢迎页抢走默认目标）
    let atual = pagina_atual();
    if !atual.is_empty() {
        if let Some(a) = alvos.iter().find(|a| a.id == atual) {
            return a;
        }
    }
    alvos
        .iter()
        .find(|a| !a.url.starts_with("edge://sync") && !a.url.starts_with("chrome://"))
        .unwrap_or(&alvos[0])
}

// ---------------- DOM snapshot cache ------------
#[derive(Clone)]
struct ElemDom {
    id: String,
    tag: String,
    role: String,
    label: String,
    selector: String,
    href: String,
    /// 输入框/下拉框/可编辑区域的当前值（勾选框是 [checked]/[unchecked]）
    valor: String,
    /// disabled / readOnly / aria-disabled
    off: bool,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

struct CacheDom {
    page_id: String,
    itens: Vec<ElemDom>,
}
fn cache_slot() -> &'static Mutex<Option<CacheDom>> {
    static M: OnceLock<Mutex<Option<CacheDom>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(None))
}
fn cache_guardar(page_id: &str, itens: Vec<ElemDom>) {
    if let Ok(mut g) = cache_slot().lock() {
        *g = Some(CacheDom { page_id: page_id.to_string(), itens });
    }
}
fn cache_por_id(id: &str) -> Option<ElemDom> {
    let g = cache_slot().lock().ok()?;
    let c = g.as_ref()?;
    let alvo = id.trim().trim_start_matches('b').trim_start_matches('#');
    c.itens.iter().find(|e| e.id == id.trim() || e.id.trim_start_matches('b') == alvo).cloned()
}
fn cache_por_texto(t: &str) -> Option<ElemDom> {
    let low = t.trim().to_lowercase();
    if low.is_empty() {
        return None;
    }
    let g = cache_slot().lock().ok()?;
    let c = g.as_ref()?;
    c.itens
        .iter()
        .find(|e| e.label.to_lowercase() == low)
        .or_else(|| c.itens.iter().find(|e| !e.label.is_empty() && e.label.to_lowercase().contains(&low)))
        .cloned()
}

const JS_SNAPSHOT: &str = r##"(() => {
  const vis = el => {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    const st = getComputedStyle(el);
    if (st.visibility === 'hidden' || st.display === 'none' || st.opacity === '0') return false;
    if (r.bottom < 0 || r.top > innerHeight + 3000) return false;
    return true;
  };
  const esc = s => String(s).replace(/\\/g, '\\\\').replace(/"/g, '\\"');
  const sel = el => {
    try {
      if (el.id) return '#' + CSS.escape(el.id);
    } catch (e) {}
    for (const a of ['data-testid', 'data-test', 'name', 'aria-label', 'placeholder']) {
      const v = el.getAttribute(a);
      if (v) {
        const s = '[' + a + '="' + esc(v) + '"]';
        try { if (document.querySelectorAll(s).length === 1) return s; } catch (e) {}
      }
    }
    let parts = [];
    let n = el;
    while (n && n.nodeType === 1 && n !== document.documentElement && parts.length < 6) {
      let seg = n.tagName.toLowerCase();
      if (n.id) { parts.unshift('#' + CSS.escape(n.id)); break; }
      const p = n.parentElement;
      if (p) {
        const sibs = Array.from(p.children).filter(x => x.tagName === n.tagName);
        if (sibs.length > 1) seg += ':nth-of-type(' + (sibs.indexOf(n) + 1) + ')';
      }
      parts.unshift(seg);
      n = p;
    }
    return parts.join(' > ');
  };
  const etiqueta = el => {
    let t = (el.getAttribute('aria-label') || '').trim();
    if (!t) {
      const lb = el.getAttribute('aria-labelledby');
      if (lb) t = lb.split(/\s+/).map(id => { const n = document.getElementById(id); return n ? (n.innerText || '') : ''; }).join(' ').trim();
    }
    if (!t) {
      const lab = el.closest('label');
      if (lab) t = (lab.innerText || '').trim();
    }
    if (!t && el.id) {
      try { const l = document.querySelector('label[for="' + CSS.escape(el.id) + '"]'); if (l) t = (l.innerText || '').trim(); } catch (e) {}
    }
    if (!t) t = (el.getAttribute('placeholder') || el.getAttribute('title') || '').trim();
    if (!t) t = (el.innerText || el.value || '').trim();
    if (!t) t = (el.getAttribute('name') || el.getAttribute('alt') || '').trim();
    if (!t) {
      let p = el.parentElement;
      for (let d = 0; p && d < 3; d++, p = p.parentElement) {
        if (p.querySelectorAll('input,select,textarea,a,button').length > 4) break;
        const tx = (p.innerText || '').replace(/\s+/g, ' ').trim();
        if (tx && tx.length <= 40) { t = tx; break; }
      }
    }
    return String(t).replace(/\s+/g, ' ').slice(0, 100);
  };
  const els = [];
  const nodes = document.querySelectorAll('a,button,input,textarea,select,summary,[role=button],[role=link],[role=textbox],[role=checkbox],[role=radio],[role=menuitem],[role=tab],[role=combobox],[role=searchbox],[role=option],[role=switch],[contenteditable=""],[contenteditable="true"],[onclick]');
  for (const el of nodes) {
    if (els.length >= 120) break;
    if (!vis(el)) continue;
    const r = el.getBoundingClientRect();
    const tag = el.tagName.toLowerCase();
    const role = el.getAttribute('role') || tag;
    let label = etiqueta(el);
    if ((tag === 'input') && !label) label = el.getAttribute('type') || '';
    const href = (el.getAttribute('href') || '').slice(0, 160);
    // 当前值（输入框/下拉框/可编辑区域）与不可用状态：填表时用来断言真的填进去了
    let val = '';
    try {
      if (el.type === 'checkbox' || el.type === 'radio') val = (el.checked ? '[checked]' : '[unchecked]');
      else if (el.isContentEditable) val = String(el.innerText || '');
      else if ('value' in el) val = String(el.value || '');
    } catch (e) {}
    val = val.replace(/\s+/g, ' ').trim().slice(0, 60);
    const off = !!(el.disabled || el.readOnly || el.getAttribute('aria-disabled') === 'true');
    els.push({
      tag, role, label, href, val, off,
      x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height),
      sel: sel(el)
    });
  }
  const txt = (document.body ? document.body.innerText : '').replace(/\s+/g, ' ').trim().slice(0, 4000);
  return JSON.stringify({url: location.href, title: document.title, text: txt, elements: els});
})()"##;

fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn elemento_por_js(sel: &str) -> String {
    format!(
        r#"(async () => {{
  let el = null;
  try {{ el = document.querySelector({sel}); }} catch (e) {{}}
  if (!el) return JSON.stringify({{ok:false, error:"element not found"}});
  try {{ el.scrollIntoView({{block:'center', inline:'center'}}); }} catch (e) {{}}
  await new Promise(r => setTimeout(r, 120));
  const r = el.getBoundingClientRect();
  const txt = (el.innerText || el.value || el.getAttribute('aria-label') || el.getAttribute('placeholder') || '').trim().replace(/\s+/g, ' ').slice(0, 100);
  return JSON.stringify({{ok:true, x: r.left + r.width/2, y: r.top + r.height/2, w: r.width, h: r.height, tag: el.tagName, text: txt}});
}})()"#,
        sel = js_str(sel)
    )
}

fn js_por_texto(texto: &str) -> String {
    format!(
        r#"(() => {{
  const want = {t}.trim().toLowerCase();
  const norm = s => String(s || '').replace(/\s+/g, ' ').trim().toLowerCase();
  const nome = el => {{
    let t = (el.getAttribute('aria-label') || '').trim();
    if (!t) {{
      const lb = el.getAttribute('aria-labelledby');
      if (lb) t = lb.split(/\s+/).map(id => {{ const n = document.getElementById(id); return n ? (n.innerText || '') : ''; }}).join(' ').trim();
    }}
    if (!t) {{
      const lab = el.closest('label');
      if (lab) t = (lab.innerText || '').trim();
    }}
    if (!t && el.id) {{
      try {{ const l = document.querySelector('label[for="' + CSS.escape(el.id) + '"]'); if (l) t = (l.innerText || '').trim(); }} catch (e) {{}}
    }}
    if (!t) t = (el.getAttribute('placeholder') || el.getAttribute('title') || '').trim();
    if (!t) t = (el.innerText || el.value || '').trim();
    if (!t) t = (el.getAttribute('name') || el.getAttribute('alt') || '').trim();
    return norm(t);
  }};
  const nodes = document.querySelectorAll('a,button,input,textarea,select,summary,[role=button],[role=link],[role=menuitem],[role=tab],[role=option],[role=checkbox],[role=radio],[role=combobox],[role=searchbox],[onclick],[contenteditable=""],[contenteditable="true"]');
  let best = null, bestScore = 0, bestLen = 1e9;
  for (const el of nodes) {{
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    const st = getComputedStyle(el);
    if (st.visibility === 'hidden' || st.display === 'none' || st.opacity === '0') continue;
    const lab = nome(el);
    if (!lab) continue;
    let score = 0;
    if (lab === want) score = 3;
    else if (want.length >= 2 && lab.includes(want)) score = lab.startsWith(want) ? 2 : 1;
    else if (want.length >= 2 && norm(el.getAttribute('name')).includes(want)) score = 1;
    if (score > 0 && (score > bestScore || (score === bestScore && lab.length < bestLen))) {{
      best = el; bestScore = score; bestLen = lab.length;
    }}
  }}
  // 标签过长（命中导航/列表容器的整段文字）视为不可靠，交给上层提示重新读取 DOM
  if (!best || bestLen > Math.max(80, want.length * 6)) return '';
  document.querySelectorAll('[data-nova-hit]').forEach(e => e.removeAttribute('data-nova-hit'));
  best.setAttribute('data-nova-hit', '1');
  return '1';
}})()"#,
        t = js_str(texto)
    )
}

fn dom_de_snap(snap: &Value) -> Vec<ElemDom> {
    let mut itens = Vec::new();
    if let Some(Value::Array(arr)) = snap.get("elements") {
        for (i, e) in arr.iter().enumerate().take(120) {
            let id = format!("b{}", i + 1);
            let tag = e.get("tag").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let role = e.get("role").and_then(|x| x.as_str()).unwrap_or(&tag).to_string();
            let label = e.get("label").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let href = e.get("href").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let sel = e.get("sel").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let valor = e.get("val").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let off = e.get("off").and_then(|x| x.as_bool()).unwrap_or(false);
            let x = e.get("x").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let y = e.get("y").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let w = e.get("w").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let h = e.get("h").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            itens.push(ElemDom { id, tag, role, label, selector: sel, href, valor, off, x, y, w, h });
        }
    }
    itens
}

/// 重新抓取当前页 DOM 并刷新 b1..bN 缓存；用于 target_id 过期或模型直接按编号操作时自动补齐
fn atualizar_cache(cdp: &mut Cdp) -> Result<usize, String> {
    let snap = cdp.eval_json(JS_SNAPSHOT)?;
    let itens = dom_de_snap(&snap);
    let n = itens.len();
    cache_guardar(&pagina_atual(), itens);
    Ok(n)
}

fn resolver_alvo(cdp: &mut Cdp, v: &Value) -> Result<(String, String), String> {
    // returns (selector, human label)
    if let Some(id) = v.get("target_id").or_else(|| v.get("element_id")).or_else(|| v.get("id")).or_else(|| v.get("ref")) {
        let txt = id.as_str().map(|s| s.to_string()).unwrap_or_else(|| format!("b{}", id.as_u64().unwrap_or(0)));
        if let Some(e) = cache_por_id(&txt) {
            return Ok((e.selector, e.label));
        }
        // 没读过 DOM（或页面翻页后缓存过期）：自动重新读取一次，再按 bN 定位
        let n = atualizar_cache(cdp)?;
        if let Some(e) = cache_por_id(&txt) {
            return Ok((e.selector, e.label));
        }
        let exemplos: Vec<String> = (1..=n.min(8)).map(|i| format!("b{i}")).collect();
        return Err(format!(
            "unknown target_id {txt}: DOM refreshed ({n} interactive elements{}). Call browser_read to inspect and use an existing target_id",
            if exemplos.is_empty() { String::new() } else { format!(": {}", exemplos.join(",")) }
        ));
    }
    if let Some(sel) = v.get("selector").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()) {
        return Ok((sel.trim().to_string(), sel.trim().chars().take(60).collect()));
    }
    if let Some(txt) = v.get("target").or_else(|| v.get("label")).or_else(|| v.get("text")).and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()) {
        if let Some(e) = cache_por_texto(txt) {
            return Ok((e.selector, e.label));
        }
        if cdp.eval(&js_por_texto(txt))?.as_str() == Some("1") {
            return Ok(("[data-nova-hit=\"1\"]".to_string(), txt.to_string()));
        }
        // 缓存可能是旧页面：刷新一次 DOM 再按可访问名称/文本匹配
        let _ = atualizar_cache(cdp);
        if let Some(e) = cache_por_texto(txt) {
            return Ok((e.selector, e.label));
        }
        if cdp.eval(&js_por_texto(txt))?.as_str() == Some("1") {
            return Ok(("[data-nova-hit=\"1\"]".to_string(), txt.to_string()));
        }
        let n = cache_slot().lock().ok().and_then(|g| g.as_ref().map(|c| c.itens.len())).unwrap_or(0);
        return Err(format!("no DOM element matching \"{txt}\" among {n} interactive elements (b1..b{n}); call browser_read to see the exact labels and use target_id=bN"));
    }
    Err("missing target: provide target_id (e.g. \"b3\" from browser_read), selector (e.g. \"#search\"), or target (visible button/link text)".into())
}

fn limpar_hit(cdp: &mut Cdp) {
    let _ = cdp.eval("document.querySelectorAll('[data-nova-hit]').forEach(e=>e.removeAttribute('data-nova-hit')); 'ok'");
}

fn acao_clique(cdp: &mut Cdp, v: &Value) -> Result<String, String> {
    let (sel, rotulo) = resolver_alvo(cdp, v)?;
    // 如果是文本命中，把 data-nova-hit 转成真正选择器
    let sel2 = if sel == "[data-nova-hit=\"1\"]" { sel.clone() } else { sel };
    let antes = pagina_assinatura(cdp).unwrap_or_default();
    let r = cdp.eval_json(&elemento_por_js(&sel2))?;
    if r.get("ok").and_then(|x| x.as_bool()) != Some(true) {
        limpar_hit(cdp);
        return Err(format!("element {} not found in page", sel2));
    }
    let x = r.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let y = r.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let texto = r.get("text").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let _ = cdp.chamar(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseMoved","x": x, "y": y}),
    );
    let _ = cdp.chamar(
        "Input.dispatchMouseEvent",
        json!({"type":"mousePressed","x": x, "y": y, "button":"left","buttons":1,"clickCount":1}),
    );
    let _ = cdp.chamar(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseReleased","x": x, "y": y, "button":"left","buttons":0,"clickCount":1}),
    );
    limpar_hit(cdp);
    std::thread::sleep(Duration::from_millis(260));
    // 点击后回读页面状态：URL/标题/可交互元素签名有变化才算“真的点动了”，没有变化就提示换策略
    let depois = pagina_assinatura(cdp).unwrap_or_default();
    let mudou = antes != depois;
    let base = format!("clicked [{rotulo}] at {x:.0},{y:.0} (tag={})", r.get("tag").and_then(|x| x.as_str()).unwrap_or("?"));
    let mut out = if texto.is_empty() { base } else { format!("{base} \"{texto}\"") };
    if mudou {
        out.push_str(" | page_changed=yes");
    } else {
        out.push_str(" | page_changed=no (nothing visible changed: if a dialog or navigation was expected, wait a moment and call browser_read; otherwise try another target)");
    }
    Ok(out)
}

/// 页面状态的紧凑签名（URL + 标题 + 可交互元素数量与文字长度和）：点击/输入后用来断言页面真的变了
fn pagina_assinatura(cdp: &mut Cdp) -> Result<String, String> {
    const JS: &str = r#"(() => {
  const nodes = document.querySelectorAll('a,button,input,textarea,select,[role=button],[role=checkbox],[role=radio],[role=tab]');
  let sig = nodes.length;
  for (const el of nodes) { sig += (el.innerText || '').length + String(el.value || '').length; }
  return JSON.stringify({url: location.href, title: document.title, count: nodes.length, sig});
})()"#;
    let r = cdp.eval_json(JS)?;
    Ok(format!(
        "{}|{}|{}|{}",
        r.get("url").and_then(|x| x.as_str()).unwrap_or(""),
        r.get("title").and_then(|x| x.as_str()).unwrap_or(""),
        r.get("count").and_then(|x| x.as_u64()).unwrap_or(0),
        r.get("sig").and_then(|x| x.as_u64()).unwrap_or(0)
    ))
}

/// 读回某个字段的当前值（输入/选择之后断言用）
fn ler_valor_campo(cdp: &mut Cdp, sel: &str) -> Option<String> {
    let js = format!(
        r#"(() => {{
  try {{
    const el = document.querySelector({sel});
    if (!el) return JSON.stringify({{ok:false}});
    const v = el.isContentEditable ? String(el.innerText || '') : ('value' in el ? String(el.value || '') : '');
    return JSON.stringify({{ok:true, v}});
  }} catch (e) {{ return JSON.stringify({{ok:false}}); }}
}})()"#,
        sel = js_str(sel)
    );
    let r = cdp.eval_json(&js).ok()?;
    if r.get("ok").and_then(|x| x.as_bool()) != Some(true) {
        return None;
    }
    Some(r.get("v").and_then(|x| x.as_str()).unwrap_or("").to_string())
}

fn acao_digitar(cdp: &mut Cdp, v: &Value) -> Result<String, String> {
    let texto = v.get("value").or_else(|| v.get("content")).or_else(|| v.get("text")).and_then(|x| x.as_str()).unwrap_or("");
    // 目标字段：target_id/selector/target；若没给字段目标，自动找当前焦点元素
    let sel = if v.get("target_id").is_some() || v.get("selector").is_some() || v.get("target").is_some() {
        Some(resolver_alvo(cdp, v)?.0)
    } else {
        None
    };
    if let Some(sel) = sel.as_ref() {
        let limpar = format!(
            r#"(() => {{
  let el = null; try {{ el = document.querySelector({sel}); }} catch (e) {{}}
  if (!el) return 'missing';
  try {{ el.scrollIntoView({{block:'center'}}); el.focus(); }} catch (e) {{}}
  try {{
    if (el.isContentEditable) {{ el.textContent = ''; }}
    else if ('value' in el) {{
      const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
      if (setter) setter.call(el, ''); else el.value = '';
      el.dispatchEvent(new Event('input', {{bubbles:true}}));
    }}
  }} catch (e) {{}}
  return 'ok';
}})()"#,
            sel = js_str(sel)
        );
        let r = cdp.eval(&limpar)?;
        if r.as_str() == Some("missing") {
            return Err(format!("input field {sel} not found (use target_id from browser_read)"));
        }
    }
    cdp.chamar("Input.insertText", json!({"text": texto}))?;
    if let Some(sel) = sel.as_ref() {
        let ev = format!(
            r#"(() => {{ try {{ const el=document.querySelector({sel}); if (el) {{ el.dispatchEvent(new Event('input',{{bubbles:true}})); el.dispatchEvent(new Event('change',{{bubbles:true}})); }} }} catch(e) {{}} return 'ok'; }})()"#,
            sel = js_str(sel)
        );
        let _ = cdp.eval(&ev);
    }
    std::thread::sleep(Duration::from_millis(140));
    // 断言：读回字段值，确认真的填进去了（有些站点会格式化/限制输入、或字段是只读的）
    let mut verif = String::new();
    if let Some(sel) = sel.as_ref() {
        if let Some(cur) = ler_valor_campo(cdp, sel) {
            let ok = if texto.is_empty() { cur.is_empty() } else { cur.contains(texto) || cur.contains(texto.trim()) };
            if ok {
                verif = format!(" | verify=ok value=\"{}\"", cur.chars().take(60).collect::<String>());
            } else {
                verif = format!(
                    " | verify=mismatch expected=\"{}\" got=\"{}\" (the field may be read-only, formatted by the page, or a masked input; do not retype blindly — re-read with browser_read and check the field)",
                    texto.chars().take(60).collect::<String>(),
                    cur.chars().take(60).collect::<String>()
                );
            }
        }
    }
    let mut res = format!(
        "typed {} characters{}{verif}",
        texto.chars().count(),
        if sel.is_some() { "" } else { " into focused element" }
    );
    // submit:true：输完直接回车（搜索框/登录表单常用），省掉一次单独的 press 调用
    if v.get("submit").and_then(|x| x.as_bool()).unwrap_or(false) {
        match acao_tecla(cdp, &json!({"key":"Enter"})) {
            Ok(_) => res.push_str(" | submitted (Enter)"),
            Err(e) => res.push_str(&format!(" | could not press Enter: {e}")),
        }
    }
    Ok(res)
}

/// 一次性填多个字段（表单）：{fields:[{target_id|selector|target, value}], submit:true}
/// 每个字段都走“聚焦→清空→输入→回读”，逐个汇报，出错就停在这一格并说明原因
fn acao_preencher(cdp: &mut Cdp, v: &Value) -> Result<String, String> {
    let campos = v.get("fields").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    if campos.is_empty() {
        return Err("fill_form needs fields:[{\"target_id\":\"b2\",\"value\":\"金华\"}, ...] (submit:true to press Enter at the end)".into());
    }
    let mut out = String::new();
    let mut preenchidos = 0usize;
    for (i, c) in campos.iter().enumerate() {
        let valor = c.get("value").or_else(|| c.get("text")).and_then(|x| x.as_str()).unwrap_or("");
        let mut alvo = serde_json::Map::new();
        for k in ["target_id", "selector", "target"] {
            if let Some(x) = c.get(k) {
                alvo.insert(k.to_string(), x.clone());
            }
        }
        if alvo.is_empty() {
            out.push_str(&format!("field {}: ERROR: needs target_id/selector/target\n", i + 1));
            break;
        }
        alvo.insert("value".into(), json!(valor));
        match acao_digitar(cdp, &Value::Object(alvo)) {
            Ok(t) => {
                preenchidos += 1;
                out.push_str(&format!("field {}: {t}\n", i + 1));
                if t.contains("verify=mismatch") {
                    out.push_str("(stopped at this field: the page did not accept the text; re-read the page before continuing)\n");
                    break;
                }
            }
            Err(e) => {
                out.push_str(&format!("field {}: ERROR: {e}\n", i + 1));
                out.push_str("(stopped: fix this field's target with browser_read before filling the rest)\n");
                break;
            }
        }
    }
    let mut resumo = format!("filled {preenchidos}/{} fields\n{out}", campos.len());
    if v.get("submit").and_then(|x| x.as_bool()).unwrap_or(false) {
        match acao_tecla(cdp, &json!({"key":"Enter"})) {
            Ok(_) => resumo.push_str("submitted (Enter pressed) | verify=submitted\n"),
            Err(e) => resumo.push_str(&format!("could not press Enter: {e}\n")),
        }
    }
    Ok(resumo)
}

fn acao_tecla(cdp: &mut Cdp, v: &Value) -> Result<String, String> {
    let k = v.get("key").or_else(|| v.get("keys")).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    if k.is_empty() {
        return Err("press needs key (Enter, Tab, Escape, ArrowDown...)".into());
    }
    let (key, code, vk): (&str, &str, i64) = match k.to_lowercase().as_str() {
        "enter" | "return" => ("Enter", "Enter", 13),
        "tab" => ("Tab", "Tab", 9),
        "escape" | "esc" => ("Escape", "Escape", 27),
        "backspace" => ("Backspace", "Backspace", 8),
        "delete" => ("Delete", "Delete", 46),
        "space" | " " => (" ", "Space", 32),
        "arrowdown" | "down" => ("ArrowDown", "ArrowDown", 40),
        "arrowup" | "up" => ("ArrowUp", "ArrowUp", 38),
        "arrowleft" | "left" => ("ArrowLeft", "ArrowLeft", 37),
        "arrowright" | "right" => ("ArrowRight", "ArrowRight", 39),
        "pagedown" | "pgdn" => ("PageDown", "PageDown", 34),
        "pageup" | "pgup" => ("PageUp", "PageUp", 33),
        "home" => ("Home", "Home", 36),
        "end" => ("End", "End", 35),
        _ => return Err(format!("unsupported key {k}; use Enter/Tab/Escape/Backspace/Delete/Arrow*/Page*/Home/End")),
    };
    cdp.chamar("Input.dispatchKeyEvent", json!({"type":"keyDown","key":key,"code":code,"windowsVirtualKeyCode":vk,"nativeVirtualKeyCode":vk}))?;
    cdp.chamar("Input.dispatchKeyEvent", json!({"type":"keyUp","key":key,"code":code,"windowsVirtualKeyCode":vk,"nativeVirtualKeyCode":vk}))?;
    std::thread::sleep(Duration::from_millis(180));
    Ok(format!("pressed {key}"))
}

fn acao_sel(cdp: &mut Cdp, v: &Value) -> Result<String, String> {
    let (sel, _) = resolver_alvo(cdp, v)?;
    let valor = v.get("value").or_else(|| v.get("option")).or_else(|| v.get("text")).and_then(|x| x.as_str()).unwrap_or("");
    let js = format!(
        r#"(() => {{
  try {{
    const el = document.querySelector({sel});
    if (!el) return 'missing';
    const key = {val};
    let ok = false;
    for (const o of Array.from(el.options || [])) {{
      if (o.value === key || o.textContent.trim() === key || o.textContent.trim().toLowerCase() === key.toLowerCase()) {{ el.value = o.value; ok = true; break; }}
    }}
    el.dispatchEvent(new Event('input', {{bubbles:true}}));
    el.dispatchEvent(new Event('change', {{bubbles:true}}));
    return ok ? 'ok' : 'option-missing';
  }} catch (e) {{ return 'error:' + e; }}
}})()"#,
        sel = js_str(&sel),
        val = js_str(valor)
    );
    let r = cdp.eval(&js)?;
    match r.as_str() {
        Some("ok") => {
            // 断言：读回下拉框当前值，确认选中的确实是这一项
            let atual = ler_valor_campo(cdp, &sel).unwrap_or_default();
            if atual == valor || atual.to_lowercase() == valor.to_lowercase() {
                Ok(format!("selected \"{valor}\" | verify=ok"))
            } else {
                Ok(format!("selected \"{valor}\" | verify=partial current=\"{atual}\" (the page may map labels to internal values)") )
            }
        }
        Some("missing") => Err(format!("select element {sel} not found")),
        Some("option-missing") => Err(format!("option \"{valor}\" not found in select; call browser_read to see the select's current value")),
        other => Err(format!("select failed: {other:?}")),
    }
}

fn pagina_abrir(porta: u16, url: &str) -> Result<String, String> {
    let body = http_ok(porta, "PUT", &format!("/json/new?{}", url_encode(url)))?;
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
    std::thread::sleep(Duration::from_millis(420));
    Ok(id)
}

fn os_alvos_texto(alvos: &[Alvo]) -> String {
    let mut s = String::new();
    for (i, a) in alvos.iter().enumerate().take(15) {
        s.push_str(&format!("[{}] id={} title=\"{}\" url={}\n", i, a.id, a.titulo.chars().take(80).collect::<String>(), a.url.chars().take(160).collect::<String>()));
    }
    s
}

fn ferramenta_estado(_args: &str) -> String {
    if !habilitado() {
        return "ERROR: browser CDP integration is disabled in Settings > Siri & Jarvis > 浏览器与扩展".into();
    }
    match achar_porta() {
        None => format!(
            "browser_cdp=not_running (no Chromium debugging port found; scanned {}-9232)\nNova dedicated profile: {}\nUse browser_act action=open url=\"https://...\" to launch Edge/Chrome with CDP enabled (or start Edge/Chrome yourself with --remote-debugging-port=9222).",
            porta_configurada(),
            pasta_perfil().to_string_lossy()
        ),
        Some(p) => {
            let versao = http_ok(p, "GET", "/json/version").unwrap_or_default();
            let vv: Value = serde_json::from_str(&versao).unwrap_or(Value::Null);
            let browser = vv.get("Browser").and_then(|x| x.as_str()).unwrap_or("Chromium");
            let alvos = alvos(p).unwrap_or_default();
            format!("browser_cdp=connected port={p} browser=\"{browser}\"\n{}\npages({}):\n{}", layout_browser_note(), alvos.len(), os_alvos_texto(&alvos))
        }
    }
}

fn layout_browser_note() -> String {
    format!("CDP endpoint=http://127.0.0.1:{} (Nova profile: {})", achar_porta().unwrap_or(porta_configurada()), pasta_perfil().to_string_lossy())
}

/// 无障碍树（CDP Accessibility 域）：给只看得到可访问名称的控件（自定义组件、图标按钮、表单）补上名字，
/// 并把它们和 b1..bN 编号对应起来，便于 browser_act target_id 直接操作。
fn elementos_ax(cdp: &mut Cdp) -> Result<Vec<ElemDom>, String> {
    let _ = cdp.chamar("Accessibility.enable", json!({}));
    let arvore = cdp.chamar("Accessibility.getFullAXTree", json!({}))?;
    let Some(nodes) = arvore.get("nodes").and_then(|x| x.as_array()) else {
        return Err("Accessibility.getFullAXTree returned no nodes".into());
    };
    const PAIS: [&str; 15] = [
        "button", "link", "textbox", "combobox", "checkbox", "radio", "tab", "menuitem", "searchbox", "option", "switch", "slider", "spinbutton", "listbox", "menubar",
    ];
    let mut escolhidos: Vec<(i64, String, String)> = Vec::new();
    for n in nodes {
        if n.get("ignored").and_then(|x| x.as_bool()).unwrap_or(false) {
            continue;
        }
        let role = n.get("role").and_then(|r| r.get("value")).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let nome = n.get("name").and_then(|r| r.get("value")).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if !PAIS.contains(&role.as_str()) || nome.is_empty() {
            continue;
        }
        let Some(backend) = n.get("backendDOMNodeId").and_then(|x| x.as_i64()) else { continue };
        escolhidos.push((backend, role, nome.chars().take(100).collect()));
        if escolhidos.len() >= 80 {
            break;
        }
    }
    if escolhidos.is_empty() {
        return Ok(Vec::new());
    }
    // 先清掉上次的标记，再把本轮的节点逐个打上 data-nova-ax="序号"
    let _ = cdp.eval("document.querySelectorAll('[data-nova-ax]').forEach(e=>e.removeAttribute('data-nova-ax')); 'ok'");
    let _ = cdp.chamar("DOM.enable", json!({}));
    // pushNodesByBackendIdsToFrontend 需要先取一次文档根（否则服务端回 "Document needs to be requested first"）
    let _ = cdp.chamar("DOM.getDocument", json!({"depth": 0}));
    let ids: Vec<i64> = escolhidos.iter().map(|(b, _, _)| *b).collect();
    let pushed = cdp.chamar("DOM.pushNodesByBackendIdsToFrontend", json!({"backendNodeIds": ids}))?;
    let node_ids = pushed.get("nodeIds").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    for (i, nid) in node_ids.iter().enumerate() {
        if let Some(nid) = nid.as_i64() {
            let _ = cdp.chamar("DOM.setAttributeValue", json!({"nodeId": nid, "name": "data-nova-ax", "value": i.to_string()}));
        }
    }
    // 收集几何信息与选择器（选择器统一用标记本身，最稳）
    let js = r#"(() => {
  const out = [];
  document.querySelectorAll('[data-nova-ax]').forEach(el => {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return;
    const i = parseInt(el.getAttribute('data-nova-ax'), 10);
    let val = '';
    try {
      if (el.type === 'checkbox' || el.type === 'radio') val = el.checked ? '[checked]' : '[unchecked]';
      else if (el.isContentEditable) val = String(el.innerText || '');
      else if ('value' in el) val = String(el.value || '');
    } catch (e) {}
    out.push({i, tag: el.tagName.toLowerCase(), val: val.replace(/\s+/g, ' ').trim().slice(0, 60),
              off: !!(el.disabled || el.readOnly), x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height)});
  });
  return JSON.stringify(out);
})()"#;
    let geo = cdp.eval_json(js)?;
    let Some(arr) = geo.as_array() else { return Ok(Vec::new()) };
    // 按 AX 顺序编号，保证 b1..bN 与无障碍树里读到的顺序一致
    let mut por_indice: std::collections::HashMap<i64, &Value> = std::collections::HashMap::new();
    for g in arr {
        if let Some(i) = g.get("i").and_then(|x| x.as_i64()) {
            por_indice.insert(i, g);
        }
    }
    let mut itens = Vec::new();
    for (i, (_, role, nome)) in escolhidos.iter().enumerate() {
        let Some(g) = por_indice.get(&(i as i64)) else { continue };
        let id = format!("b{}", itens.len() + 1);
        itens.push(ElemDom {
            id,
            tag: g.get("tag").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            role: role.clone(),
            label: nome.clone(),
            selector: format!("[data-nova-ax=\"{i}\"]"),
            href: String::new(),
            valor: g.get("val").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            off: g.get("off").and_then(|x| x.as_bool()).unwrap_or(false),
            x: g.get("x").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
            y: g.get("y").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
            w: g.get("w").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
            h: g.get("h").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
        });
        if itens.len() >= 80 {
            break;
        }
    }
    Ok(itens)
}

fn ferramenta_ler(args: &str) -> String {
    let v: Value = serde_json::from_str(args).unwrap_or(Value::Null);
    let (porta, alvos) = match garantir(false) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let alvo = escolher(&alvos, &v).clone();
    pagina_atual_def(&alvo.id);
    let mut cdp = match Cdp::abrir(&alvo.ws) {
        Ok(c) => c,
        Err(e) => return format!("ERROR: cannot attach to browser page: {e}"),
    };
    // ax=true：用无障碍树（可访问名称）列控件，自定义组件/图标按钮/表单比 innerText 更准；失败则回退 DOM 快照
    let mut ax_erro: Option<String> = None;
    if v.get("ax").and_then(|x| x.as_bool()).unwrap_or(false) {
        match elementos_ax(&mut cdp) {
            Ok(itens) if !itens.is_empty() => {
                let mut out = format!(
                    "browser page (accessibility): id={} title=\"{}\" url={} port={}\n",
                    alvo.id,
                    alvo.titulo.chars().take(100).collect::<String>(),
                    alvo.url.chars().take(200).collect::<String>(),
                    porta
                );
                out.push_str(&format!(
                    "AX interactive elements ({} found, roles/names from CDP Accessibility; use browser_act target_id=bN):\n",
                    itens.len()
                ));
                for e in &itens {
                    out.push_str(&format!(
                        "{} [{}] \"{}\"{}{} rect={},{} {}x{} selector={}\n",
                        e.id,
                        e.role,
                        e.label.chars().take(80).collect::<String>().replace('\n', " "),
                        if e.valor.is_empty() { String::new() } else { format!(" value=\"{}\"", e.valor.chars().take(60).collect::<String>()) },
                        if e.off { " [disabled]" } else { "" },
                        e.x,
                        e.y,
                        e.w,
                        e.h,
                        e.selector
                    ));
                }
                cache_guardar(&alvo.id, itens.clone());
                crate::visao::registra_acao(&format!(
                    "browser_read ax {} title=\"{}\" elements={}",
                    alvo.url.chars().take(90).collect::<String>(),
                    alvo.titulo.chars().take(60).collect::<String>(),
                    itens.len()
                ));
                return out;
            }
            Ok(_) => ax_erro = Some("empty accessibility tree".to_string()),
            Err(e) => ax_erro = Some(e),
        }
    }
    let snap = match cdp.eval_json(JS_SNAPSHOT) {
        Ok(x) => x,
        Err(e) => return format!("ERROR: browser_read failed: {e}"),
    };
    let mut itens: Vec<ElemDom> = Vec::new();
    let mut out = String::new();
    let url = snap.get("url").and_then(|x| x.as_str()).unwrap_or(&alvo.url);
    let title = snap.get("title").and_then(|x| x.as_str()).unwrap_or(&alvo.titulo);
    out.push_str(&format!("browser page: id={} title=\"{}\" url={} port={}\n", alvo.id, title.chars().take(100).collect::<String>(), url.chars().take(200).collect::<String>(), porta));
    if let Some(t) = snap.get("text").and_then(|x| x.as_str()) {
        if !t.trim().is_empty() {
            out.push_str(&format!("Page text (excerpt): {}\n", t.chars().take(1800).collect::<String>()));
        }
    }
    if let Some(Value::Array(arr)) = snap.get("elements") {
        let max = v.get("max_elements").and_then(|x| x.as_u64()).unwrap_or(80).clamp(1, 120) as usize;
        out.push_str(&format!("DOM interactive elements ({} found; use browser_act action=click/type/select target_id=bN):\n", arr.len()));
        for (i, e) in arr.iter().enumerate().take(max) {
            let id = format!("b{}", i + 1);
            let tag = e.get("tag").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let role = e.get("role").and_then(|x| x.as_str()).unwrap_or(&tag).to_string();
            let label = e.get("label").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let href = e.get("href").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let sel = e.get("sel").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let valor = e.get("val").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let off = e.get("off").and_then(|x| x.as_bool()).unwrap_or(false);
            let x = e.get("x").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let y = e.get("y").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let w = e.get("w").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let h = e.get("h").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            out.push_str(&format!(
                "{} [{}] \"{}\"{}{}{} rect={},{} {}x{} selector={}\n",
                id,
                role,
                label.chars().take(80).collect::<String>().replace('\n', " "),
                if href.is_empty() { String::new() } else { format!(" href={}", href.chars().take(120).collect::<String>()) },
                // 已经填了值的字段要显示出来：模型据此判断“要不要先清空”以及是否已经填对
                if valor.is_empty() { String::new() } else { format!(" value=\"{}\"", valor.chars().take(60).collect::<String>()) },
                if off { " [disabled]" } else { "" },
                x,
                y,
                w,
                h,
                sel.chars().take(100).collect::<String>()
            ));
            itens.push(ElemDom { id, tag, role, label, selector: sel, href, valor, off, x, y, w, h });
        }
        if arr.len() < 8 {
            out.push_str("Few interactive elements: for custom widgets or icon buttons try browser_read {\"ax\":true} (accessibility tree, roles/accessible names).\n");
        }
    }
    if let Some(e) = ax_erro {
        out.push_str(&format!("(ax=true was requested but the accessibility tree was unavailable: {e}; showing the DOM snapshot instead)\n"));
    }
    cache_guardar(&alvo.id, itens);
    crate::visao::registra_acao(&format!("browser_read {} title=\"{}\" elements={}", url.chars().take(90).collect::<String>(), title.chars().take(60).collect::<String>(), snap.get("elements").and_then(|x| x.as_array()).map(|a| a.len()).unwrap_or(0)));
    out
}

fn ferramenta_acao(args: &str) -> String {
    let v: Value = serde_json::from_str(args).unwrap_or(Value::Null);
    let acao = v.get("action").and_then(|x| x.as_str()).unwrap_or("").trim().to_lowercase();
    let permitir_abrir = matches!(acao.as_str(), "open" | "navigate" | "goto");
    // open 需要知道浏览器是刚被拉起还是一直在运行：刚拉起时直接导航当前空白页，避免多开一个多余标签
    let ja_havia = achar_porta().is_some();
    let (porta, alvos) = match garantir(permitir_abrir) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let alvo = escolher(&alvos, &v).clone();
    pagina_atual_def(&alvo.id);
    let mut cdp = match Cdp::abrir(&alvo.ws) {
        Ok(c) => c,
        Err(e) => return format!("ERROR: cannot attach to browser page: {e}"),
    };
    let r: Result<String, String> = (|| -> Result<String, String> {
        match acao.as_str() {
        "open" => {
            // 已经运行：新开标签页并导航；刚由本调用拉起：直接导航当前页，不留多余空白标签
            let url = v.get("url").or_else(|| v.get("text")).and_then(|x| x.as_str()).unwrap_or("about:blank");
            if ja_havia {
                match pagina_abrir(porta, url) {
                    Ok(id) => {
                        if !id.is_empty() {
                            pagina_atual_def(&id);
                        }
                        Ok(format!("opened new tab id={id} url={url} (call browser_read / browser_state to inspect)"))
                    }
                    Err(e) => Err(e),
                }
            } else {
                // 浏览器刚启动（about:blank）：把当前页导航到目标，而不是再开一个标签
                let full = if url.starts_with("http") || url.starts_with("file:") || url.starts_with("about:") || url.starts_with("data:") || url.contains("://") {
                    url.to_string()
                } else if url.contains('.') && !url.contains(' ') {
                    format!("https://{url}")
                } else {
                    format!("https://www.bing.com/search?q={}", url_encode(url))
                };
                match cdp.chamar("Page.navigate", json!({"url": full})) {
                    Ok(_) => {
                        cdp.aguardar_carregar(8000);
                        Ok(format!("browser launched and navigated to {full}; call browser_read to inspect"))
                    }
                    Err(e) => Ok(format!("browser launched at {url} (navigation pending: {e}); call browser_read to inspect")),
                }
            }
        }
        "navigate" | "goto" => {
            let url = v.get("url").or_else(|| v.get("text")).and_then(|x| x.as_str()).unwrap_or("").trim();
            if url.is_empty() {
                Err("navigate needs url".into())
            } else {
                let full = if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("file://") || url.starts_with("about:") || url.starts_with("data:") || url.contains("://") {
                    url.to_string()
                } else if url.contains('.') && !url.contains(' ') {
                    format!("https://{url}")
                } else {
                    format!("https://www.bing.com/search?q={}", url_encode(url))
                };
                cdp.chamar("Page.navigate", json!({"url": full}))?;
                cdp.aguardar_carregar(8000);
                let (u, t) = match cdp.eval_json("JSON.stringify({url:location.href,title:document.title})") {
                    Ok(Value::Object(o)) => (
                        o.get("url").and_then(|x| x.as_str()).unwrap_or(full.as_str()).to_string(),
                        o.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    ),
                    _ => (full.clone(), String::new()),
                };
                Ok(format!("navigated to {u} (title=\"{}\")", t.chars().take(100).collect::<String>()))
            }
        }
        "click" | "tap" => acao_clique(&mut cdp, &v),
        "type" | "fill" | "input" => acao_digitar(&mut cdp, &v),
        "fill_form" | "form" | "preencher" => acao_preencher(&mut cdp, &v),
        "press" | "key" | "keys" => acao_tecla(&mut cdp, &v),
        "select" => acao_sel(&mut cdp, &v),
        "scroll" => {
            let dir = v.get("direction").and_then(|x| x.as_str()).unwrap_or("down").to_lowercase();
            let amount = v.get("amount").and_then(|x| x.as_f64()).unwrap_or(600.0);
            let (dx, dy) = match dir.as_str() {
                "up" => (0.0, -amount),
                "left" => (-amount, 0.0),
                "right" => (amount, 0.0),
                _ => (0.0, amount),
            };
            let js = format!("(() => {{ window.scrollBy({dx}, {dy}); return JSON.stringify({{x: Math.round(scrollX), y: Math.round(scrollY)}}); }})()");
            let r = cdp.eval_json(&js)?;
            Ok(format!("scrolled to {}", r))
        }
        "back" => {
            let _ = cdp.eval("history.back(); 'ok'");
            std::thread::sleep(Duration::from_millis(500));
            cdp.aguardar_carregar(5000);
            Ok("went back".into())
        }
        "forward" => {
            let _ = cdp.eval("history.forward(); 'ok'");
            std::thread::sleep(Duration::from_millis(500));
            cdp.aguardar_carregar(5000);
            Ok("went forward".into())
        }
        "reload" => {
            cdp.chamar("Page.reload", json!({"ignoreCache": true}))?;
            std::thread::sleep(Duration::from_millis(450));
            cdp.aguardar_carregar(8000);
            Ok("reloaded page".into())
        }
        "close" | "close_page" => {
            let id = alvo.id.clone();
            match http_ok(porta, "GET", &format!("/json/close/{}", url_encode(&id))) {
                Ok(_) => Ok(format!("closed page id={id}")),
                Err(e) => Err(format!("close page failed: {e}")),
            }
        }
        "eval" | "javascript" | "js" => {
            let expr = v.get("expression").or_else(|| v.get("code")).or_else(|| v.get("js")).and_then(|x| x.as_str()).unwrap_or("").trim();
            if expr.is_empty() {
                Err("eval needs expression".into())
            } else {
                let r = cdp.eval(expr)?;
                let txt = match r {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                Ok(format!("eval result: {}", txt.chars().take(4000).collect::<String>()))
            }
        }
        "wait" | "wait_for" => {
            let mut sel = v.get("selector").and_then(|x| x.as_str()).map(|s| s.to_string());
            let mut txt = v.get("text").or_else(|| v.get("target")).and_then(|x| x.as_str()).map(|s| s.to_string());
            // 兼容 {"for":"text>机票"} / {"for":"selector>#id"} / {"for":"机票"} 这种写法
            if sel.is_none() && txt.is_none() {
                if let Some(f) = v.get("for").and_then(|x| x.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    if let Some(rest) = f.strip_prefix("selector>") {
                        sel = Some(rest.trim().to_string());
                    } else if let Some(rest) = f.strip_prefix("text>") {
                        txt = Some(rest.trim().to_string());
                    } else {
                        txt = Some(f.to_string());
                    }
                }
            }
            let ms = v.get("timeout_ms").or_else(|| v.get("timeout")).and_then(|x| x.as_u64()).unwrap_or(6000).clamp(300, 30000);
            if sel.is_none() && txt.is_none() {
                if let Some(pausa) = v.get("ms").and_then(|x| x.as_u64()) {
                    let pausa = pausa.min(30_000);
                    std::thread::sleep(Duration::from_millis(pausa));
                    return Ok(format!("waited {pausa} ms"));
                }
                return Err("wait needs selector or text (or for=\"text>...\" / for=\"selector>...\", or ms=N to sleep)".into());
            }
            {
                let t0 = Instant::now();
                loop {
                    let ok = if let Some(s) = &sel {
                        cdp.eval(&format!("!!document.querySelector({})", js_str(s))).ok().and_then(|x| x.as_bool()).unwrap_or(false)
                    } else if let Some(t) = &txt {
                        let js = format!("(document.body ? document.body.innerText : '').toLowerCase().includes({})", js_str(&t.to_lowercase()));
                        cdp.eval(&js).ok().and_then(|x| x.as_bool()).unwrap_or(false)
                    } else {
                        false
                    };
                    if ok {
                        break Ok(format!("wait ok after {} ms", t0.elapsed().as_millis()));
                    }
                    if t0.elapsed().as_millis() as u64 >= ms {
                        break Err(format!("wait timeout after {ms} ms"));
                    }
                    std::thread::sleep(Duration::from_millis(180));
                }
            }
        }
        "screenshot" | "shot" => match cdp.chamar("Page.captureScreenshot", json!({"format":"png"})) {
            Ok(res) => {
                let b64 = res.get("data").and_then(|x| x.as_str()).unwrap_or("");
                match b64_decode(b64) {
                    Some(bytes) => {
                        let dir = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("visao");
                        let _ = std::fs::create_dir_all(&dir);
                        let p = dir.join(format!("browser-{}.png", agora_ms()));
                        if std::fs::write(&p, bytes).is_ok() {
                            Ok(format!("saved browser screenshot: {}", p.to_string_lossy()))
                        } else {
                            Err("could not write screenshot file".into())
                        }
                    }
                    None => Err("invalid screenshot base64".into()),
                }
            }
            Err(e) => Err(e),
        },
        "state" => Ok(ferramenta_estado("{}")),
        outro => Err(format!("unknown browser_act action \"{outro}\" (use open/navigate/click/type/fill_form/press/select/scroll/back/forward/reload/close/eval/wait/screenshot/state)")),
        }
    })();
    let texto = match r {
        Ok(t) => t,
        Err(e) => format!("ERROR: {e}"),
    };
    crate::visao::registra_acao(&format!("browser_act {acao} {} -> {}", args.chars().take(80).collect::<String>(), texto.chars().take(120).collect::<String>()));
    texto
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut val = 0u32;
    let mut bits = 0u32;
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let d = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        val = (val << 6) | d as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((val >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn ultima_slot() -> &'static Mutex<(String, u32)> {
    static U: OnceLock<Mutex<(String, u32)>> = OnceLock::new();
    U.get_or_init(|| Mutex::new((String::new(), 0)))
}

/// 同一动作 + 同一参数连续失败两次后，第三次直接拒绝：逼模型先 browser_read 或换策略，
/// 而不是把同样的调用重复到步数耗尽（记录里最常见的浪费）。
fn bloqueio_repeticao(nome: &str, args: &str) -> Option<String> {
    let chave = format!("{nome}|{}", args.trim());
    let g = ultima_slot().lock().ok()?;
    if g.0 == chave && g.1 >= 2 {
        return Some(format!(
            "BLOCKED: the same {nome} call already failed twice in a row with identical arguments. Do NOT repeat it: call browser_read to refresh the page (new b1..bN ids), pick a different target_id/selector or a different action (press/wait/scroll), or tell the user what is blocking you."
        ));
    }
    None
}

/// 记下这次的结果：连续失败的相同调用累加，成功或换调用就清零
fn registra_resultado(nome: &str, args: &str, saida: &str) {
    let chave = format!("{nome}|{}", args.trim());
    let falhou = saida.starts_with("ERROR") || saida.starts_with("BLOCKED") || saida.starts_with("NOT RUN") || saida.contains("verify=mismatch");
    if let Ok(mut g) = ultima_slot().lock() {
        if g.0 == chave {
            g.1 = if falhou { g.1.saturating_add(1) } else { 0 };
        } else {
            *g = (chave, if falhou { 1 } else { 0 });
        }
    }
}

/// 工具入口：browser_state / browser_read / browser_act（含别名 browser_open / browser_navigate 等）
pub(crate) fn executar(nome: &str, args: &str) -> String {
    // 只对“会改变页面”的动作做重复拦截；read/state 反复读是正常的
    let guardar = matches!(nome, "browser_act" | "browser" | "browser_open" | "browser_navigate" | "browser_click" | "browser_type");
    if guardar {
        if let Some(msg) = bloqueio_repeticao(nome, args) {
            return msg;
        }
    }
    let r = match nome {
        "browser_state" => ferramenta_estado(args),
        "browser_read" | "browser_dom" => ferramenta_ler(args),
        "browser_act" | "browser" | "browser_open" | "browser_navigate" | "browser_click" | "browser_type" => {
            if matches!(nome, "browser_open" | "browser_navigate" | "browser_click" | "browser_type") {
                // 简化别名：把对应动作注入 JSON
                let mut v: Value = serde_json::from_str(args).unwrap_or_else(|_| json!({}));
                if let Value::Object(o) = &mut v {
                    let act = match nome {
                        "browser_open" => "open",
                        "browser_navigate" => "navigate",
                        "browser_click" => "click",
                        _ => "type",
                    };
                    o.insert("action".into(), json!(act));
                }
                ferramenta_acao(&v.to_string())
            } else {
                ferramenta_acao(args)
            }
        }
        _ => format!("ERROR: unknown browser tool {nome}"),
    };
    if guardar {
        registra_resultado(nome, args, &r);
    }
    r
}

/// --teste-cdp=<out>：真实启动/连接浏览器，验证 CDP 读取 DOM、点击、输入、导航闭环（供自检）
pub(crate) fn teste(saida: &str) -> i32 {
    std::env::set_var("NOVA_CDP_TEST_PORT", "9365");
    let mut out = String::new();
    let html = "data:text/html;charset=utf-8,<html><head><title>Nova CDP Test</title></head><body><h1>Hello Nova</h1><input id='name' placeholder='Name'><button id='go' onclick=\"document.title='CLICKED_OK';document.body.insertAdjacentHTML('beforeend','<p id=result>clicked-result</p>')\">Click me</button></body></html>";
    let url_teste = format!("data:text/html;charset=utf-8,{}", url_encode(html.split_once(',').map(|x| x.1).unwrap_or(html)));
    let r1 = ferramenta_acao(&format!("{{\"action\":\"navigate\",\"url\":{}}}", js_str(&url_teste)));
    out.push_str(&format!("navigate: {r1}\n"));
    let r2 = ferramenta_ler("{\"max_elements\":50}");
    out.push_str(&format!("read:\n{r2}\n"));
    let r3 = ferramenta_acao("{\"action\":\"click\",\"target\":\"Click me\"}");
    out.push_str(&format!("click: {r3}\n"));
    let r4 = ferramenta_acao("{\"action\":\"type\",\"selector\":\"#name\",\"text\":\"Nova测试\"}");
    out.push_str(&format!("type: {r4}\n"));
    let r5 = ferramenta_acao("{\"action\":\"eval\",\"expression\":\"JSON.stringify({title:document.title,val:document.querySelector('#name').value,text:document.body.innerText})\"}");
    out.push_str(&format!("verify: {r5}\n"));
    // 无障碍树：真实 CDP Accessibility 域（角色 + 可访问名称），必须能列出输入框与按钮
    let r6 = ferramenta_ler("{\"ax\":true}");
    out.push_str(&format!("ax:\n{r6}\n"));
    // 诊断：无障碍树原始返回（节点数、角色样例、错误原因），AX 不可用时能直接看到原因
    if let Ok((porta2, alvos2)) = garantir(false) {
        if let Some(alvo2) = alvos2.first() {
            if let Ok(mut c2) = Cdp::abrir(&alvo2.ws) {
                let _ = c2.chamar("Accessibility.enable", json!({}));
                match c2.chamar("Accessibility.getFullAXTree", json!({})) {
                    Ok(vv) => {
                        let n = vv.get("nodes").and_then(|x| x.as_array()).map(|a| a.len()).unwrap_or(0);
                        let mut roles: Vec<String> = Vec::new();
                        if let Some(a) = vv.get("nodes").and_then(|x| x.as_array()) {
                            for node in a.iter() {
                                let r = node.get("role").and_then(|r| r.get("value")).and_then(|x| x.as_str()).unwrap_or("");
                                let ign = node.get("ignored").and_then(|x| x.as_bool()).unwrap_or(false);
                                if !r.is_empty() && !ign && !roles.iter().any(|x| x == r) {
                                    roles.push(r.to_string());
                                }
                                if roles.len() >= 12 {
                                    break;
                                }
                            }
                        }
                        out.push_str(&format!("ax_diag: port={porta2} nodes={n} roles={roles:?}\n"));
                    }
                    Err(e) => out.push_str(&format!("ax_diag: getFullAXTree error: {e}\n")),
                }
            }
        }
    }
    let ax_ok = r6.contains("accessibility") && r6.contains("[textbox]") && r6.contains("[button]");
    // 表单批量填写：两个字段逐个回读，第二个覆盖第一个
    let r7 = ferramenta_acao(
        "{\"action\":\"fill_form\",\"fields\":[{\"selector\":\"#name\",\"value\":\"表单一\"},{\"selector\":\"#name\",\"value\":\"表单二\"}]}",
    );
    out.push_str(&format!("fill_form: {r7}\n"));
    let form_ok = r7.contains("filled 2/2") && r7.matches("verify=ok").count() >= 2;
    let r5b = ferramenta_acao("{\"action\":\"eval\",\"expression\":\"document.querySelector('#name').value\"}");
    out.push_str(&format!("form value: {r5b}\n"));
    let ok = r4.starts_with("typed")
        && r4.contains("verify=ok")
        && r5.contains("CLICKED_OK")
        && r5.contains("Nova测试")
        && ax_ok
        && form_ok
        && r5b.contains("表单二");
    out.push_str(&format!("RESULT={}\n", if ok { "OK" } else { "FAIL" }));
    // 关闭测试标签页，让临时无头浏览器退出
    if let Some(p) = achar_porta() {
        if let Ok(a) = alvos(p) {
            if let Some(x) = a.first() {
                let _ = http_ok(p, "GET", &format!("/json/close/{}", url_encode(&x.id)));
            }
        }
    }
    if !saida.is_empty() {
        let _ = std::fs::write(saida, &out);
    }
    if ok { 0 } else { 1 }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn url_encode_e_base64() {
        assert_eq!(url_encode("https://a.b/x y?q=1&z=中"), "https%3A%2F%2Fa.b%2Fx%20y%3Fq%3D1%26z%3D%E4%B8%AD");
        let raw = b"hello nova cdp";
        let enc = crate::visao::base64(raw);
        assert_eq!(b64_decode(&enc).unwrap(), raw);
    }

    #[test]
    fn js_str_escapa_corretamente() {
        assert_eq!(js_str("a\"b\\c"), "\"a\\\"b\\\\c\"");
        let js = elemento_por_js("#login");
        assert!(js.contains("\"#login\""));
        assert!(js.contains("scrollIntoView"));
        let sel = js_por_texto("Sign in");
        assert!(sel.contains("Sign in"));
        assert!(JS_SNAPSHOT.contains("document.querySelectorAll"));
        assert!(JS_SNAPSHOT.contains("JSON.stringify"));
    }

    #[test]
    fn cache_dom_por_id_e_texto() {
        let itens = vec![
            ElemDom { id: "b1".into(), tag: "a".into(), role: "link".into(), label: "Sign in".into(), selector: "#login".into(), href: "/login".into(), valor: String::new(), off: false, x: 1, y: 2, w: 3, h: 4 },
            ElemDom { id: "b2".into(), tag: "button".into(), role: "button".into(), label: "Search".into(), selector: "button.search".into(), href: "".into(), valor: String::new(), off: false, x: 5, y: 6, w: 7, h: 8 },
        ];
        cache_guardar("page-1", itens);
        assert_eq!(cache_por_id("b1").unwrap().selector, "#login");
        assert_eq!(cache_por_id("#2").unwrap().label, "Search");
        assert_eq!(cache_por_texto("sign").unwrap().selector, "#login");
        assert!(cache_por_texto("nope").is_none());
    }

    #[test]
    fn bloqueia_a_terceira_chamada_identica_que_falhou() {
        // 用独有的参数，避免与其它测试共用全局计数
        let nome = "browser_act";
        let args = r#"{"action":"click","target_id":"bZ9","__teste":1}"#;
        assert!(bloqueio_repeticao(nome, args).is_none());
        registra_resultado(nome, args, "ERROR: unknown target_id bZ9");
        assert!(bloqueio_repeticao(nome, args).is_none());
        registra_resultado(nome, args, "ERROR: unknown target_id bZ9");
        // 同样的调用已经失败两次：第三次必须被拦住
        let b = bloqueio_repeticao(nome, args);
        assert!(b.is_some(), "a terceira chamada identica deveria ser bloqueada");
        assert!(b.unwrap().contains("browser_read"));
        // 成功一次就清零，之后的重复点击不再被拦（例如连按三次方向键）
        let ok_args = r#"{"action":"press","key":"ArrowDown","__teste":1}"#;
        registra_resultado(nome, ok_args, "pressed ArrowDown");
        registra_resultado(nome, ok_args, "pressed ArrowDown");
        assert!(bloqueio_repeticao(nome, ok_args).is_none());
    }
}
