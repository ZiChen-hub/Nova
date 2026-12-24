//! O modo em tempo real do Jarvis ("Live"): o microfone e a tela vao em fluxo continuo para um modelo
//! de tempo real (Gemini Live; OpenAI Realtime entra pela mesma interface) e as acoes que ele pede sao
//! executadas na hora. Nada aqui roda sozinho: sem chave, sem modelo escolhido ou sem a opcao ligada,
//! `iniciar` devolve erro e o Jarvis segue no modo de ferramentas normal.
//!
//! Protocolo (Gemini): `BidiGenerateContent` por WebSocket: setup, depois realtimeInput com
//! audio/pcm a 16 kHz e image/jpeg, e as respostas chegam como serverContent (texto) e toolCall.

pub mod audio;
pub mod frame;
pub mod gemini;
pub mod ws;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// quem recebe o que o modelo diz e executa o que ele pede (o Shell liga no nova-drive)
pub trait Brain: Send + Sync {
    /// texto do modelo (legenda do que ele está falando, ou a transcrição do que a pessoa disse)
    fn texto(&self, t: &str);
    /// executa uma ferramenta e devolve o resultado para o modelo
    fn ferramenta(&self, nome: &str, args: &str) -> String;
    /// avisos de estado ("connected", "interrupted", "closed"...), opcional
    fn estado(&self, _s: &str) {}
    /// um pedaço de áudio da resposta (PCM16 mono, a `taxa` Hz): quem chama toca na hora, sem esperar a frase toda
    fn audio(&self, _pcm: &[u8], _taxa: u32) {}
    /// a pessoa falou por cima: calar o que está tocando na hora (o modelo já parou de gerar)
    fn interrompido(&self) {}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provedor {
    Gemini,
    OpenAi,
}

impl Provedor {
    pub fn de_codigo(s: &str) -> Self {
        match s.trim() {
            "openai" | "1" => Provedor::OpenAi,
            _ => Provedor::Gemini,
        }
    }
    pub fn codigo(self) -> &'static str {
        match self {
            Provedor::Gemini => "gemini",
            Provedor::OpenAi => "openai",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub provedor: Provedor,
    pub chave: String,
    pub modelo: String,
    /// quadros por segundo enviados da tela (1 a 4)
    pub fps: u32,
    /// instrucoes do sistema (personalidade do Jarvis)
    pub sistema: String,
    /// a voz da resposta falada (prebuiltVoiceConfig do Gemini Live; vazio = a do serviço)
    pub voz: String,
}

impl Config {
    /// o endereco do WebSocket do provedor
    pub fn url(&self) -> String {
        match self.provedor {
            Provedor::Gemini => format!(
                "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key={}",
                self.chave.trim()
            ),
            Provedor::OpenAi => format!("wss://api.openai.com/v1/realtime?model={}", self.modelo.trim()),
        }
    }
    /// cabecalhos extras (o OpenAI Realtime usa Authorization; o Gemini leva a chave na URL)
    pub fn cabecalhos(&self) -> String {
        match self.provedor {
            Provedor::Gemini => String::new(),
            Provedor::OpenAi => format!("Authorization: Bearer {}\r\nOpenAI-Beta: realtime=v1\r\n", self.chave.trim()),
        }
    }
    /// o primeiro quadro do protocolo (o setup)
    pub fn setup(&self) -> String {
        gemini::setup(self)
    }
}

/// o que as threads de captura mandam para a thread do WebSocket
enum Fluxo {
    Audio(Vec<u8>),
    Quadro(Vec<u8>),
    Texto(String),
    Fim,
}

pub struct Handle {
    parar: Arc<AtomicBool>,
    erro: Arc<Mutex<Option<String>>>,
    vivo: Arc<AtomicBool>,
    tx: Sender<Fluxo>,
}

impl Handle {
    pub fn parar(&self) {
        self.parar.store(true, Ordering::SeqCst);
    }
    pub fn parado(&self) -> bool {
        self.parar.load(Ordering::SeqCst)
    }
    /// a sessao ainda esta de pe?
    pub fn vivo(&self) -> bool {
        self.vivo.load(Ordering::SeqCst) && !self.parar.load(Ordering::SeqCst)
    }
    pub fn erro(&self) -> Option<String> {
        self.erro.lock().ok().and_then(|e| e.clone())
    }
    /// manda uma frase escrita no meio da sessão (o mesmo microfone, sem falar)
    pub fn texto(&self, t: &str) {
        let _ = self.tx.send(Fluxo::Texto(t.to_string()));
    }
}

/// abre a sessao de tempo real. Devolve erro se faltar chave, se a conexao falhar ou se o setup for
/// recusado (assim o Jarvis sabe que deve continuar no modo normal).
pub fn iniciar(cfg: Config, brain: Arc<dyn Brain>) -> Result<Handle, String> {
    if cfg.provedor != Provedor::Gemini {
        return Err("OpenAI Realtime is not wired yet: choose Gemini Live in Settings > Siri > Realtime".into());
    }
    if cfg.chave.trim().is_empty() {
        return Err("no API key for the realtime mode: paste one in Settings > Siri > Realtime".into());
    }
    let ws = ws::Ws::conectar(&cfg.url(), &cfg.cabecalhos())?;
    ws.enviar_texto(&cfg.setup())?;
    // o servidor confirma o setup: a primeira mensagem precisa ser setupComplete (Gemini)
    let (primeira, _) = match ws.receber_com_limite(Duration::from_secs(20)) {
        Ok(v) => v,
        Err(e) => {
            let _ = ws.fechar();
            return Err(format!("the realtime service did not answer the setup: {e}"));
        }
    };
    let texto = String::from_utf8_lossy(&primeira);
    if texto.contains("error") || texto.contains("\"code\"") {
        let _ = ws.fechar();
        return Err(format!("the realtime service refused the setup: {}", resumo(&texto)));
    }

    let parar = Arc::new(AtomicBool::new(false));
    let erro = Arc::new(Mutex::new(None));
    let vivo = Arc::new(AtomicBool::new(true));
    let (tx, rx): (Sender<Fluxo>, Receiver<Fluxo>) = channel();

    // microfone
    {
        let tx = tx.clone();
        let parar = parar.clone();
        match audio::iniciar(tx, parar.clone()) {
            Ok(()) => {}
            Err(e) => {
                let _ = ws.fechar();
                return Err(format!("microphone: {e}"));
            }
        }
        let _ = parar;
    }
    // tela
    {
        let tx = tx.clone();
        let parar = parar.clone();
        let fps = cfg.fps.clamp(1, 4);
        frame::iniciar(tx, parar, fps);
    }
    brain.estado("connected");

    let (parar2, erro2, vivo2) = (parar.clone(), erro.clone(), vivo.clone());
    std::thread::spawn(move || {
        let sessao = Sessao { ws, brain, cfg, parar: parar2.clone(), rx };
        let motivo = sessao.rodar();
        if let Some(e) = motivo {
            if !parar2.load(Ordering::SeqCst) {
                if let Ok(mut g) = erro2.lock() {
                    *g = Some(e);
                }
            }
        }
        vivo2.store(false, Ordering::SeqCst);
        parar2.store(true, Ordering::SeqCst);
    });

    Ok(Handle { parar, erro, vivo, tx })
}

struct Sessao {
    ws: ws::Ws,
    brain: Arc<dyn Brain>,
    cfg: Config,
    parar: Arc<AtomicBool>,
    rx: Receiver<Fluxo>,
}

impl Sessao {
    fn rodar(self) -> Option<String> {
        let mut ultimo_quadro = Instant::now();
        let intervalo = Duration::from_millis((1000 / self.cfg.fps.clamp(1, 4)) as u64);
        loop {
            if self.parar.load(Ordering::SeqCst) {
                let _ = self.ws.fechar();
                return None;
            }
            // 1) manda o que as capturas produziram desde a ultima volta
            while let Ok(f) = self.rx.try_recv() {
                let msg = match f {
                    Fluxo::Audio(pcm) => gemini::audio(&self.cfg, &pcm),
                    Fluxo::Quadro(jpg) => {
                        if ultimo_quadro.elapsed() < intervalo {
                            continue;
                        }
                        ultimo_quadro = Instant::now();
                        gemini::quadro(&self.cfg, &jpg)
                    }
                    Fluxo::Texto(t) => gemini::texto(&self.cfg, &t),
                    Fluxo::Fim => {
                        let _ = self.ws.fechar();
                        return None;
                    }
                };
                if let Err(e) = self.ws.enviar_texto(&msg) {
                    return Some(format!("send failed: {e}"));
                }
            }
            // 2) le o que o modelo respondeu (com limite curto, para nao travar o audio)
            match self.ws.receber_com_limite(Duration::from_millis(60)) {
                Ok((dados, _binario)) => {
                    let texto = String::from_utf8_lossy(&dados).to_string();
                    if let Err(e) = self.trata(&texto) {
                        return Some(e);
                    }
                }
                Err(_) => {}
            }
        }
    }

    fn trata(&self, texto: &str) -> Result<(), String> {
        if let Some(resp) = gemini::tool_response(&self.cfg, texto, self.brain.as_ref()) {
            self.ws.enviar_texto(&resp)?;
        }
        // a voz da resposta chega em pedaços: toca na hora (o Jarvis fala enquanto o modelo ainda gera)
        for (pcm, taxa) in gemini::audio_parts(&self.cfg, texto) {
            self.brain.audio(&pcm, taxa);
        }
        // legendas: o que a pessoa falou e o que o Jarvis está falando
        for (quem, t) in gemini::transcricoes(&self.cfg, texto) {
            let _ = quem;
            self.brain.texto(&t);
        }
        for t in gemini::textos(&self.cfg, texto) {
            self.brain.texto(&t);
        }
        if texto.contains("\"interrupted\"") {
            self.brain.interrompido(); // falou por cima: para o áudio agora
            self.brain.estado("interrupted");
        }
        if texto.contains("\"goAway\"") {
            self.brain.estado("go_away");
        }
        if texto.contains("\"turnComplete\"") {
            self.brain.estado("turn_complete");
        }
        Ok(())
    }
}

fn resumo(s: &str) -> String {
    let t = s.trim();
    let t: String = t.chars().take(300).collect();
    t.replace('\n', " ")
}

// ---- base64 (os dois provedores mandam audio e imagem em base64)
const ALFABETO: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(dados: &[u8]) -> String {
    let mut saida = String::with_capacity((dados.len() + 2) / 3 * 4);
    for pedaco in dados.chunks(3) {
        let b = [pedaco[0], *pedaco.get(1).unwrap_or(&0), *pedaco.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        saida.push(ALFABETO[((n >> 18) & 63) as usize] as char);
        saida.push(ALFABETO[((n >> 12) & 63) as usize] as char);
        saida.push(if pedaco.len() > 1 { ALFABETO[((n >> 6) & 63) as usize] as char } else { '=' });
        saida.push(if pedaco.len() > 2 { ALFABETO[(n & 63) as usize] as char } else { '=' });
    }
    saida
}

/// o caminho de volta: o áudio da resposta chega em base64
pub fn de_base64(t: &str) -> Vec<u8> {
    let mut saida = Vec::with_capacity(t.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for c in t.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            saida.push(((acc >> bits) & 0xff) as u8);
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn base64_do_rfc() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn de_base64_volta_ao_original() {
        for n in [0usize, 1, 2, 3, 4, 17, 3000] {
            let dados: Vec<u8> = (0..n).map(|i| (i * 37 % 251) as u8).collect();
            assert_eq!(de_base64(&base64(&dados)), dados, "n={n}");
        }
        assert_eq!(de_base64("Zm9vYmFy"), b"foobar");
    }

    #[test]
    fn sem_chave_nao_abre() {
        let cfg = Config { provedor: Provedor::Gemini, chave: String::new(), modelo: "m".into(), fps: 1, sistema: String::new(), voz: String::new() };
        struct B;
        impl Brain for B {
            fn texto(&self, _t: &str) {}
            fn ferramenta(&self, _n: &str, _a: &str) -> String { "no".into() }
        }
        let e = match iniciar(cfg, Arc::new(B)) {
            Ok(_) => panic!("a session opened without a key"),
            Err(e) => e,
        };
        assert!(e.contains("no API key"), "{e}");
    }
}
