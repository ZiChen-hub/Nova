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
    MeioClick { x: i32, y: i32 },
    /// so passa o ponteiro e para (menus que abrem ao passar, dicas)
    Hover { x: i32, y: i32 },
    /// move o ponteiro sem esperar hover
    Mover { x: i32, y: i32 },
    /// pressiona um botao do mouse e segura (para drag/框选 em etapas)
    BotaoAbaixo(input::Botao),
    /// solta um botao segurado
    BotaoAcima(input::Botao),
    Digitar(String),
    /// escreve pelo teclado; texto longo vai pela area de transferencia (Ctrl+V) porque digitar 500
    /// letras uma a uma levaria 8 segundos e alguns apps perdem letras no caminho
    Colar(String),
    Teclas(String),
    Rolar { para_cima: bool, passos: u32 },
    /// rola com o ponteiro em x,y (listas e paineis que so rolam sob o cursor)
    RolarEm { x: i32, y: i32, para_cima: bool, passos: u32 },
    /// rolagem horizontal (para a direita = conteudo anda para a esquerda)
    RolarH { para_direita: bool, passos: u32 },
    Arrastar { de: (i32, i32), ate: (i32, i32), modo: Option<String>, espera_ms: u64 },
    FocarJanela { titulo: String },
    /// clica no elemento achado pelo texto (UI Automation primeiro, coordenada depois)
    ClickNoTexto { texto: String },
    /// como o anterior, mas escolhendo qual dos que casam (0 = o primeiro)
    ClickNoTextoIndice { texto: String, indice: usize },
    /// duplo clique no elemento achado pelo texto (abre item de lista, renomeia arquivo)
    DuploClickNoTexto { texto: String, indice: usize },
    /// abre um app, arquivo, pasta ou URL pelo shell do Windows
    Abrir(String),
    /// maximiza, minimiza, restaura ou fecha uma janela pelo titulo
    EstadoJanela { titulo: String, estado: String },
    /// espera um elemento aparecer/sumir (depois de um clique que carrega)
    EsperarElemento { texto: String, aparecer: bool, segundos: u64 },
    /// espera uma janela aparecer/sumir (abrir app, fechar dialogo)
    EsperarJanela { titulo: String, aparecer: bool, segundos: u64 },
    /// pausa curta (deixar a interface assentar)
    Pausa { ms: u64 },
    /// segura teclas (ex.: "ctrl", "shift", "alt") ate `Soltar` — para selecionar varios itens, etc.
    Segurar(String),
    /// solta teclas seguradas por `Segurar`
    Soltar(String),
}

/// um no da arvore de acessibilidade
#[derive(Debug, Clone)]
pub struct No {
    pub nivel: u32,
    pub id: usize,
    pub papel: String,
    pub nome: String,
    pub valor: Option<String>,
    pub a_id: String,
    pub classe: String,
    pub x: i32,
    pub y: i32,
    pub largura: i32,
    pub altura: i32,
    pub senha: bool,
    pub clicavel: bool,
    pub habilitado: bool,
    pub focado: bool,
    pub selecionado: bool,
    /// fora da area visivel (precisa rolar antes de clicar)
    pub fora_da_tela: bool,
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

    /// a pessoa retomou (novo pedido ou "continue"): limpa tambem a parada do Esc duplo
    pub fn retomar(&self) {
        hooks::retomar();
    }

    pub fn soltar_tudo(&self) {
        input::soltar_tudo();
    }

    /// pergunta à pessoa antes de uma ação de risco, com o mesmo diálogo da trava. Serve para o clique por
    /// coordenada que veio de um texto lido pelo OCR (fora da UI Automation, a trava não vê o nome do controle).
    pub fn confirmar(&self, detalhe: &str) -> bool {
        self.consent.pedir(Risco::Grave, detalhe)
    }

    /// arvore da janela (hwnd 0 = primeiro plano)
    pub fn arvore(&self, hwnd: isize, profundidade: u32, max_nos: usize) -> Result<Vec<No>, String> {
        let h = uia::janela(hwnd)?;
        uia::arvore(h, profundidade, max_nos)
    }

    /// arvore com a visao crua (RawView) e, opcionalmente, so o que esta na tela
    pub fn arvore_ex(&self, hwnd: isize, profundidade: u32, max_nos: usize, cru: bool) -> Result<Vec<No>, String> {
        let h = uia::janela(hwnd)?;
        uia::arvore_ex(h, profundidade, max_nos, cru)
    }

    /// todos os elementos que casam com o texto (nome, valor, AutomationId ou classe)
    pub fn achar_todos(&self, hwnd: isize, texto: &str) -> Result<Vec<No>, String> {
        let h = uia::janela(hwnd)?;
        uia::achar_todos(h, texto)
    }

    /// acha o primeiro elemento com esse texto
    pub fn achar(&self, hwnd: isize, texto: &str) -> Result<Option<No>, String> {
        let h = uia::janela(hwnd)?;
        uia::achar(h, texto)
    }

    /// antes de clicar/digitar por coordenada: a janela alvo ainda esta na frente? Se nao, tenta trazer
    /// uma vez; se nao der, recusa (um clique em coordenada num app trocado atinge a coisa errada)
    fn garantir_janela(&self, hwnd: isize) -> Result<(), String> {
        if hwnd == 0 {
            return Ok(());
        }
        let h = uia::janela(hwnd)?;
        let frente = unsafe { comum::windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        if frente == h {
            return Ok(());
        }
        // a janela pedida pode ser filha de outra: vale se o primeiro plano for o pai
        let raiz_frente = unsafe { comum::windows::Win32::UI::WindowsAndMessaging::GetAncestor(frente, comum::windows::Win32::UI::WindowsAndMessaging::GA_ROOT) };
        let raiz_alvo = unsafe { comum::windows::Win32::UI::WindowsAndMessaging::GetAncestor(h, comum::windows::Win32::UI::WindowsAndMessaging::GA_ROOT) };
        if !raiz_frente.0.is_null() && raiz_frente == raiz_alvo {
            return Ok(());
        }
        uia::focar(h)?;
        Ok(())
    }

    /// executa uma acao, passando pela trava de seguranca
    pub fn fazer(&self, hwnd: isize, acao: Acao) -> Result<String, String> {
        if self.parado() {
            return Err("STOPPED: the user pressed Esc twice. Ask them to start a new session.".into());
        }
        if self.pausado() {
            return Err("PAUSED: the user is using the mouse or keyboard. Wait until they stop and retry.".into());
        }
        // risco: pede confirmacao antes (o modelo nunca decide sozinho). Um clique por coordenada tambem
        // passa pela trava: o nome do controle sob o ponto decide (o botao "Delete" nao e um ponto anonimo)
        let mut risco = safety::risco_da(&acao);
        let mut detalhe = safety::descrever(&acao);
        if risco == Risco::Nenhum {
            if let Acao::Click { x, y } | Acao::DuploClick { x, y } | Acao::BotaoDireito { x, y } | Acao::MeioClick { x, y } = &acao {
                // o controle sob o ponto: na janela pedida (mais confiavel) ou na tela
                let sob = match uia::janela(hwnd).ok().and_then(|h| uia::elemento_em_janela(h, *x, *y)) {
                    Some(n) => Some(n),
                    None => uia::elemento_em(*x, *y),
                };
                if let Some(no) = sob {
                    if safety::risco_do_texto(&no.nome) == Risco::Grave {
                        risco = Risco::Grave;
                        detalhe = format!("click \"{}\" at {x},{y}", no.nome);
                    }
                }
            }
        }
        if risco != Risco::Nenhum && !self.consent.pedir(risco, &detalhe) {
            return Ok(format!("NOT RUN: the user refused this action ({detalhe})."));
        }
        // coordenadas e digitacao so valem com a janela certa na frente
        match &acao {
            Acao::Click { .. } | Acao::DuploClick { .. } | Acao::BotaoDireito { .. } | Acao::MeioClick { .. } | Acao::Hover { .. } | Acao::Mover { .. } | Acao::RolarEm { .. } | Acao::Arrastar { .. } | Acao::BotaoAbaixo(_) | Acao::BotaoAcima(_) => {
                self.garantir_janela(hwnd)?
            }
            Acao::Digitar(_) | Acao::Colar(_) | Acao::Teclas(_) | Acao::Segurar(_) | Acao::Soltar(_) => {
                if hwnd != 0 {
                    self.garantir_janela(hwnd)?
                }
            }
            _ => {}
        }
        match acao {
            Acao::Click { x, y } => input::click(x, y, input::Botao::Esquerdo, 1),
            Acao::DuploClick { x, y } => input::click(x, y, input::Botao::Esquerdo, 2),
            Acao::BotaoDireito { x, y } => input::click(x, y, input::Botao::Direito, 1),
            Acao::MeioClick { x, y } => input::click(x, y, input::Botao::Meio, 1),
            Acao::Hover { x, y } => input::hover(x, y),
            Acao::Mover { x, y } => input::mover(x, y).map(|_| format!("moved to {x},{y}")),
            Acao::BotaoAbaixo(b) => input::botao_abaixo(b),
            Acao::BotaoAcima(b) => input::botao_acima(b),
            Acao::Digitar(t) => input::digitar(&t),
            Acao::Colar(t) => input::colar(&t),
            Acao::Teclas(t) => input::teclas(&t),
            Acao::Segurar(t) => input::segurar(&t),
            Acao::Soltar(t) => input::soltar(&t),
            Acao::Rolar { para_cima, passos } => input::rolar(para_cima, passos),
            Acao::RolarEm { x, y, para_cima, passos } => input::rolar_em(x, y, para_cima, passos),
            Acao::RolarH { para_direita, passos } => input::rolar_h(para_direita, passos),
            Acao::Arrastar { de, ate, modo, espera_ms } => input::arrastar_ex(de, ate, modo.as_deref(), espera_ms),
            Acao::FocarJanela { titulo } => {
                let h = uia::achar_janela(&titulo).ok_or_else(|| format!("no window titled {titulo}"))?;
                uia::focar(h)?;
                let total = uia::achar_janelas(&titulo).len();
                Ok(if total > 1 { format!("focused \"{titulo}\" ({total} windows match this title)") } else { format!("focused {titulo}") })
            }
            Acao::ClickNoTexto { texto } => {
                let h = uia::janela(hwnd)?;
                let todos = uia::achar_todos(h, &texto)?;
                if todos.is_empty() {
                    return Err(format!("nothing named {texto} on screen"));
                }
                let no = &todos[0];
                let _ = no;
                let r = uia::ativar(h, &texto, 0, 1)?;
                Ok(if todos.len() > 1 { format!("{r}; note: {} controls match \"{texto}\" (the first one was used, use index to pick another)", todos.len()) } else { r })
            }
            Acao::ClickNoTextoIndice { texto, indice } => {
                let h = uia::janela(hwnd)?;
                let todos = uia::achar_todos(h, &texto)?;
                if todos.len() <= indice {
                    return Err(format!("only {} controls match \"{texto}\" (index {indice} does not exist)", todos.len()));
                }
                uia::ativar(h, &texto, indice, 1)
            }
            Acao::DuploClickNoTexto { texto, indice } => {
                let h = uia::janela(hwnd)?;
                let todos = uia::achar_todos(h, &texto)?;
                if todos.len() <= indice {
                    return Err(format!("only {} controls match \"{texto}\" (index {indice} does not exist)", todos.len()));
                }
                uia::ativar(h, &texto, indice, 2)
            }
            Acao::Abrir(alvo) => input::abrir(&alvo),
            Acao::EstadoJanela { titulo, estado } => uia::estado_janela(&titulo, &estado),
            Acao::EsperarElemento { texto, aparecer, segundos } => {
                let h = uia::janela(hwnd)?;
                let no = uia::esperar_elemento(h, &texto, aparecer, segundos)?;
                Ok(if aparecer { format!("appeared: {}", no.nome) } else { no.nome })
            }
            Acao::EsperarJanela { titulo, aparecer, segundos } => {
                let h = uia::esperar_janela(&titulo, aparecer, segundos)?;
                Ok(if aparecer { format!("window appeared: {} ({})", uia::titulo(h), h.0 as isize) } else { format!("window closed: {titulo}") })
            }
            Acao::Pausa { ms } => {
                std::thread::sleep(std::time::Duration::from_millis(ms.clamp(0, 10000)));
                Ok(format!("waited {ms} ms"))
            }
        }
    }
}
