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
pub mod omni;
pub mod ws;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

static LOGADOR: OnceLock<Mutex<Option<Arc<dyn Fn(&str) + Send + Sync>>>> = OnceLock::new();

/// 注册日志回调（Shell 把声纹门控等诊断写进自己的 shell.log）
pub fn registra_log(f: Arc<dyn Fn(&str) + Send + Sync>) {
    let m = LOGADOR.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = m.lock() {
        *g = Some(f);
    }
}

pub(crate) fn aviso(msg: &str) {
    if let Some(a) = LOGADOR.get() {
        if let Ok(g) = a.lock() {
            if let Some(f) = g.as_ref() {
                f(msg);
            }
        }
    }
}

/// quem recebe o que o modelo diz e executa o que ele pede (o Shell liga no nova-drive)
pub trait Brain: Send + Sync {
    /// texto do modelo (legenda do que ele está falando)
    fn texto(&self, t: &str);
    /// transcrição do que a pessoa falou (legenda de entrada), separada do texto do modelo
    fn transcricao(&self, _t: &str) {}
    /// 实时输入转写的“完整快照”（豆包实时模型的 delta 是累计整句且可能修订）：界面应替换当前这句而不是继续拼接，
    /// 彻底避免“在吗在吗”这样的重复字幕/输入。默认实现按增量追加，非豆包服务不受影响。
    fn transcricao_snapshot(&self, t: &str) {
        self.transcricao(t);
    }
    /// executa uma ferramenta e devolve o resultado para o modelo
    fn ferramenta(&self, nome: &str, args: &str) -> String;
    /// 流式工具调用：模型边写 steps 数组，每出现一个完整步骤对象就调用一次（立即排队执行，不阻塞）；
    /// 返回 true 表示已接管这一步（最终结果由 `ferramenta_por_id` 汇总）。
    fn passo_stream(&self, _chave: &str, _nome: &str, _indice: usize, _passo: &str) -> bool {
        false
    }
    /// 流式工具调用的收尾：若该 call_id 已有流式执行的步骤，等待并按顺序汇总返回；否则回退到普通 `ferramenta`
    fn ferramenta_por_id(&self, _chave: &str, nome: &str, args: &str) -> String {
        self.ferramenta(nome, args)
    }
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
    /// Aliyun DashScope Qwen-Omni-Realtime (国内直连)
    Qwen,
    /// Volcengine Doubao Seeduplex / Seed-Realtime (国内直连)
    Doubao,
}

impl Provedor {
    pub fn de_codigo(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "openai" | "1" => Provedor::OpenAi,
            "qwen" | "dashscope" | "aliyun" | "bailian" | "qwen-omni" => Provedor::Qwen,
            "doubao" | "volc" | "volcengine" | "seeduplex" | "seed-realtime" => Provedor::Doubao,
            _ => Provedor::Gemini,
        }
    }
    pub fn codigo(self) -> &'static str {
        match self {
            Provedor::Gemini => "gemini",
            Provedor::OpenAi => "openai",
            Provedor::Qwen => "qwen",
            Provedor::Doubao => "doubao",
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
    /// espaco de trabalho do Aliyun Bailian (vazio = dominio geral dashscope.aliyuncs.com)
    pub workspace: String,
    /// 本地声纹白名单门控：(参考向量列表, 阈值)。None = 不过滤
    pub gate_voz: Option<(Vec<Vec<f32>>, f32)>,
    /// 半双工麦克风静音截止时间（Unix 毫秒）：助手播报/注入语音期间把麦克风改成等长静音，
    /// 避免扬声器回声被服务端当成用户新指令（导致自我打断、重复回答）
    pub mudo_ate: Option<Arc<AtomicU64>>,
    /// 实验性可插话打断：播报期间用自适应回声门限检测用户压过播放声说话，触发服务端打断
    pub barge_in: bool,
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
            Provedor::Qwen => {
                let modelo = if self.modelo.trim().is_empty() { "qwen3.5-omni-flash-realtime" } else { self.modelo.trim() };
                let host = if self.workspace.trim().is_empty() {
                    "dashscope.aliyuncs.com".to_string()
                } else {
                    format!("{}.cn-beijing.maas.aliyuncs.com", self.workspace.trim())
                };
                format!("wss://{host}/api-ws/v1/realtime?model={modelo}")
            }
            Provedor::Doubao => {
                // Doubao-Seed-Realtime-1.0 (video + audio) usa /api/v3/realtime; o Seeduplex (voz) usa /api/v3/duplex/realtime/dialogue
                if omni::doubao_seed_realtime(self) {
                    "wss://openspeech.bytedance.com/api/v3/realtime".to_string()
                } else {
                    "wss://openspeech.bytedance.com/api/v3/duplex/realtime/dialogue".to_string()
                }
            }
        }
    }
    /// cabecalhos extras (o OpenAI Realtime usa Authorization; o Gemini leva a chave na URL)
    pub fn cabecalhos(&self) -> String {
        match self.provedor {
            Provedor::Gemini => String::new(),
            Provedor::OpenAi => format!("Authorization: Bearer {}\r\nOpenAI-Beta: realtime=v1\r\n", self.chave.trim()),
            Provedor::Qwen => format!("Authorization: Bearer {}\r\n", self.chave.trim()),
            Provedor::Doubao => format!("X-Api-Key: {}\r\n", self.chave.trim()),
        }
    }
    /// o primeiro quadro do protocolo (o setup)
    pub fn setup(&self) -> String {
        match self.provedor {
            Provedor::Gemini => gemini::setup(self),
            _ => omni::setup(self),
        }
    }
}

/// o que as threads de captura mandam para a thread do WebSocket
enum Fluxo {
    Audio(Vec<u8>),
    Quadro(Vec<u8>),
    /// 区域视觉输入：一块屏幕区域单独截成放大图，立刻发给视觉模型（不走每秒一帧的节流，也不等说话）
    Vista(Vec<u8>),
    Texto(String),
    Fim,
}

#[derive(Clone)]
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
    /// 区域视觉输入：马上发送一张屏幕局部放大图（例如 zoom/see 返回的裁剪图），模型下一眼就能看清这块
    pub fn vista(&self, jpeg: &[u8]) {
        let _ = self.tx.send(Fluxo::Vista(jpeg.to_vec()));
    }
    /// injeta áudio PCM16 mono 16 kHz na entrada (teste/diagnóstico e texto falado)
    pub fn audio(&self, pcm: &[u8]) {
        let _ = self.tx.send(Fluxo::Audio(pcm.to_vec()));
    }
}

/// le mensagens ate uma que satisfaca `contem` (ou um erro do servico); limite total de tempo
fn le_setup(ws: &ws::Ws, contem: &dyn Fn(&str) -> bool, limite: Duration) -> Result<String, String> {
    let inicio = Instant::now();
    let mut ultimo = String::new();
    loop {
        let resta = limite.checked_sub(inicio.elapsed()).unwrap_or(Duration::ZERO);
        if resta.is_zero() {
            return Err(if ultimo.is_empty() { "timeout".into() } else { format!("timeout (last message: {})", resumo(&ultimo)) });
        }
        let (dados, _) = ws.receber_com_limite(resta)?;
        let texto = String::from_utf8_lossy(&dados).to_string();
        if texto.contains("error") || texto.contains("\"code\"") {
            return Err(format!("refused the setup: {}", resumo(&texto)));
        }
        if contem(&texto) {
            return Ok(texto);
        }
        ultimo = texto;
    }
}

/// erro de conexao com uma dica util quando o servico recusa a chave (o Doubao usa uma chave propria do console de voz)
fn dica_de_erro(prov: Provedor, e: &str) -> String {
    if e.contains("not granted") {
        match prov {
            Provedor::Doubao => format!("{e} — 豆包语音账号尚未开通/授权该实时服务：请到火山引擎「豆包语音控制台」开通 Seed-Realtime / Seeduplex，并确认 API Key 所属项目已授权该资源；也可以在上方改用 Qwen-Omni-Realtime"),
            _ => e.to_string(),
        }
    } else if e.contains("HTTP 401") {
        match prov {
            Provedor::Doubao => format!("{e} — 豆包语音需要「豆包语音控制台 > API Key 管理」(console.volcengine.com/speech) 创建的语音 API Key，不是火山方舟 (ark-) 的密钥；也可以在上方改用 Qwen-Omni-Realtime"),
            Provedor::Qwen => format!("{e} — 请检查阿里云百炼 API Key 是否正确（百炼控制台 > API-KEY 管理）"),
            Provedor::Gemini => format!("{e} — 请检查 Gemini API Key 是否正确（aistudio.google.com）"),
            Provedor::OpenAi => format!("{e} — 请检查 OpenAI API Key 是否正确"),
        }
    } else {
        e.to_string()
    }
}

/// abre a sessao de tempo real. Devolve erro se faltar chave, se a conexao falhar ou se o setup for
/// recusado (assim o Jarvis sabe que deve continuar no modo normal).
pub fn iniciar(cfg: Config, brain: Arc<dyn Brain>) -> Result<Handle, String> {
    if cfg.chave.trim().is_empty() {
        return Err("no API key for the realtime mode: paste one in Settings > Siri & Jarvis > Realtime".into());
    }
    let ws = match ws::Ws::conectar(&cfg.url(), &cfg.cabecalhos()) {
        Ok(w) => w,
        Err(e) => return Err(dica_de_erro(cfg.provedor, &e)),
    };
    let prepara = || -> Result<(), String> {
        match cfg.provedor {
            Provedor::Gemini => {
                // o servidor confirma o setup: a primeira mensagem precisa ser setupComplete
                ws.enviar_texto(&cfg.setup())?;
                le_setup(&ws, &|t| t.contains("setupComplete"), Duration::from_secs(20)).map(|_| ())
            }
            Provedor::Qwen => {
                // o Qwen manda session.created ao conectar; depois do session.update responde session.updated
                le_setup(&ws, &|t| t.contains("session.created"), Duration::from_secs(20)).map_err(|e| format!("no session.created: {e}"))?;
                ws.enviar_texto(&cfg.setup())?;
                le_setup(&ws, &|t| t.contains("session.updated"), Duration::from_secs(20)).map(|_| ())
            }
            Provedor::Doubao => {
                ws.enviar_texto(&cfg.setup())?;
                le_setup(&ws, &|t| t.contains("session.created"), Duration::from_secs(20)).map(|_| ())
            }
            Provedor::OpenAi => {
                // OpenAI Realtime: o servidor manda session.created ao conectar; depois do session.update responde session.updated
                le_setup(&ws, &|t| t.contains("session.created") || t.contains("session.updated"), Duration::from_secs(20)).map_err(|e| format!("no session.created: {e}"))?;
                ws.enviar_texto(&cfg.setup())?;
                le_setup(&ws, &|t| t.contains("session.updated"), Duration::from_secs(20)).map(|_| ())
            }
        }
    };
    if let Err(e) = prepara() {
        let _ = ws.fechar();
        return Err(format!("the realtime service did not accept the setup: {e}"));
    }

    let parar = Arc::new(AtomicBool::new(false));
    let erro = Arc::new(Mutex::new(None));
    let vivo = Arc::new(AtomicBool::new(true));
    let (tx, rx): (Sender<Fluxo>, Receiver<Fluxo>) = channel();

    // microfone
    {
        let tx = tx.clone();
        let parar = parar.clone();
        match audio::iniciar(tx, parar.clone(), cfg.gate_voz.clone(), cfg.mudo_ate.clone(), cfg.barge_in) {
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

/// diagnostico opcional: com NOVA_LIVE_DEBUG=<arquivo>, grava cada mensagem enviada/recebida (sem a chave)
pub(crate) fn debug(msg: &str) {
    if let Some(p) = std::env::var_os("NOVA_LIVE_DEBUG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
            let _ = writeln!(f, "{msg}");
        }
    }
}

/// estado de um turno: ferramentas pendentes e se o serviço já mandou deltas (evita repetir o texto completo no ".done")
#[derive(Default)]
pub(crate) struct EstadoTurno {
    pendentes: usize,
    saida_delta: bool,
    entrada_delta: bool,
    /// 豆包实时模型的输入转写 delta 是“到目前为止的整句”：记下当前 item 和已收到的整句，只把新增后缀交给界面
    entrada_item: String,
    entrada_texto: String,
    /// 已经执行过的工具调用（call_id）：有的服务端会用两种事件名各发一次同一次调用，避免执行两遍
    chamadas: Vec<String>,
    /// 异步工具执行（实时会话不阻塞）：本轮 response.done 是否已到、本轮是否调用过工具
    turno_done: bool,
    houve_ferramenta: bool,
    /// 正在流式生成的函数调用参数（逐字符累积，用于边生成 steps 边执行）
    streams: Vec<StreamChamada>,
}

pub(crate) struct StreamChamada {
    chave: String,
    nome: String,
    buf: String,
    enviados: usize,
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
        let Sessao { ws, brain, cfg, parar, rx } = self;
        debug("rodar: start");
        struct Ativo {
            call_id: String,
            rx: std::sync::mpsc::Receiver<String>,
        }
        let mut ativos: Vec<Ativo> = Vec::new();
        let mut ultimo_quadro = Instant::now();
        let intervalo = Duration::from_millis((1000 / cfg.fps.clamp(1, 4)) as u64);
        let mut estado = EstadoTurno::default();
        let mut enviou_audio = false;
        let mut audio_desde: Option<Instant> = None;
        let mut respondendo = false;
        let fecha = || {
            if let Some(m) = omni::fecha(&cfg) {
                let _ = ws.enviar_texto(&m);
            }
            let _ = ws.fechar();
        };
        loop {
            if parar.load(Ordering::SeqCst) {
                fecha();
                return None;
            }
            // 1) manda o que as capturas produziram desde a ultima volta
            while let Ok(f) = rx.try_recv() {
                let mut msgs: Vec<String> = Vec::new();
                match f {
                    Fluxo::Audio(pcm) => {
                        if audio_desde.is_none() {
                            audio_desde = Some(Instant::now());
                        }
                        enviou_audio = true;
                        msgs.push(match cfg.provedor {
                            Provedor::Gemini => gemini::audio(&cfg, &pcm),
                            _ => omni::audio(&cfg, &pcm),
                        });
                    }
                    Fluxo::Quadro(jpg) => {
                        if ultimo_quadro.elapsed() < intervalo {
                            continue;
                        }
                        ultimo_quadro = Instant::now();
                        match cfg.provedor {
                            Provedor::Gemini => msgs.push(gemini::quadro(&cfg, &jpg)),
                            Provedor::Doubao => {
                                if enviou_audio && !respondendo {
                                    msgs.push(omni::quadro(&cfg, &jpg));
                                }
                            }
                            Provedor::Qwen => {}
                            Provedor::OpenAi => {}
                        }
                    }
                    Fluxo::Vista(jpg) => match cfg.provedor {
                        // 模型正在说话也照发：这是它自己刚请求的“看一眼这块”
                        Provedor::Gemini => msgs.push(gemini::quadro(&cfg, &jpg)),
                        Provedor::Doubao => msgs.push(omni::quadro(&cfg, &jpg)),
                        _ => {}
                    },
                    Fluxo::Texto(t) => match cfg.provedor {
                        Provedor::Gemini => msgs.push(gemini::texto(&cfg, &t)),
                        _ => {
                            msgs.push(omni::texto(&cfg, &t));
                            if let Some(r) = omni::pede_resposta(&cfg) {
                                msgs.push(r);
                            }
                        }
                    },
                    Fluxo::Fim => {
                        fecha();
                        return None;
                    }
                };
                for msg in msgs {
                    if msg.is_empty() {
                        continue;
                    }
                    debug(&format!(">> {}", msg.chars().take(400).collect::<String>()));
                    if let Err(e) = ws.enviar_texto(&msg) {
                        return Some(format!("send failed: {e}"));
                    }
                }
            }
            // 2) le o que o modelo respondeu (com limite curto, para nao travar o audio)
            match ws.receber_com_limite(Duration::from_millis(60)) {
                Ok((dados, _binario)) => {
                    let texto = String::from_utf8_lossy(&dados).to_string();
                    debug(&format!("<< {}", texto.chars().take(600).collect::<String>()));
                    let tipo = serde_json::from_str::<serde_json::Value>(&texto).ok().and_then(|v| v.get("type").and_then(|x| x.as_str()).map(|s| s.to_string())).unwrap_or_default();
                    if tipo == "response.created" {
                        respondendo = true;
                    } else if tipo == "response.done" || tipo == "response.canceled" {
                        respondendo = false;
                    }
                    if cfg.provedor == Provedor::Gemini {
                        if let Err(e) = trata_msg(&cfg, &ws, brain.as_ref(), &texto, &mut estado) {
                            return Some(e);
                        }
                    } else {
                        let mut pedidos = Vec::new();
                        match omni::trata_fila(&cfg, &texto, brain.as_ref(), &mut estado, &mut pedidos) {
                            Ok(msgs) => {
                                for msg in msgs {
                                    debug(&format!(">> {}", msg.chars().take(400).collect::<String>()));
                                    if let Err(e) = ws.enviar_texto(&msg) {
                                        return Some(format!("send failed: {e}"));
                                    }
                                }
                                for p in pedidos {
                                    // 工具在独立线程执行：会话继续读音频/新指令，可随时取消
                                    let brain2 = brain.clone();
                                    let (tx, rx) = std::sync::mpsc::channel::<String>();
                                    let call_id = p.call_id.clone();
                                    let nome = p.nome.clone();
                                    let args = p.args.clone();
                                    let chave = p.chave.clone();
                                    let _ = std::thread::Builder::new().name(format!("nova-tool-{nome}")).spawn(move || {
                                        let saida = brain2.ferramenta_por_id(&chave, &nome, &args);
                                        let _ = tx.send(saida);
                                    });
                                    ativos.push(Ativo { call_id, rx });
                                }
                            }
                            Err(e) => return Some(e),
                        }
                    }
                }
                Err(e) => {
                    if e != "timeout" {
                        return Some(e);
                    }
                }
            }
            // 3) resultados das ferramentas que terminaram (mesmo com o modelo falando/ouvindo)
            let mut i = 0usize;
            while i < ativos.len() {
                match ativos[i].rx.try_recv() {
                    Ok(saida) => {
                        let a = ativos.remove(i);
                        let msg = omni::mensagem_resultado(&cfg, &a.call_id, &saida);
                        debug(&format!(">> {}", msg.chars().take(400).collect::<String>()));
                        if let Err(e) = ws.enviar_texto(&msg) {
                            return Some(format!("send failed: {e}"));
                        }
                        estado.pendentes = estado.pendentes.saturating_sub(1);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => i += 1,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        let a = ativos.remove(i);
                        let msg = omni::mensagem_resultado(&cfg, &a.call_id, "ERROR: tool thread stopped before returning a result");
                        let _ = ws.enviar_texto(&msg);
                        estado.pendentes = estado.pendentes.saturating_sub(1);
                    }
                }
            }
            // Qwen 需要 response.create 在工具结果之后恢复回答；Doubao 收到 role=tool 后自己继续
            if cfg.provedor == Provedor::Qwen && estado.houve_ferramenta && estado.pendentes == 0 && estado.turno_done {
                estado.houve_ferramenta = false;
                estado.turno_done = false;
                let msg = serde_json::json!({"type": "response.create"}).to_string();
                debug(&format!(">> {}", msg));
                if let Err(e) = ws.enviar_texto(&msg) {
                    return Some(format!("send failed: {e}"));
                }
            }
        }
    }
}

fn trata_msg(cfg: &Config, ws: &ws::Ws, brain: &dyn Brain, texto: &str, estado: &mut EstadoTurno) -> Result<(), String> {
    if cfg.provedor == Provedor::Gemini {
        if let Some(resp) = gemini::tool_response(cfg, texto, brain) {
            ws.enviar_texto(&resp)?;
        }
        // a voz da resposta chega em pedaços: toca na hora (o Jarvis fala enquanto o modelo ainda gera)
        for (pcm, taxa) in gemini::audio_parts(cfg, texto) {
            brain.audio(&pcm, taxa);
        }
        // legendas: a fala da pessoa e a resposta do modelo ficam separadas
        for (quem, t) in gemini::transcricoes(cfg, texto) {
            if quem {
                brain.transcricao(&t);
            } else {
                brain.texto(&t);
            }
        }
        for t in gemini::textos(cfg, texto) {
            brain.texto(&t);
        }
        if texto.contains("\"interrupted\"") {
            brain.interrompido(); // falou por cima: para o áudio agora
            brain.estado("interrupted");
        }
        if texto.contains("\"goAway\"") {
            brain.estado("go_away");
        }
        if texto.contains("\"turnComplete\"") {
            brain.estado("turn_complete");
        }
        return Ok(());
    }
    for m in omni::trata(cfg, texto, brain, estado)? {
        ws.enviar_texto(&m)?;
    }
    Ok(())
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
        let cfg = Config { provedor: Provedor::Gemini, chave: String::new(), modelo: "m".into(), fps: 1, sistema: String::new(), voz: String::new(), workspace: String::new(), gate_voz: None, mudo_ate: None, barge_in: false };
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
