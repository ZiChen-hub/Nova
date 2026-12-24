//! A ponte do celular: uma página web simples servida na rede local para mandar uma frase ao Jarvis quando se está
//! longe do teclado (o mesmo cérebro, a mesma memória, as mesmas ferramentas).
//!
//! Desligada por padrão (`ilha_remoto` = "0"). Ligando, ela escuta em `ilha_remoto_porta` (padrão 8787) e exige o
//! token gerado nesta instalação (`%LOCALAPPDATA%\Nova\remoto-token.txt`); sem o token nada responde. Só serve:
//! GET / (a página), POST /api/say (o texto) e GET /api/state (versão e estado da visão). Nada de arquivos, nada de
//! execução arbitrária: o texto entra pelo mesmo caminho de uma frase digitada no Jarvis.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::OnceLock;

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
            crate::ilha::assistente_texto(&t);
            let _ = responde(&mut c, 200, "application/json; charset=utf-8", "{\"ok\":true}");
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
</style></head><body>
<h1>Jarvis · Nova</h1>
<textarea id="q" placeholder="Escreva ou dite uma frase…"></textarea>
<button id="b">Enviar</button>
<div id="st">pronto</div>
<script>
const T=%T%;
const st=document.getElementById('st');
async function estado(){{try{{const r=await fetch('/api/state?t='+T);const j=await r.json();st.textContent=j.versao+' · '+j.visao;}}catch(e){{}}}}
document.getElementById('b').addEventListener('click',async()=>{{
  const q=document.getElementById('q');const t=q.value.trim();if(!t)return;
  st.textContent='enviando…';q.value='';
  try{{const r=await fetch('/api/say?t='+T,{{method:'POST',headers:{{'Content-Type':'text/plain; charset=utf-8'}},body:t}});
    st.textContent=r.ok?'enviado':'falhou ('+r.status+')';}}catch(e){{st.textContent='sem ligação';}}
}});
estado();setInterval(estado,5000);
</script></body></html>"#
    )
    .replace("%T%", &serde_json::to_string(token).unwrap_or_else(|_| "\"\"".into()))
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
