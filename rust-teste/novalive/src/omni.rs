//! Qwen-Omni-Realtime (阿里云百炼) e Doubao Seeduplex (火山引擎): o protocolo Realtime deles em JSON puro sobre
//! WebSocket (o mesmo espirito do OpenAI Realtime). A entrada e audio PCM16 a 16 kHz (e a tela como JPEG quando o
//! servico aceita imagem); a saida chega em pedacos de audio PCM16 a 24 kHz (Base64) e em texto/legendas, com as
//! chamadas de funcao executadas pelo mesma interface Brain do Gemini Live.

use serde_json::{json, Value};

use crate::{base64, de_base64, Brain, Config, Provedor};

/// as mesmas ferramentas do modo ao vivo do Gemini (`act`, `find`, `read`, `see`, `recall`, `state`)
fn ferramentas_qwen() -> Value {
    let lista: Value = serde_json::from_str(&crate::gemini::ferramentas()).unwrap_or(Value::Array(vec![]));
    let mut out = Vec::new();
    if let Value::Array(items) = lista {
        for it in items {
            out.push(json!({"type": "function", "function": it}));
        }
    }
    Value::Array(out)
}
/// no豆包 a declaracao e plana: `type=function` com `name`/`description`/`parameters` no mesmo nivel
fn ferramentas_doubao() -> Value {
    let lista: Value = serde_json::from_str(&crate::gemini::ferramentas()).unwrap_or(Value::Array(vec![]));
    let mut out = Vec::new();
    if let Value::Array(items) = lista {
        for mut it in items {
            if let Some(o) = it.as_object_mut() {
                o.insert("type".into(), json!("function"));
            }
            out.push(it);
        }
    }
    Value::Array(out)
}

fn sistema(cfg: &Config) -> &str {
    if cfg.sistema.trim().is_empty() {
        "You are Jarvis, a concise voice assistant living in the Nova desktop."
    } else {
        cfg.sistema.as_str()
    }
}

/// o Doubao-Seed-Realtime-1.0 (modelo 1.3.0.0 no servico) tem video + audio; o Seeduplex (1.2.6.1) e so voz
pub fn doubao_seed_realtime(cfg: &Config) -> bool {
    let m = cfg.modelo.to_lowercase();
    m.contains("seed-realtime") || m.contains("seed_realtime") || m.contains("1.0") || m.contains("1.3.0")
}

/// o Doubao-Seed-Realtime-1.0 aceita quadros de tela (o Seeduplex sozinho e so voz)
pub fn aceita_video(cfg: &Config) -> bool {
    match cfg.provedor {
        Provedor::Qwen => true,
        Provedor::Doubao => doubao_seed_realtime(cfg),
        _ => false,
    }
}

/// o primeiro quadro do protocolo (configuracao da sessao, instrucoes, audio e ferramentas)
pub fn setup(cfg: &Config) -> String {
    match cfg.provedor {
        Provedor::Doubao => {
            let voz = if cfg.voz.trim().is_empty() { "zh_female_vv_uranus_bigtts" } else { cfg.voz.trim() };
            let seed = doubao_seed_realtime(cfg);
            // 1.3.0.0 = Seed-Realtime-1.0 no endpoint /api/v3/realtime; o Seeduplex usa 1.2.6.1 em /api/v3/duplex/realtime/dialogue
            let modelo = if seed {
                "1.3.0.0"
            } else if cfg.modelo.trim().is_empty() || cfg.modelo.to_lowercase().contains("realtime") {
                "1.2.6.1"
            } else {
                cfg.modelo.trim()
            };
            let mut session = json!({
                "model": modelo,
                "instructions": sistema(cfg),
                "audio": {
                    "input": {"format": {"type": "pcm", "rate": 16000}},
                    "output": {"format": {"type": "pcm_s16le", "rate": 24000}, "voice": voz}
                },
                "tools": ferramentas_doubao()
            });
            if seed {
                session["video"] = json!({"frame_format": "JPEG", "frame_rate": "2"});
            }
            json!({"type": "session.create", "session": session}).to_string()
        }
        Provedor::OpenAi => {
            let voz = if cfg.voz.trim().is_empty() { "alloy" } else { cfg.voz.trim() };
            let modelo = if cfg.modelo.trim().is_empty() { "gpt-4o-realtime-preview" } else { cfg.modelo.trim() };
            let session = json!({
                "type": "realtime",
                "model": modelo,
                "instructions": sistema(cfg),
                "voice": voz,
                "modalities": ["audio", "text"],
                "input_audio_format": "pcm16",
                "output_audio_format": "pcm16",
                "input_audio_transcription": {"model": "whisper-1"},
                "turn_detection": {"type": "server_vad", "threshold": 0.5, "silence_duration_ms": 600},
                "tools": ferramentas_doubao()
            });
            json!({"type": "session.update", "session": session}).to_string()
        }
        _ => {
            let voz = if cfg.voz.trim().is_empty() { "Tina" } else { cfg.voz.trim() };
            let session = json!({
                "modalities": ["text", "audio"],
                "voice": voz,
                "instructions": sistema(cfg),
                "audio": {
                    "input": {"format": {"type": "pcm", "sample_rate": 16000}},
                    "output": {"format": {"type": "pcm", "sample_rate": 24000}, "voice": voz}
                },
                "input_audio_transcription": {"model": "qwen3-asr-flash-realtime"},
                "turn_detection": {"type": "server_vad", "threshold": 0.5, "silence_duration_ms": 600},
                "tools": ferramentas_qwen()
            });
            json!({"type": "session.update", "session": session}).to_string()
        }
    }
}

pub fn audio(_cfg: &Config, pcm: &[u8]) -> String {
    json!({"type": "input_audio_buffer.append", "audio": base64(pcm)}).to_string()
}

pub fn quadro(cfg: &Config, jpeg: &[u8]) -> String {
    if !aceita_video(cfg) {
        return String::new();
    }
    json!({"type": "input_image_buffer.append", "image": base64(jpeg)}).to_string()
}

/// texto escrito no meio da sessao (o mesmo campo de texto do painel)
pub fn texto(cfg: &Config, t: &str) -> String {
    if cfg.provedor == Provedor::Doubao {
        // 豆包 Seed-Realtime 1.0 不支持客户端的 conversation.item.create 文本输入，
        // 也拒绝 response.create（unknown event name）；打字输入由 Shell 用本机 TTS 合成后
        // 通过 input_audio_buffer.append 注入（见 ilha_live::pede_texto）
        return String::new();
    }
    json!({
        "type": "conversation.item.create",
        "item": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": t}]}
    })
    .to_string()
}

/// depois de mandar um texto, o Qwen precisa do response.create para responder
pub fn pede_resposta(cfg: &Config) -> Option<String> {
    if cfg.provedor == Provedor::Qwen {
        Some(json!({"type": "response.create"}).to_string())
    } else {
        None
    }
}

/// fechamento educado (o Doubao pede session.close antes de fechar o WebSocket)
pub fn fecha(cfg: &Config) -> Option<String> {
    if cfg.provedor == Provedor::Doubao {
        Some(json!({"type": "session.close"}).to_string())
    } else {
        None
    }
}

fn texto_de(v: &Value, chaves: &[&str]) -> String {
    chaves.iter().find_map(|k| v.get(*k).and_then(|x| x.as_str())).unwrap_or("").to_string()
}

/// 从一条消息里取出工具调用 (call_id, nome, argumentos)。
/// 各家的事件名不一样：Qwen/Gemini 风格是 `response.function_call_arguments.done`（可能带 items[]），
/// OpenAI/豆包风格是 `conversation.item.function_call_arguments.done`（call_id/name/arguments 在顶层或 item 里），
/// 还有的服务端只在 `response.output_item.done` 的 item（type=function_call）里给完整调用。
fn chamadas_de(v: &Value, tipo: &str) -> Vec<(String, String, String)> {
    fn pega(it: &Value, out: &mut Vec<(String, String, String)>) {
        let nome = texto_de(it, &["name"]);
        if nome.is_empty() {
            return;
        }
        let call_id = texto_de(it, &["call_id", "id"]);
        let args = match it.get("arguments") {
            Some(Value::String(s)) => s.clone(),
            Some(outro) => outro.to_string(),
            None => String::new(),
        };
        out.push((call_id, nome, args));
    }
    let mut out: Vec<(String, String, String)> = Vec::new();
    if tipo == "response.output_item.done" {
        if let Some(it) = v.get("item") {
            if it.get("type").and_then(|x| x.as_str()) == Some("function_call") {
                pega(it, &mut out);
            }
        }
        return out;
    }
    if let Some(items) = v.get("items").and_then(|x| x.as_array()) {
        for it in items {
            pega(it, &mut out);
        }
    } else if let Some(it) = v.get("item").filter(|i| i.get("name").is_some()) {
        pega(it, &mut out);
    } else {
        pega(v, &mut out);
    }
    out
}

/// trata uma mensagem do servidor; devolve os eventos que precisam ser enviados de volta (resultado de ferramenta
/// e, no Qwen, o response.create que retoma a resposta)
pub fn trata(cfg: &Config, bruto: &str, brain: &dyn Brain, estado: &mut crate::EstadoTurno) -> Result<Vec<String>, String> {
    let mut enviar: Vec<String> = Vec::new();
    let Ok(v) = serde_json::from_str::<Value>(bruto) else { return Ok(enviar) };
    let tipo = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
    match tipo {
        "error" => {
            let msg = v
                .pointer("/error/message")
                .and_then(|x| x.as_str())
                .or_else(|| v.get("message").and_then(|x| x.as_str()))
                .unwrap_or("realtime error");
            brain.estado(&format!("error: {msg}"));
            // 图像帧相关错误是瞬时/可恢复的，不终止整个会话
            if msg.to_lowercase().contains("append image") {
                return Ok(enviar);
            }
            return Err(format!("realtime error: {msg}"));
        }
        "input_audio_buffer.speech_started" => {
            // a pessoa falou por cima (ou comecou a falar): cala o audio na hora
            estado.entrada_delta = false;
            brain.interrompido();
            brain.estado("interrupted");
        }
        "response.created" => {
            estado.saida_delta = false;
        }
        "response.canceled" => {
            // 被打断/取消：清空本地播放并结束这一轮的状态，下一轮从安静开始
            estado.saida_delta = false;
            brain.interrompido();
            brain.estado("turn_complete");
        }
        "response.audio.delta" | "response.output_audio.delta" => {
            let b64 = texto_de(&v, &["delta"]);
            let pcm = de_base64(&b64);
            if !pcm.is_empty() {
                brain.audio(&pcm, 24000);
            }
        }
        "response.audio_transcript.delta" | "response.output_text.delta" => {
            let t = texto_de(&v, &["delta"]);
            if !t.trim().is_empty() {
                estado.saida_delta = true;
                brain.texto(&t);
            }
        }
        "response.audio_transcript.done" => {
            let t = texto_de(&v, &["transcript", "text"]);
            // se os deltas já chegaram, o done repete a frase inteira: não manda de novo
            if !estado.saida_delta && !t.trim().is_empty() {
                brain.texto(&t);
            }
        }
        "response.output_text.done" => {
            let t = texto_de(&v, &["text", "transcript"]);
            if !estado.saida_delta && !t.trim().is_empty() {
                brain.texto(&t);
            }
        }
        "conversation.item.input_audio_transcription.delta" | "conversation.item.input_audio_transcription.completed" => {
            let t = texto_de(&v, &["delta", "transcript", "text"]);
            let delta = tipo.ends_with(".delta");
            if cfg.provedor == Provedor::Doubao {
                // 豆包的 delta 是“到目前为止的整句”（可能修订）：把完整快照交给界面替换当前句子，
                // 绝不再把修订后的整句当新后缀追加（否则会变成“在吗在吗在吗…”）。
                let item = texto_de(&v, &["item_id"]);
                if !item.is_empty() && item != estado.entrada_item {
                    estado.entrada_item = item;
                    estado.entrada_texto.clear();
                }
                let tt = t.trim();
                if !tt.is_empty() && tt != estado.entrada_texto.trim() {
                    estado.entrada_texto = tt.to_string();
                    estado.entrada_delta = true;
                    brain.transcricao_snapshot(tt);
                }
            } else if delta {
                if !t.trim().is_empty() {
                    estado.entrada_delta = true;
                    brain.transcricao(&t);
                }
            } else if !estado.entrada_delta && !t.trim().is_empty() {
                brain.transcricao(&t);
            }
        }
        "response.function_call_arguments.done" | "conversation.item.function_call_arguments.done" | "response.output_item.done" => {
            for (call_id, nome, args) in chamadas_de(&v, tipo) {
                // 同一个 call_id 不执行两遍（有的服务端两种事件名都会发）
                let chave = if call_id.is_empty() { format!("{nome}:{args}") } else { call_id.clone() };
                if estado.chamadas.iter().any(|c| *c == chave) {
                    continue;
                }
                if estado.chamadas.len() >= 32 {
                    estado.chamadas.remove(0);
                }
                estado.chamadas.push(chave);
                let saida = brain.ferramenta(&nome, &args);
                match cfg.provedor {
                    Provedor::Doubao => {
                        // role=tool, resultado no array content, mesmo call_id (docs do Seeduplex)
                        enviar.push(
                            json!({
                                "type": "conversation.item.create",
                                "items": [{
                                    "role": "tool",
                                    "call_id": call_id,
                                    "content": [{"type": "input_text", "text": saida}]
                                }]
                            })
                            .to_string(),
                        );
                    }
                    _ => {
                        enviar.push(
                            json!({
                                "type": "conversation.item.create",
                                "item": {"type": "function_call_output", "call_id": call_id, "output": saida}
                            })
                            .to_string(),
                        );
                    }
                }
                estado.pendentes += 1;
            }
        }
        "response.done" => {
            brain.estado("turn_complete");
            estado.saida_delta = false;
            estado.entrada_delta = false;
            if estado.pendentes > 0 {
                estado.pendentes = 0;
                // no Qwen o resultado da ferramenta so retoma a resposta com um response.create; o Doubao continua sozinho
                if cfg.provedor == Provedor::Qwen {
                    enviar.push(json!({"type": "response.create"}).to_string());
                }
            }
        }
        _ => {}
    }
    Ok(enviar)
}

/// 异步工具队列（实时会话不阻塞）：解析消息，把工具调用放进 `pedidos`，由会话线程在后台执行
pub struct PedidoFerramenta {
    pub call_id: String,
    pub nome: String,
    pub args: String,
    /// 流式步骤执行使用的键；空表示没有流式接管
    pub chave: String,
}

fn extrai_objetos_steps(buf: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(pos) = buf.find("\"steps\"") else { return out };
    let rest = &buf[pos + 7..];
    let Some(open) = rest.find('[') else { return out };
    let corpo = &rest[open + 1..];
    let bytes = corpo.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut start: Option<usize> = None;
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            b'}' => {
                if depth > 0 {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(s) = start.take() {
                            out.push(corpo[s..=i].to_string());
                        }
                    }
                }
            }
            b']' if depth == 0 => break,
            _ => {}
        }
    }
    out
}

pub fn mensagem_resultado(cfg: &Config, call_id: &str, saida: &str) -> String {
    match cfg.provedor {
        Provedor::Doubao => json!({
            "type": "conversation.item.create",
            "items": [{
                "role": "tool",
                "call_id": call_id,
                "content": [{"type": "input_text", "text": saida}]
            }]
        })
        .to_string(),
        _ => json!({
            "type": "conversation.item.create",
            "item": {"type": "function_call_output", "call_id": call_id, "output": saida}
        })
        .to_string(),
    }
}

pub fn trata_fila(
    cfg: &Config,
    bruto: &str,
    brain: &dyn Brain,
    estado: &mut crate::EstadoTurno,
    pedidos: &mut Vec<PedidoFerramenta>,
) -> Result<Vec<String>, String> {
    let mut enviar: Vec<String> = Vec::new();
    let Ok(v) = serde_json::from_str::<Value>(bruto) else { return Ok(enviar) };
    let tipo = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
    match tipo {
        "error" => {
            let msg = v
                .pointer("/error/message")
                .and_then(|x| x.as_str())
                .or_else(|| v.get("message").and_then(|x| x.as_str()))
                .unwrap_or("realtime error");
            brain.estado(&format!("error: {msg}"));
            if msg.to_lowercase().contains("append image") {
                return Ok(enviar);
            }
            return Err(format!("realtime error: {msg}"));
        }
        "input_audio_buffer.speech_started" => {
            estado.entrada_delta = false;
            brain.interrompido();
            brain.estado("interrupted");
        }
        "response.created" => {
            estado.saida_delta = false;
        }
        "response.canceled" => {
            estado.saida_delta = false;
            brain.interrompido();
            brain.estado("turn_complete");
        }
        "response.audio.delta" | "response.output_audio.delta" => {
            let b64 = texto_de(&v, &["delta"]);
            let pcm = de_base64(&b64);
            if !pcm.is_empty() {
                brain.audio(&pcm, 24000);
            }
        }
        "response.audio_transcript.delta" | "response.output_text.delta" => {
            let t = texto_de(&v, &["delta"]);
            if !t.trim().is_empty() {
                estado.saida_delta = true;
                brain.texto(&t);
            }
        }
        "response.audio_transcript.done" => {
            let t = texto_de(&v, &["transcript", "text"]);
            if !estado.saida_delta && !t.trim().is_empty() {
                brain.texto(&t);
            }
        }
        "response.output_text.done" => {
            let t = texto_de(&v, &["text", "transcript"]);
            if !estado.saida_delta && !t.trim().is_empty() {
                brain.texto(&t);
            }
        }
        "conversation.item.input_audio_transcription.delta" | "conversation.item.input_audio_transcription.completed" => {
            let t = texto_de(&v, &["delta", "transcript", "text"]);
            let delta = tipo.ends_with(".delta");
            if cfg.provedor == Provedor::Doubao {
                // 完整快照（累计整句，可能有修订）：交给界面替换当前句，而不是追加成重复内容
                let item = texto_de(&v, &["item_id"]);
                if !item.is_empty() && item != estado.entrada_item {
                    estado.entrada_item = item;
                    estado.entrada_texto.clear();
                }
                let tt = t.trim();
                if !tt.is_empty() && tt != estado.entrada_texto.trim() {
                    estado.entrada_texto = tt.to_string();
                    estado.entrada_delta = true;
                    brain.transcricao_snapshot(tt);
                }
            } else if delta {
                if !t.trim().is_empty() {
                    estado.entrada_delta = true;
                    brain.transcricao(&t);
                }
            } else if !estado.entrada_delta && !t.trim().is_empty() {
                brain.transcricao(&t);
            }
        }
        "response.output_item.added" | "conversation.item.added" => {
            if let Some(it) = v.get("item") {
                if it.get("type").and_then(|x| x.as_str()) == Some("function_call") {
                    let nome = texto_de(it, &["name"]);
                    let cid = texto_de(it, &["call_id", "id"]);
                    if !nome.is_empty() && !cid.is_empty() {
                        if let Some(s) = estado.streams.iter_mut().rev().find(|s| s.chave == cid) {
                            s.nome = nome;
                        } else {
                            estado.streams.push(crate::StreamChamada { chave: cid, nome, buf: String::new(), enviados: 0 });
                        }
                    }
                }
            }
        }
        "response.function_call_arguments.delta" | "conversation.item.function_call_arguments.delta" => {
            let delta = texto_de(&v, &["delta"]);
            if delta.is_empty() {
                return Ok(enviar);
            }
            let mut chave = texto_de(&v, &["call_id", "item_id", "id"]);
            if chave.is_empty() {
                chave = v.pointer("/item/id").and_then(|x| x.as_str()).unwrap_or("").to_string();
            }
            let nome_ev = texto_de(&v, &["name"]);
            let idx = if !chave.is_empty() {
                estado.streams.iter().position(|s| s.chave == chave)
            } else {
                None
            };
            let i = match idx {
                Some(i) => i,
                None => {
                    if chave.is_empty() {
                        chave = format!("stream{}", estado.streams.len());
                    }
                    estado.streams.push(crate::StreamChamada { chave, nome: nome_ev.clone(), buf: String::new(), enviados: 0 });
                    estado.streams.len() - 1
                }
            };
            let s = &mut estado.streams[i];
            if !nome_ev.is_empty() && s.nome.is_empty() {
                s.nome = nome_ev;
            }
            s.buf.push_str(&delta);
            if s.nome.is_empty() || s.nome == "act" || s.nome == "drive_act" {
                if s.nome.is_empty() {
                    // 有些服务端的 delta 不带工具名：默认就是 act，方便最后按名字对上是同一个流式调用
                    s.nome = "act".into();
                }
                let passos = extrai_objetos_steps(&s.buf);
                while s.enviados < passos.len() {
                    let idxp = s.enviados;
                    let nome_usado = if s.nome.is_empty() { "act" } else { s.nome.as_str() };
                    if brain.passo_stream(&s.chave, nome_usado, idxp, &passos[idxp]) {
                        s.enviados += 1;
                    } else {
                        break;
                    }
                }
            }
        }
        "response.function_call_arguments.done" | "conversation.item.function_call_arguments.done" | "response.output_item.done" => {
            for (call_id, nome, args) in chamadas_de(&v, tipo) {
                let chave = if call_id.is_empty() { format!("{nome}:{args}") } else { call_id.clone() };
                if estado.chamadas.iter().any(|c| *c == chave) {
                    continue;
                }
                if estado.chamadas.len() >= 32 {
                    estado.chamadas.remove(0);
                }
                estado.chamadas.push(chave);
                estado.pendentes += 1;
                estado.houve_ferramenta = true;
                // 找到同一个流式调用（优先同 call_id/item_id；否则同名的最近一个已有步骤的流）
                let mut fluxo = String::new();
                if let Some(pos) = estado.streams.iter().position(|s| !call_id.is_empty() && s.chave == call_id) {
                    fluxo = estado.streams.remove(pos).chave;
                } else if let Some(pos) = estado.streams.iter().rposition(|s| s.nome == nome && s.enviados > 0) {
                    fluxo = estado.streams.remove(pos).chave;
                }
                pedidos.push(PedidoFerramenta { call_id, nome, args, chave: fluxo });
            }
        }
        "response.done" => {
            brain.estado("turn_complete");
            estado.saida_delta = false;
            estado.entrada_delta = false;
            estado.turno_done = true;
            estado.streams.clear();
        }
        _ => {}
    }
    Ok(enviar)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::Provedor;

    struct B;
    impl Brain for B {
        fn texto(&self, _t: &str) {}
        fn ferramenta(&self, nome: &str, args: &str) -> String {
            format!("{nome}:{args}")
        }
    }

    fn cfg(p: Provedor, modelo: &str) -> Config {
        Config { provedor: p, chave: "k".into(), modelo: modelo.into(), fps: 1, sistema: "oi".into(), voz: String::new(), workspace: String::new(), gate_voz: None, mudo_ate: None, barge_in: false }
    }

    #[test]
    fn setup_qwen_tem_voz_audio_e_ferramentas() {
        let s = setup(&cfg(Provedor::Qwen, "qwen3.5-omni-flash-realtime"));
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["type"], "session.update");
        assert_eq!(v["session"]["audio"]["input"]["format"]["sample_rate"], 16000);
        assert_eq!(v["session"]["audio"]["output"]["format"]["sample_rate"], 24000);
        assert_eq!(v["session"]["turn_detection"]["type"], "server_vad");
        assert!(v["session"]["tools"][0]["function"]["name"] == "act");
    }

    #[test]
    fn setup_doubao_tem_modelo_e_video() {
        let s = setup(&cfg(Provedor::Doubao, "1.2.6.1"));
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["type"], "session.create");
        assert_eq!(v["session"]["model"], "1.2.6.1");
        assert!(v["session"].get("video").is_none());
        assert_eq!(v["session"]["audio"]["output"]["format"]["type"], "pcm_s16le");
        let s2 = setup(&cfg(Provedor::Doubao, "Doubao-Seed-Realtime-1.0"));
        let v2: Value = serde_json::from_str(&s2).unwrap();
        assert_eq!(v2["session"]["model"], "1.3.0.0");
        assert_eq!(v2["session"]["video"]["frame_format"], "JPEG");
        assert_eq!(v2["session"]["video"]["frame_rate"], "2");
        assert!(crate::Config { provedor: Provedor::Doubao, chave: "k".into(), modelo: "Doubao-Seed-Realtime-1.0".into(), fps: 1, sistema: String::new(), voz: String::new(), workspace: String::new(), gate_voz: None, mudo_ate: None, barge_in: false }.url().ends_with("/api/v3/realtime"));
        assert!(crate::Config { provedor: Provedor::Doubao, chave: "k".into(), modelo: "1.2.6.1".into(), fps: 1, sistema: String::new(), voz: String::new(), workspace: String::new(), gate_voz: None, mudo_ate: None, barge_in: false }.url().ends_with("/api/v3/duplex/realtime/dialogue"));
    }

    #[test]
    fn audio_e_imagem_em_json() {
        let c = cfg(Provedor::Qwen, "m");
        let a: Value = serde_json::from_str(&audio(&c, &[1, 2, 3])).unwrap();
        assert_eq!(a["type"], "input_audio_buffer.append");
        let q: Value = serde_json::from_str(&quadro(&c, &[9, 8, 7])).unwrap();
        assert_eq!(q["type"], "input_image_buffer.append");
        let d = cfg(Provedor::Doubao, "1.2.6.1");
        assert!(quadro(&d, &[9, 8, 7]).is_empty());
    }

    #[test]
    fn ferramenta_doubao_volta_com_role_tool() {
        let c = cfg(Provedor::Doubao, "1.2.6.1");
        let mut p = crate::EstadoTurno::default();
        let r = trata(&c, r#"{"type":"response.function_call_arguments.done","items":[{"call_id":"c1","name":"act","arguments":"{\"action\":\"click\"}"}]}"#, &B, &mut p).unwrap();
        assert_eq!(p.pendentes, 1);
        assert_eq!(r.len(), 1);
        let v: Value = serde_json::from_str(&r[0]).unwrap();
        assert_eq!(v["items"][0]["role"], "tool");
        assert_eq!(v["items"][0]["call_id"], "c1");
        let mut p2 = crate::EstadoTurno::default();
        let r2 = trata(&c, r#"{"type":"response.done"}"#, &B, &mut p2).unwrap();
        assert!(r2.is_empty());
    }

    #[test]
    fn ferramenta_qwen_volta_e_pede_resposta() {
        let c = cfg(Provedor::Qwen, "m");
        let mut p = crate::EstadoTurno::default();
        let r = trata(&c, r#"{"type":"response.function_call_arguments.done","call_id":"c1","name":"find","arguments":"{}"}"#, &B, &mut p).unwrap();
        assert_eq!(r.len(), 1);
        assert!(r[0].contains("function_call_output"));
        let r2 = trata(&c, r#"{"type":"response.done"}"#, &B, &mut p).unwrap();
        assert_eq!(r2.len(), 1);
        assert!(r2[0].contains("response.create"));
        assert_eq!(p.pendentes, 0);
    }

    /// OpenAI/豆包风格的事件名也要执行工具，而且同一个 call_id 不能执行两遍（两种事件名会各发一次）
    #[test]
    fn ferramenta_estilo_openai_sem_executar_duas_vezes() {
        let c = cfg(Provedor::Doubao, "1.2.6.1");
        let mut p = crate::EstadoTurno::default();
        let a = r#"{"type":"conversation.item.function_call_arguments.done","call_id":"c9","name":"act","arguments":"{\"action\":\"click\"}"}"#;
        let r = trata(&c, a, &B, &mut p).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(p.pendentes, 1);
        // 同样的 call_id 以另一种事件名再来一次：不再执行
        let b = r#"{"type":"response.function_call_arguments.done","items":[{"call_id":"c9","name":"act","arguments":"{\"action\":\"click\"}"}]}"#;
        let r2 = trata(&c, b, &B, &mut p).unwrap();
        assert!(r2.is_empty(), "não pode executar a mesma chamada duas vezes");
        assert_eq!(p.pendentes, 1);
    }

    /// 只给了 response.output_item.done（item type=function_call）时也要执行
    #[test]
    fn ferramenta_de_output_item_done() {
        let c = cfg(Provedor::Doubao, "1.2.6.1");
        let mut p = crate::EstadoTurno::default();
        let m = r#"{"type":"response.output_item.done","item":{"type":"function_call","call_id":"c7","name":"find","arguments":"{\"text\":\"开始\"}"}}"#;
        let r = trata(&c, m, &B, &mut p).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(p.pendentes, 1);
        // um output_item.done de mensagem comum não vira chamada
        let m2 = r#"{"type":"response.output_item.done","item":{"type":"message","role":"assistant"}}"#;
        assert!(trata(&c, m2, &B, &mut p).unwrap().is_empty());
    }

    /// 豆包的输入转写 delta 是累积整句：只应把新增后缀传给界面
    #[test]
    fn extrai_objetos_steps_completos_no_meio_do_stream() {
        let s = r#"{"steps":[{"action":"click","target":"打开"},{"action":"type","text":"你好"}"#;
        let v = extrai_objetos_steps(s);
        assert_eq!(v.len(), 2);
        assert!(v[0].contains("\"click\""));
        assert!(v[1].contains("\"你好\""));
        // 半个对象还不执行
        let s2 = r#"{"steps":[{"action":"click","target":"打开""#;
        assert_eq!(extrai_objetos_steps(s2).len(), 0);
    }

    #[test]
    fn doubao_transcricao_cumulativa_vira_sufixo() {
        use std::sync::Mutex;
        struct C(Mutex<Vec<String>>);
        impl Brain for C {
            fn texto(&self, _t: &str) {}
            fn transcricao(&self, t: &str) {
                self.0.lock().unwrap().push(t.to_string());
            }
            fn ferramenta(&self, _n: &str, _a: &str) -> String {
                String::new()
            }
        }
        let c = C(Mutex::new(Vec::new()));
        let mut est = crate::EstadoTurno::default();
        let cfg_ = cfg(Provedor::Doubao, "Doubao-Seed-Realtime-1.0");
        for t in ["贾", "贾维斯", "贾维斯"] {
            let m = json!({"type":"conversation.item.input_audio_transcription.delta","item_id":"i1","delta":t}).to_string();
            trata(&cfg_, &m, &c, &mut est).unwrap();
        }
        let m = json!({"type":"conversation.item.input_audio_transcription.completed","item_id":"i1","text":"贾维斯"}).to_string();
        trata(&cfg_, &m, &c, &mut est).unwrap();
        assert_eq!(*c.0.lock().unwrap(), vec!["贾".to_string(), "贾维斯".to_string()]);
    }

    #[test]
    fn delta_seguido_de_done_nao_repete_o_texto() {
        use std::sync::Mutex;
        struct C(Mutex<Vec<String>>);
        impl Brain for C {
            fn texto(&self, t: &str) {
                self.0.lock().unwrap().push(t.to_string());
            }
            fn ferramenta(&self, _n: &str, _a: &str) -> String {
                String::new()
            }
        }
        let c = C(Mutex::new(Vec::new()));
        let mut est = crate::EstadoTurno::default();
        let cfg_ = cfg(Provedor::Qwen, "m");
        trata(&cfg_, r#"{"type":"response.created"}"#, &c, &mut est).unwrap();
        trata(&cfg_, r#"{"type":"response.audio_transcript.delta","delta":"olá "}"#, &c, &mut est).unwrap();
        trata(&cfg_, r#"{"type":"response.audio_transcript.delta","delta":"mundo"}"#, &c, &mut est).unwrap();
        trata(&cfg_, r#"{"type":"response.audio_transcript.done","transcript":"olá mundo"}"#, &c, &mut est).unwrap();
        trata(&cfg_, r#"{"type":"response.done"}"#, &c, &mut est).unwrap();
        assert_eq!(*c.0.lock().unwrap(), vec!["olá ".to_string(), "mundo".to_string()]);
    }
}
