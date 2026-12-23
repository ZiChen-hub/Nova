//! O "braco" do Jarvis: le a interface pela UI Automation e opera o mouse e o teclado de verdade.
//!
//! O desenho de seguranca (marca dos eventos proprios, digitar devagar, soltar tudo no stop, Esc duas
//! vezes, tomar o controle quando a pessoa encosta no mouse) veio do Freefall (MIT, Walid Boulanouar,
//! https://github.com/walidboulanouar/freefall, clients/windows/src/keys.rs e hooks.rs). Aqui e uma
//! implementacao propria em Rust, sem o WebSocket nem o brain em Python: quem chama e o Jarvis do Nova.
#![cfg(windows)]

pub mod consent;
pub mod hooks;
pub mod input;
pub mod safety;
pub mod uia;

use std::sync::Arc;

pub use consent::{Consent, DialogoConsent, SemConsent};
pub use safety::Risco;

/// o que fazer na tela
#[derive(Debug, Clone)]
pub enum Acao {
    Click { x: i32, y: i32 },
    DuploClick { x: i32, y: i32 },
    BotaoDireito { x: i32, y: i32 },
    Digitar(String),
    Teclas(String),
    Rolar { para_cima: bool, passos: u32 },
    Arrastar { de: (i32, i32), ate: (i32, i32) },
    FocarJanela { titulo: String },
    /// clica no elemento achado pelo texto (UI Automation primeiro, coordenada depois)
    ClickNoTexto { texto: String },
}

/// um no da arvore de acessibilidade
#[derive(Debug, Clone)]
pub struct No {
    pub nivel: u32,
    pub id: usize,
    pub papel: String,
    pub nome: String,
    pub valor: Option<String>,
    pub x: i32,
    pub y: i32,
    pub largura: i32,
    pub altura: i32,
    pub senha: bool,
    pub clicavel: bool,
}

/// o motor. Um por sessao do Jarvis (o hooks precisa de um fio proprio, criado em `ligar_ganchos`).
pub struct Motor {
    consent: Arc<dyn Consent>,
}

impl Motor {
    pub fn novo(consent: Arc<dyn Consent>) -> Self {
        Self { consent }
    }

    /// instala os ganchos de teclado e mouse (Esc duas vezes, tomada de controle)
    pub fn ligar_ganchos(&self) -> Result<(), String> {
        hooks::ligar()
    }

    /// o Jarvis ainda pode agir? (Esc duas vezes desliga ate a proxima sessao)
    pub fn parado(&self) -> bool {
        hooks::parado()
    }

    /// a pessoa encostou no mouse/teclado: espera ela parar
    pub fn pausado(&self) -> bool {
        hooks::pausado()
    }

    /// limpa o estado entre duas perguntas (stop so sai com `religar`)
    pub fn religar(&self) {
        hooks::religar();
    }

    pub fn soltar_tudo(&self) {
        input::soltar_tudo();
    }

    /// arvore da janela (hwnd 0 = primeiro plano)
    pub fn arvore(&self, hwnd: isize, profundidade: u32, max_nos: usize) -> Result<Vec<No>, String> {
        let h = uia::janela(hwnd)?;
        uia::arvore(h, profundidade, max_nos)
    }

    /// acha o primeiro elemento com esse texto
    pub fn achar(&self, hwnd: isize, texto: &str) -> Result<Option<No>, String> {
        let h = uia::janela(hwnd)?;
        uia::achar(h, texto)
    }

    /// executa uma acao, passando pela trava de seguranca
    pub fn fazer(&self, hwnd: isize, acao: Acao) -> Result<String, String> {
        if self.parado() {
            return Err("STOPPED: the user pressed Esc twice. Ask them to start a new session.".into());
        }
        if self.pausado() {
            return Err("PAUSED: the user is using the mouse or keyboard. Wait until they stop and retry.".into());
        }
        // risco: pede confirmacao antes (o modelo nunca decide sozinho)
        let risco = safety::risco_da(&acao);
        if risco != Risco::Nenhum {
            let detalhe = safety::descrever(&acao);
            if !self.consent.pedir(risco, &detalhe) {
                return Ok(format!("NOT RUN: the user refused this action ({detalhe})."));
            }
        }
        match acao {
            Acao::Click { x, y } => input::click(x, y, input::Botao::Esquerdo, 1),
            Acao::DuploClick { x, y } => input::click(x, y, input::Botao::Esquerdo, 2),
            Acao::BotaoDireito { x, y } => input::click(x, y, input::Botao::Direito, 1),
            Acao::Digitar(t) => input::digitar(&t),
            Acao::Teclas(t) => input::teclas(&t),
            Acao::Rolar { para_cima, passos } => input::rolar(para_cima, passos),
            Acao::Arrastar { de, ate } => input::arrastar(de, ate),
            Acao::FocarJanela { titulo } => {
                let h = uia::achar_janela(&titulo).ok_or_else(|| format!("no window titled {titulo}"))?;
                uia::focar(h)?;
                Ok(format!("focused {titulo}"))
            }
            Acao::ClickNoTexto { texto } => {
                let h = uia::janela(hwnd)?;
                let no = uia::achar(h, &texto)?.ok_or_else(|| format!("nothing named {texto} on screen"))?;
                uia::clicar_no(h, &texto)?;
                Ok(format!("clicked {} ({}x{})", no.nome, no.x + no.largura / 2, no.y + no.altura / 2))
            }
        }
    }
}
