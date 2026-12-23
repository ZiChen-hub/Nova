//! O braco do Jarvis no Windows: le a tela pela UI Automation e mexe no mouse e no teclado de verdade,
//! pelo motor `nova-drive` (desenho herdado do Freefall, MIT). Antes de uma acao de risco o Nova
//! pergunta na hora, num dialogo modal do proprio Shell; Esc duas vezes para tudo.
//!
//! As ferramentas que o modelo ve (siri_agente_api.rs): drive_state, drive_tree, drive_find,
//! drive_act, drive_resume.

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

fn janela(v: &serde_json::Value) -> isize {
    match texto(v, "window").as_deref() {
        None | Some("foreground") | Some("screen") | Some("") => 0,
        Some(t) => nova_drive::uia::achar_janela(t).map(|h| h.0 as isize).unwrap_or(0),
    }
}

fn linha(n: &nova_drive::No) -> String {
    let mut s = format!("e{} {} \"{}\" {},{} {}x{}", n.id, n.papel, n.nome, n.x, n.y, n.largura, n.altura);
    if n.senha {
        s.push_str(" [password]");
    } else if let Some(v) = &n.valor {
        s.push_str(&format!(" = \"{v}\""));
    }
    if n.clicavel {
        s.push_str(" *");
    }
    s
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
            format!("state={estado}")
        }
        "drive_resume" => {
            m.religar();
            "resumed".to_string()
        }
        "drive_tree" => {
            let h = janela(&v);
            let prof = numero(&v, "max_depth").unwrap_or(6).clamp(1, 12) as u32;
            let max = numero(&v, "max_nodes").unwrap_or(60).clamp(1, 300) as usize;
            match m.arvore(h, prof, max) {
                Ok(nos) => {
                    let titulo = nova_drive::uia::janela(h).map(|w| nova_drive::uia::titulo(w)).unwrap_or_default();
                    let mut s = format!("window=\"{titulo}\" nodes={}\n", nos.len());
                    for n in nos.iter() {
                        s.push_str(&linha(n));
                        s.push('\n');
                    }
                    s
                }
                Err(e) => format!("ERROR: {e}"),
            }
        }
        "drive_find" => {
            let h = janela(&v);
            let Some(alvo) = texto(&v, "text") else { return "ERROR: text is required".into() };
            match m.achar(h, &alvo) {
                Ok(Some(n)) => linha(&n),
                Ok(None) => format!("not found: {alvo}"),
                Err(e) => format!("ERROR: {e}"),
            }
        }
        "drive_act" => {
            let h = janela(&v);
            let acao = texto(&v, "action").unwrap_or_default();
            let acao = match acao.as_str() {
                "click" => {
                    if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        Acao::Click { x, y }
                    } else if let Some(t) = texto(&v, "target") {
                        Acao::ClickNoTexto { texto: t }
                    } else {
                        return "ERROR: click needs target text or x,y".into();
                    }
                }
                "double_click" => match (numero(&v, "x"), numero(&v, "y")) {
                    (Some(x), Some(y)) => Acao::DuploClick { x, y },
                    _ => match texto(&v, "target") {
                        Some(t) => Acao::ClickNoTexto { texto: t },
                        None => return "ERROR: double_click needs target text or x,y".into(),
                    },
                },
                "right_click" => match (numero(&v, "x"), numero(&v, "y")) {
                    (Some(x), Some(y)) => Acao::BotaoDireito { x, y },
                    _ => return "ERROR: right_click needs x,y".into(),
                },
                "type" => match texto(&v, "text") {
                    Some(t) => Acao::Digitar(t),
                    None => return "ERROR: type needs text".into(),
                },
                "keys" => match texto(&v, "keys") {
                    Some(t) => Acao::Teclas(t),
                    None => return "ERROR: keys needs keys (e.g. ctrl+s)".into(),
                },
                "scroll" => Acao::Rolar {
                    para_cima: texto(&v, "direction").as_deref() != Some("down"),
                    passos: numero(&v, "amount").unwrap_or(3).clamp(1, 30) as u32,
                },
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
