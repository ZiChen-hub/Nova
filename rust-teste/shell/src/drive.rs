//! O braco do Jarvis no Windows: le a tela pela UI Automation e mexe no mouse e no teclado de verdade,
//! pelo motor `nova-drive` (desenho herdado do Freefall, MIT). Antes de uma acao de risco o Nova
//! pergunta na hora, num dialogo modal do proprio Shell; Esc duas vezes para tudo.
//!
//! As ferramentas que o modelo ve (siri_agente_api.rs): drive_state, drive_tree, drive_find,
//! drive_act, drive_resume, drive_windows, drive_wait.

use std::sync::{Arc, OnceLock};

use nova_drive::{Acao, Consent, Motor, Risco};

struct ConfirmacaoNova;

impl Consent for ConfirmacaoNova {
    fn pedir(&self, risco: Risco, detalhe: &str) -> bool {
        use comum::windows::Win32::UI::WindowsAndMessaging::*;
        let _ = risco;
        let texto = format!("Jarvis quer: {detalhe}\n\nPermitir esta acao?");
        let corpo = comum::wz(&texto);
        let titulo = comum::wz("Nova");
        unsafe {
            let r = MessageBoxW(
                None,
                comum::windows::core::PCWSTR(corpo.as_ptr()),
                comum::windows::core::PCWSTR(titulo.as_ptr()),
                MB_YESNO | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND,
            );
            r == IDYES
        }
    }
}

static MOTOR: OnceLock<Motor> = OnceLock::new();

fn motor() -> &'static Motor {
    MOTOR.get_or_init(|| {
        let m = Motor::novo(Arc::new(ConfirmacaoNova));
        let _ = m.ligar_ganchos();
        m
    })
}

/// o ajuste ilha_ia_agente_drive (padrao ligado)
pub fn ligado() -> bool {
    crate::shell::setting("ilha_ia_agente_drive", "1") == "1"
}

/// o Jarvis recebe as ferramentas drive_*
pub fn disponivel() -> bool {
    ligado()
}

fn texto(v: &serde_json::Value, chave: &str) -> Option<String> {
    v.get(chave).and_then(|x| x.as_str()).map(|s| s.to_string())
}

fn numero(v: &serde_json::Value, chave: &str) -> Option<i32> {
    v.get(chave).and_then(|x| x.as_i64()).map(|n| n as i32)
}

fn booleano(v: &serde_json::Value, chave: &str, padrao: bool) -> bool {
    v.get(chave).and_then(|x| x.as_bool()).unwrap_or(padrao)
}

fn janela(v: &serde_json::Value) -> isize {
    match texto(v, "window").as_deref() {
        None | Some("foreground") | Some("screen") | Some("") => 0,
        Some(t) => nova_drive::uia::achar_janela(t).map(|h| h.0 as isize).unwrap_or(0),
    }
}

fn linha(n: &nova_drive::No) -> String {
    let mut s = format!("e{} {} \"{}\" {},{} {}x{}", n.id, n.papel, n.nome, n.x, n.y, n.largura, n.altura);
    if !n.a_id.is_empty() {
        s.push_str(&format!(" aid={}", n.a_id));
    }
    if n.senha {
        s.push_str(" [password]");
    } else if let Some(v) = &n.valor {
        let v: String = v.chars().take(120).collect();
        s.push_str(&format!(" = \"{v}\""));
    }
    if !n.habilitado {
        s.push_str(" [disabled]");
    }
    if n.focado {
        s.push_str(" [focused]");
    }
    if n.selecionado {
        s.push_str(" [selected]");
    }
    if n.fora_da_tela {
        s.push_str(" (offscreen)");
    }
    if n.clicavel {
        s.push_str(" *");
    }
    s
}

/// texto da busca (obrigatorio para achar e clicar)
fn alvo_texto(v: &serde_json::Value) -> Option<String> {
    texto(v, "target").or_else(|| texto(v, "text"))
}

fn indice(v: &serde_json::Value) -> usize {
    v.get("index").and_then(|x| x.as_i64()).unwrap_or(0).max(0) as usize
}

/// o centro de um elemento achado pelo texto (right_click/middle_click/hover por texto)
fn centro_de(h: isize, alvo: &str) -> Result<(i32, i32, String), String> {
    let m = motor();
    match m.achar(h, alvo)? {
        Some(n) => Ok((n.x + n.largura / 2, n.y + n.altura / 2, n.nome)),
        None => Err(format!("nothing named {alvo} on screen")),
    }
}

/// executa uma ferramenta drive_* e devolve o texto para o modelo
pub fn executar(tool: &str, args: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    let m = motor();
    match tool {
        "drive_state" => {
            let estado = if m.parado() {
                "stopped_by_user"
            } else if m.pausado() {
                "paused_user_input"
            } else {
                "ready"
            };
            // estado de ambiente (percepcao continua leve, sem screenshot): janela da frente, processo, ponteiro e tela
            use comum::windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};
            let (mx, my) = nova_drive::input::posicao();
            let fg = nova_drive::uia::janelas().into_iter().find(|j| j.primeiro_plano);
            let tela = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
            let frente = match fg {
                Some(j) => format!("{}{} ({}), \"{}\"", j.hwnd, if j.minimizada { " minimized" } else { "" }, j.processo, j.titulo),
                None => "(none)".to_string(),
            };
            format!(
                "state={estado} screen={}x{} virtual={}x{}@{},{} cursor={},{} foreground_window={}",
                tela.0, tela.1, tela.4, tela.5, tela.2, tela.3, mx, my, frente
            )
        }
        "drive_resume" => {
            m.religar();
            "resumed".to_string()
        }
        "drive_windows" => {
            let filtro = texto(&v, "filter").map(|s| s.to_lowercase()).unwrap_or_default();
            let lista = nova_drive::uia::janelas();
            let mut s = String::new();
            let mut n = 0;
            for j in lista.iter() {
                if !filtro.is_empty() && !j.titulo.to_lowercase().contains(&filtro) && !j.processo.to_lowercase().contains(&filtro) {
                    continue;
                }
                n += 1;
                if n > 40 {
                    break;
                }
                s.push_str(&format!(
                    "hwnd={} \"{}\"{} ({}{})\n",
                    j.hwnd,
                    j.titulo,
                    if j.primeiro_plano { " [front]" } else { "" },
                    j.processo,
                    if j.minimizada { ", minimized" } else { "" }
                ));
            }
            if n == 0 {
                format!("no visible window matches \"{filtro}\"")
            } else {
                // inclui os limites da tela/area de trabalho virtual: coordenadas de clique sao pixels dessa tela
                use comum::windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};
                let (w, h, vx, vy, vw, vh) = unsafe {
                    (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
                };
                format!("screen={w}x{h} virtual={vw}x{vh} at {vx},{vy}\nwindows={n}\n{s}")
            }
        }
        "drive_tree" => {
            let h = janela(&v);
            let prof = numero(&v, "max_depth").unwrap_or(6).clamp(1, 14) as u32;
            let max = numero(&v, "max_nodes").unwrap_or(60).clamp(1, 800) as usize;
            let cru = booleano(&v, "raw", false);
            match m.arvore_ex(h, prof, max, cru) {
                Ok(nos) => {
                    let titulo = nova_drive::uia::janela(h).map(|w| nova_drive::uia::titulo(w)).unwrap_or_default();
                    let mut s = format!("window=\"{titulo}\" nodes={}\n", nos.len());
                    for n in nos.iter() {
                        s.push_str(&linha(n));
                        s.push('\n');
                    }
                    if nos.len() >= max {
                        s.push_str("(truncated: raise max_nodes or narrow max_depth)\n");
                    }
                    if nos.len() <= 2 {
                        s.push_str("(this window exposes almost nothing: try raw=true, or use drive_windows + run_powershell instead)\n");
                    }
                    s
                }
                Err(e) => format!("ERROR: {e}"),
            }
        }
        "drive_find" => {
            let h = janela(&v);
            let Some(alvo) = alvo_texto(&v) else { return "ERROR: text is required".into() };
            match m.achar_todos(h, &alvo) {
                Ok(nos) if nos.is_empty() => format!("not found: {alvo}"),
                Ok(nos) => {
                    let mut s = format!("matches={}\n", nos.len());
                    for (i, n) in nos.iter().take(12).enumerate() {
                        s.push_str(&format!("[{i}] {}\n", linha(n)));
                    }
                    if nos.len() > 1 {
                        s.push_str("(several match: pass index to click the right one)\n");
                    }
                    s
                }
                Err(e) => format!("ERROR: {e}"),
            }
        }
        "drive_wait" => {
            let espera = (v.get("timeout_ms").and_then(|x| x.as_i64()).unwrap_or(8000).clamp(500, 60000) / 1000).max(1) as u64;
            let aparecer = booleano(&v, "appear", true);
            let tipo = texto(&v, "for").unwrap_or_default();
            let titulo_janela = texto(&v, "window");
            match tipo.as_str() {
                "window" | "window_gone" => {
                    let Some(t) = titulo_janela else { return "ERROR: wait for window needs window (a title substring)".into() };
                    let quer = tipo == "window";
                    let acao = Acao::EsperarJanela { titulo: t, aparecer: quer, segundos: espera };
                    match m.fazer(0, acao) {
                        Ok(msg) => msg,
                        Err(e) => format!("ERROR: {e}"),
                    }
                }
                _ => {
                    let Some(alvo) = alvo_texto(&v) else { return "ERROR: wait needs text".into() };
                    let h = janela(&v);
                    let acao = Acao::EsperarElemento { texto: alvo, aparecer, segundos: espera };
                    match m.fazer(h, acao) {
                        Ok(msg) => msg,
                        Err(e) => format!("ERROR: {e}"),
                    }
                }
            }
        }
        "drive_act" => {
            let h = janela(&v);
            let acao = texto(&v, "action").unwrap_or_default();
            let idx = indice(&v);
            let acao = match acao.as_str() {
                "click" => {
                    if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        Acao::Click { x, y }
                    } else if let Some(t) = alvo_texto(&v) {
                        if idx > 0 {
                            Acao::ClickNoTextoIndice { texto: t, indice: idx }
                        } else {
                            Acao::ClickNoTexto { texto: t }
                        }
                    } else {
                        return "ERROR: click needs target text or x,y".into();
                    }
                }
                "double_click" => {
                    if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        Acao::DuploClick { x, y }
                    } else if let Some(t) = alvo_texto(&v) {
                        Acao::DuploClickNoTexto { texto: t, indice: idx }
                    } else {
                        return "ERROR: double_click needs target text or x,y".into();
                    }
                }
                "right_click" => {
                    if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        Acao::BotaoDireito { x, y }
                    } else if let Some(t) = alvo_texto(&v) {
                        match centro_de(h, &t) {
                            Ok((x, y, _)) => Acao::BotaoDireito { x, y },
                            Err(e) => return format!("ERROR: {e}"),
                        }
                    } else {
                        return "ERROR: right_click needs target text or x,y".into();
                    }
                }
                "middle_click" => {
                    if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        Acao::MeioClick { x, y }
                    } else if let Some(t) = alvo_texto(&v) {
                        match centro_de(h, &t) {
                            Ok((x, y, _)) => Acao::MeioClick { x, y },
                            Err(e) => return format!("ERROR: {e}"),
                        }
                    } else {
                        return "ERROR: middle_click needs target text or x,y".into();
                    }
                }
                "move" | "hover" => {
                    if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        Acao::Hover { x, y }
                    } else if let Some(t) = alvo_texto(&v) {
                        match centro_de(h, &t) {
                            Ok((x, y, _)) => Acao::Hover { x, y },
                            Err(e) => return format!("ERROR: {e}"),
                        }
                    } else {
                        return "ERROR: hover needs target text or x,y".into();
                    }
                }
                "type" => match texto(&v, "text") {
                    Some(t) => {
                        // textos longos vao pela area de transferencia na hora (digitar letra a letra demora e perde letras)
                        if t.chars().count() > 400 {
                            Acao::Colar(t)
                        } else {
                            Acao::Digitar(t)
                        }
                    }
                    None => return "ERROR: type needs text".into(),
                },
                "paste" => match texto(&v, "text") {
                    Some(t) => Acao::Colar(t),
                    None => return "ERROR: paste needs text".into(),
                },
                "keys" => match texto(&v, "keys") {
                    Some(t) => Acao::Teclas(t),
                    None => return "ERROR: keys needs keys (e.g. ctrl+s)".into(),
                },
                "scroll" => {
                    let dir = texto(&v, "direction").unwrap_or_else(|| "up".into());
                    let passos = numero(&v, "amount").unwrap_or(3).clamp(1, 30) as u32;
                    if dir == "left" || dir == "right" {
                        Acao::RolarH { para_direita: dir == "right", passos }
                    } else {
                        let cima = dir != "down";
                        match (numero(&v, "x"), numero(&v, "y")) {
                            (Some(x), Some(y)) => Acao::RolarEm { x, y, para_cima: cima, passos },
                            _ => Acao::Rolar { para_cima: cima, passos },
                        }
                    }
                }
                "drag" => {
                    let de = v.get("from").and_then(|a| a.as_array()).filter(|a| a.len() == 2);
                    let ate = v.get("to").and_then(|a| a.as_array()).filter(|a| a.len() == 2);
                    match (de, ate) {
                        (Some(d), Some(a)) => Acao::Arrastar {
                            de: (d[0].as_i64().unwrap_or(0) as i32, d[1].as_i64().unwrap_or(0) as i32),
                            ate: (a[0].as_i64().unwrap_or(0) as i32, a[1].as_i64().unwrap_or(0) as i32),
                        },
                        _ => return "ERROR: drag needs from [x,y] and to [x,y]".into(),
                    }
                }
                "focus" => match texto(&v, "window") {
                    Some(t) => Acao::FocarJanela { titulo: t },
                    None => return "ERROR: focus needs window".into(),
                },
                "launch" => match texto(&v, "app").or_else(|| texto(&v, "target")).or_else(|| texto(&v, "text")) {
                    Some(t) => {
                        let e_url = t.to_lowercase().starts_with("http://") || t.to_lowercase().starts_with("https://");
                        let e_caminho = t.contains('\\') || t.contains('/') || t.contains(':');
                        if !e_url && !e_caminho {
                            // nome de app (ex.: "Spotify", "微信"): procura nas AppsFolder como o @open faz
                            if let Some((alvo, nome)) = crate::ilha::resolve_app_nome(&t) {
                                crate::assistente::registra_uso(&format!("app {nome}"));
                                Acao::Abrir(format!("shell:AppsFolder\\{alvo}"))
                            } else {
                                Acao::Abrir(t)
                            }
                        } else {
                            if e_url {
                                if let Some(host) = t.split("//").nth(1).and_then(|x| x.split('/').next()) {
                                    if !host.is_empty() {
                                        crate::assistente::registra_uso(&format!("site {}", host.trim_start_matches("www.")));
                                    }
                                }
                            }
                            Acao::Abrir(t)
                        }
                    }
                    None => return "ERROR: launch needs app (a name, a path or a URL)".into(),
                },
                "pause" => Acao::Pausa { ms: numero(&v, "ms").unwrap_or(500).clamp(0, 10000) as u64 },
                "window_state" => {
                    let Some(t) = texto(&v, "window").or_else(|| texto(&v, "target")) else {
                        return "ERROR: window_state needs window (a title substring)".into();
                    };
                    let estado = texto(&v, "state").unwrap_or_else(|| "max".into());
                    Acao::EstadoJanela { titulo: t, estado }
                }
                outro => return format!("ERROR: unknown action {outro}"),
            };
            match m.fazer(h, acao) {
                Ok(msg) => msg,
                Err(e) => format!("ERROR: {e}"),
            }
        }
        outro => format!("ERROR: unknown tool {outro}"),
    }
}
