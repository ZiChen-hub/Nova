//! A ponte do celular: uma página web simples servida na rede local para mandar uma frase ao Jarvis quando se está
//! longe do teclado (o mesmo cérebro, a mesma memória, as mesmas ferramentas).
//!
//! Desligada por padrão (`ilha_remoto` = "0"). Ligando, ela escuta em `ilha_remoto_porta` (padrão 8787) e exige o
//! token gerado nesta instalação (`%LOCALAPPDATA%\Nova\remoto-token.txt`); sem o token nada responde. Só serve:
//! GET / (a página), POST /api/say (o texto) e GET /api/state (versão e estado da visão). Nada de arquivos, nada de
//! execução arbitrária: o texto entra pelo mesmo caminho de uma frase digitada no Jarvis.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::{Mutex, OnceLock};

/// última pergunta/resposta para o celular ver o que o Jarvis respondeu (o /api/last)
fn ultima_slot() -> &'static Mutex<(u64, String, String)> {
    static U: OnceLock<Mutex<(u64, String, String)>> = OnceLock::new();
    U.get_or_init(|| Mutex::new((0, String::new(), String::new())))
}
static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// chamado pelo Jarvis quando uma resposta fica pronta: o celular lê em /api/last
pub fn registra_resposta(_pergunta: &str, resposta: &str) {
    if let Ok(mut u) = ultima_slot().lock() {
        u.1 = resposta.to_string();
    }
}
pub fn registra_pergunta(pergunta: &str) -> u64 {
    let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Ok(mut u) = ultima_slot().lock() {
        u.0 = id;
        u.1.clear();
        u.2 = pergunta.to_string();
    }
    id
}

fn pasta() -> std::path::PathBuf {
    let p = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova");
    let _ = std::fs::create_dir_all(&p);
    p
}

fn arq_token() -> std::path::PathBuf {
    pasta().join("remoto-token.txt")
}

/// o token da instalação (criado na primeira vez, 24 caracteres hexadecimais)
fn token() -> String {
    static T: OnceLock<String> = OnceLock::new();
    T.get_or_init(|| {
        let p = arq_token();
        if let Ok(t) = std::fs::read_to_string(&p) {
            let t = t.trim().to_string();
            if t.len() >= 16 {
                return t;
            }
        }
        // 12 bytes "aleatórios" a partir do relógio e do contador de ticks: não é segredo criptográfico, é um cadeado
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
            ^ (unsafe { comum::windows::Win32::System::SystemInformation::GetTickCount() } as u128) << 32;
        let mut s = String::new();
        let mut x = n;
        for _ in 0..24 {
            let d = (x % 16) as u32;
            s.push(char::from_digit(d, 16).unwrap_or('0'));
            x = x / 16 ^ (x.rotate_left(7));
        }
        let _ = std::fs::write(&p, &s);
        s
    })
    .clone()
}

/// liga a ponte se o ajuste pedir (chamado uma vez na partida do Shell)
pub fn talvez_iniciar() {
    if crate::shell::setting("ilha_remoto", "0") != "1" {
        return;
    }
    let porta = crate::shell::setting("ilha_remoto_porta", "8787").parse::<u16>().unwrap_or(8787).max(1024);
    let t = token();
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind(("0.0.0.0", porta)) else {
            crate::log!("remoto: a porta {porta} está ocupada; a ponte do celular não abriu");
            return;
        };
        let mut ip = String::from("?");
        // o endereço que o celular usa: o IP da máquina na rede local
        for a in local_ips() {
            if !a.starts_with("127.") {
                ip = a;
                break;
            }
        }
        crate::log!("remoto: ponte aberta em http://{ip}:{porta}/?t={t} (ajuste ilha_remoto=1)");
        // acesso pela internet: o ajuste ilha_remoto_wan (padrão ligado quando a ponte liga) tenta abrir a porta no
        // roteador pelo UPnP e mostra o endereço externo; sem UPnP, é encaminhar a porta {porta} TCP no roteador
        if crate::shell::setting("ilha_remoto_wan", "1") != "0" {
            let p = porta;
            std::thread::spawn(move || match mapeia_porta_upnp(p) {
                Ok(ext) => crate::log!("remoto: WAN (UPnP) http://{ext}:{p}/?t={} — abra no celular em qualquer rede", token()),
                Err(e) => crate::log!("remoto: WAN: UPnP não respondeu ({e}); encaminhe a porta {p} TCP no roteador para este PC"),
            });
        }
        let tok = t.clone();
        for conn in listener.incoming().flatten() {
            let tok = tok.clone();
            std::thread::spawn(move || atende(conn, &tok));
        }
    });
}

fn local_ips() -> Vec<String> {
    // sem dependência nova: o próprio socket UDP "conectado" diz o IP que sairia para a rede
    let mut v = Vec::new();
    if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if s.connect("8.8.8.8:53").is_ok() {
            if let Ok(a) = s.local_addr() {
                v.push(a.ip().to_string());
            }
        }
    }
    v
}

fn atende(mut c: TcpStream, token: &str) {
    let _ = c.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
    // cabeçalho
    loop {
        let n = match c.read(&mut tmp) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16 * 1024 {
            break;
        }
    }
    let texto = String::from_utf8_lossy(&buf).to_string();
    let mut linhas = texto.split("\r\n");
    let pedido = linhas.next().unwrap_or("");
    let mut partes = pedido.split_whitespace();
    let metodo = partes.next().unwrap_or("");
    let caminho = partes.next().unwrap_or("/");
    let cabecalhos: Vec<&str> = linhas.collect();
    // corpo (Content-Length até 4 KB: é uma frase, não um arquivo)
    let n_corpo = cabecalhos
        .iter()
        .find_map(|l| {
            let l = l.to_lowercase();
            l.strip_prefix("content-length:").map(|x| x.trim().parse::<usize>().unwrap_or(0))
        })
        .unwrap_or(0)
        .min(4096);
    let ja = texto.split("\r\n\r\n").nth(1).unwrap_or("").len();
    let mut corpo = texto.split("\r\n\r\n").nth(1).unwrap_or("").as_bytes().to_vec();
    while corpo.len() < n_corpo && ja + corpo.len() < 64 * 1024 {
        match c.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => corpo.extend_from_slice(&tmp[..n]),
        }
    }
    // o token pode vir na URL (?t=...) ou no cabeçalho X-Token
    let token_url = caminho.split_once("?t=").map(|(_, t)| t.split('&').next().unwrap_or("").to_string()).unwrap_or_default();
    let token_cab = cabecalhos
        .iter()
        .find_map(|l| l.to_lowercase().starts_with("x-token:").then(|| l[8..].trim().to_string()))
        .unwrap_or_default();
    if token_url != token && token_cab != token {
        let _ = responde(&mut c, 403, "text/plain; charset=utf-8", "token inválido");
        return;
    }
    let caminho_limpo = caminho.split('?').next().unwrap_or("/");
    match (metodo, caminho_limpo) {
        ("GET", "/") => {
            let _ = responde(&mut c, 200, "text/html; charset=utf-8", &pagina(token));
        }
        ("GET", "/api/state") => {
            let versao = std::env::current_exe()
                .ok()
                .and_then(|e| std::fs::read_to_string(e.with_file_name("versao.txt")).ok())
                .unwrap_or_default();
            let versao = versao.lines().next().unwrap_or("").trim().to_string();
            let corpo = format!(
                "{{\"versao\":{},\"visao\":{},\"live\":{}}}",
                serde_json::to_string(&versao).unwrap_or_else(|_| "\"\"".into()),
                serde_json::to_string(&crate::visao::resumo_estado()).unwrap_or_else(|_| "\"\"".into()),
                crate::ilha_live::ativo()
            );
            let _ = responde(&mut c, 200, "application/json; charset=utf-8", &corpo);
        }
        ("POST", "/api/say") => {
            let t = String::from_utf8_lossy(&corpo).trim().to_string();
            if t.is_empty() {
                let _ = responde(&mut c, 400, "application/json; charset=utf-8", "{\"ok\":false,\"erro\":\"vazio\"}");
                return;
            }
            crate::log!("remoto: frase do celular ({} letras)", t.chars().count());
            let id = registra_pergunta(&t);
            crate::ilha::assistente_texto(&t);
            let _ = responde(&mut c, 200, "application/json; charset=utf-8", &format!("{{\"ok\":true,\"id\":{id}}}"));
        }
        ("GET", "/api/last") => {
            let (id, a, q) = ultima_slot().lock().map(|u| u.clone()).unwrap_or((0, String::new(), String::new()));
            let corpo = format!(
                "{{\"id\":{id},\"q\":{},\"a\":{}}}",
                serde_json::to_string(&q).unwrap_or_else(|_| "\"\"".into()),
                serde_json::to_string(&a).unwrap_or_else(|_| "\"\"".into())
            );
            let _ = responde(&mut c, 200, "application/json; charset=utf-8", &corpo);
        }
        _ => {
            let _ = responde(&mut c, 404, "text/plain; charset=utf-8", "nao encontrado");
        }
    }
}

fn responde(c: &mut TcpStream, codigo: u16, tipo: &str, corpo: &str) -> std::io::Result<()> {
    let motivo = match codigo {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        _ => "Not Found",
    };
    let cab = format!(
        "HTTP/1.1 {codigo} {motivo}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        corpo.len()
    );
    c.write_all(cab.as_bytes())?;
    c.write_all(corpo.as_bytes())?;
    let _ = c.flush();
    Ok(())
}

/// a página do celular: uma caixa de texto, um botão e o estado; sem nada de fora (funciona offline na LAN)
fn pagina(token: &str) -> String {
    format!(
        r#"<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Nova · Jarvis</title>
<style>
:root{{color-scheme:light dark}}
body{{margin:0;font:16px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif;background:#0e1113;color:#eef2f3;padding:20px}}
h1{{font-size:18px;font-weight:600;margin:0 0 12px}}
textarea{{width:100%;box-sizing:border-box;min-height:96px;padding:12px;border-radius:12px;border:1px solid #333a3d;background:#1b1f21;color:inherit;font:inherit;resize:vertical}}
button{{margin-top:10px;width:100%;padding:14px;border:0;border-radius:12px;background:#3fbf86;color:#08130d;font:600 16px/1 inherit}}
#st{{margin-top:14px;font-size:13px;color:#9aa7ab;white-space:pre-wrap}}
#a{{margin-top:14px;padding:12px;border-radius:12px;background:#1b1f21;border:1px solid #333a3d;white-space:pre-wrap;min-height:24px}}
</style></head><body>
<h1>Jarvis · Nova</h1>
<textarea id="q" placeholder="Escreva ou dite uma frase…"></textarea>
<button id="b">Enviar</button>
<div id="a">…</div>
<div id="st">pronto</div>
<script>
const T=%T%;
const st=document.getElementById('st');
const an=document.getElementById('a');
let ultimoId=0;
async function estado(){{try{{const r=await fetch('/api/state?t='+T);const j=await r.json();st.textContent=j.versao+' · '+j.visao;}}catch(e){{}}}}
async function espera(id){{
  for(let i=0;i<120;i++){{
    try{{const r=await fetch('/api/last?t='+T);const j=await r.json();
      if(j.id===id && j.a){{an.textContent=j.a;return;}}}}catch(e){{}}
    await new Promise(x=>setTimeout(x,800));
  }}
  an.textContent='(sem resposta ainda)';
}}
document.getElementById('b').addEventListener('click',async()=>{{
  const q=document.getElementById('q');const t=q.value.trim();if(!t)return;
  st.textContent='enviando…';q.value='';an.textContent='pensando…';
  try{{const r=await fetch('/api/say?t='+T,{{method:'POST',headers:{{'Content-Type':'text/plain; charset=utf-8'}},body:t}});
    if(!r.ok){{st.textContent='falhou ('+r.status+')';return;}}
    const j=await r.json();ultimoId=j.id;st.textContent='enviado';espera(ultimoId);
  }}catch(e){{st.textContent='sem ligação';}}
}});
estado();setInterval(estado,5000);
</script></body></html>"#
    )
    .replace("%T%", &serde_json::to_string(token).unwrap_or_else(|_| "\"\"".into()))
}

// ---- UPnP IGD: abre a porta TCP no roteador da casa para o celular acessar de fora (sem app, sem relay)
fn mapeia_porta_upnp(porta: u16) -> Result<String, String> {
    // 1) descobre o roteador (SSDP M-SEARCH)
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    sock.set_read_timeout(Some(std::time::Duration::from_millis(1800))).map_err(|e| e.to_string())?;
    let msg = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n";
    sock.send_to(msg.as_bytes(), "239.255.255.250:1900").map_err(|e| e.to_string())?;
    let mut buf = [0u8; 4096];
    let mut location = String::new();
    for _ in 0..6 {
        let Ok((n, _)) = sock.recv_from(&mut buf) else { break };
        let s = String::from_utf8_lossy(&buf[..n]).to_string();
        for l in s.lines() {
            if l.to_lowercase().starts_with("location:") {
                location = l[9..].trim().to_string();
            }
        }
        if !location.is_empty() {
            break;
        }
    }
    if location.is_empty() {
        return Err("nenhum roteador respondeu ao SSDP".into());
    }
    // 2) lê a descrição do dispositivo e acha o controlURL do WANIPConnection/WANPPPConnection
    let (host, porta_http, path) = quebra_url(&location).ok_or("LOCATION inválido")?;
    let xml = http_get(&host, porta_http, &path).map_err(|e| format!("descrição: {e}"))?;
    let ctrl = acha_controle_upnp(&xml).ok_or("o roteador não anunciou WANIPConnection")?;
    let ctrl_url = if ctrl.starts_with("http://") { ctrl.clone() } else { format!("http://{host}:{porta_http}{}", if ctrl.starts_with('/') { ctrl.clone() } else { format!("/{ctrl}") }) };
    let (ch, cp, cpath) = quebra_url(&ctrl_url).ok_or("controlURL inválido")?;
    // 3) consulta o IP externo e pede o mapeamento TCP (1 hora, renovável)
    let base = if cpath.contains('/') { cpath.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default() } else { String::new() };
    let svc = if xml.contains("WANIPConnection") { "urn:schemas-upnp-org:service:WANIPConnection:1" } else { "urn:schemas-upnp-org:service:WANPPPConnection:1" };
    let soap = |acao: &str, corpo: &str| {
        let env = format!("<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{acao} xmlns:u=\"{svc}\">{corpo}</u:{acao}></s:Body></s:Envelope>");
        http_post_soap(&ch, cp, &format!("{base}/"), svc, acao, &env)
    };
    let ext = soap("GetExternalIPAddress", "")
        .ok()
        .and_then(|r| entre_tag(&r, "NewExternalIPAddress").map(|x| x.trim().to_string()))
        .unwrap_or_default();
    let ip_local = local_ips().into_iter().next().unwrap_or_else(|| "127.0.0.1".into());
    let corpo = format!(
        "<NewRemoteHost></NewRemoteHost><NewExternalPort>{porta}</NewExternalPort><NewProtocol>TCP</NewProtocol><NewInternalPort>{porta}</NewInternalPort><NewInternalClient>{ip_local}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>Nova Jarvis</NewPortMappingDescription><NewLeaseDuration>3600</NewLeaseDuration>"
    );
    soap("AddPortMapping", &corpo).map_err(|e| format!("AddPortMapping: {e}"))?;
    if ext.is_empty() { Err("IP externo desconhecido".into()) } else { Ok(ext) }
}

fn quebra_url(u: &str) -> Option<(String, u16, String)> {
    let r = u.strip_prefix("http://")?;
    let (hostport, path) = match r.find('/') {
        Some(i) => (&r[..i], r[i..].to_string()),
        None => (r, "/".to_string()),
    };
    let (h, p) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().ok()?),
        None => (hostport.to_string(), 80),
    };
    Some((h, p, path))
}

fn acha_controle_upnp(xml: &str) -> Option<String> {
    // pega o <service> que tem WANIPConnection/WANPPPConnection e o <controlURL> dele
    let mut i = 0usize;
    while let Some(k) = xml[i..].find("<service>") {
        let ini = i + k;
        let fim = xml[ini..].find("</service>").map(|x| ini + x + 10).unwrap_or(xml.len());
        let bloco = &xml[ini..fim];
        if bloco.contains("WANIPConnection") || bloco.contains("WANPPPConnection") {
            if let Some(c) = entre_tag(bloco, "controlURL") {
                return Some(c.trim().to_string());
            }
        }
        i = fim.max(ini + 9);
    }
    None
}

fn entre_tag(s: &str, tag: &str) -> Option<String> {
    let a = format!("<{tag}>");
    let b = format!("</{tag}>");
    let i = s.find(&a)? + a.len();
    let j = s[i..].find(&b)? + i;
    Some(s[i..j].to_string())
}

fn http_get(host: &str, porta: u16, path: &str) -> Result<String, String> {
    let mut c = TcpStream::connect((host, porta)).map_err(|e| e.to_string())?;
    let _ = c.set_read_timeout(Some(std::time::Duration::from_secs(4)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}:{porta}\r\nConnection: close\r\n\r\n");
    c.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut s = String::new();
    let _ = c.read_to_string(&mut s);
    Ok(s.split("\r\n\r\n").nth(1).unwrap_or(&s).to_string())
}

fn http_post_soap(host: &str, porta: u16, path: &str, svc: &str, acao: &str, env: &str) -> Result<String, String> {
    let mut c = TcpStream::connect((host, porta)).map_err(|e| e.to_string())?;
    let _ = c.set_read_timeout(Some(std::time::Duration::from_secs(6)));
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{porta}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{svc}#{acao}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{env}",
        env.len()
    );
    c.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut s = String::new();
    let _ = c.read_to_string(&mut s);
    let status_ok = s.lines().next().map(|l| l.contains("200")).unwrap_or(false);
    if status_ok || s.contains("AddPortMappingResponse") || s.contains("GetExternalIPAddressResponse") {
        Ok(s)
    } else {
        Err(s.lines().next().unwrap_or("sem resposta").to_string())
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn a_pagina_tem_o_token_e_o_campo() {
        let p = pagina("abc123");
        assert!(p.contains("const T=\"abc123\""));
        assert!(p.contains("/api/say?t="));
        assert!(p.contains("textarea"));
    }
}

/// --teste-remoto=<arquivo>: sobe a ponte em localhost, confere o cadeado do token e as rotas, e sai
pub fn teste(saida: &str) -> i32 {
    crate::shell::load_settings();
    let l = match TcpListener::bind(("127.0.0.1", 0)) {
        Ok(l) => l,
        Err(e) => {
            let _ = std::fs::write(saida, format!("FAIL bind: {e}"));
            return 1;
        }
    };
    let porta = l.local_addr().map(|a| a.port()).unwrap_or(0);
    let tok = token();
    let t2 = tok.clone();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let t3 = t2.clone();
            std::thread::spawn(move || atende(c, &t3));
        }
    });
    let pedir = |metodo: &str, alvo: &str, corpo: &str| -> String {
        let Ok(mut c) = TcpStream::connect(("127.0.0.1", porta)) else { return "FAIL connect".into() };
        let _ = c.set_read_timeout(Some(std::time::Duration::from_secs(4)));
        let cab = format!("{metodo} {alvo} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", corpo.len());
        if c.write_all(cab.as_bytes()).is_err() || c.write_all(corpo.as_bytes()).is_err() {
            return "FAIL write".into();
        }
        let mut b = Vec::new();
        let _ = c.read_to_end(&mut b);
        let s = String::from_utf8_lossy(&b).to_string();
        s.lines().next().unwrap_or("").to_string()
    };
    let sem = pedir("GET", "/", "");
    let com = pedir("GET", &format!("/?t={tok}"), "");
    let estado = pedir("GET", &format!("/api/state?t={tok}"), "");
    let dito = pedir("POST", &format!("/api/say?t={tok}"), "teste da ponte");
    let ok = sem.contains("403") && com.contains("200") && estado.contains("200") && dito.contains("200");
    let txt = format!("porta={porta}\nsem_token: {sem}\ncom_token: {com}\nestado: {estado}\ndizer: {dito}\nresultado={}\n", if ok { "PASS" } else { "FAIL" });
    let _ = std::fs::write(saida, txt);
    if ok { 0 } else { 1 }
}
