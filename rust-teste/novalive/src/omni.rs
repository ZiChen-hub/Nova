//! Qwen-Omni-Realtime (阿里云百炼) e Doubao Seeduplex (火山引擎): o protocolo Realtime deles em JSON puro sobre
//! WebSocket (o mesmo espirito do OpenAI Realtime). A entrada e audio PCM16 a 16 kHz (e a tela como JPEG quando o
//! servico aceita imagem); a saida chega em pedacos de audio PCM16 a 24 kHz (Base64) e em texto/legendas, com as
//! chamadas de funcao executadas pelo mesma interface Brain do Gemini Live.

use serde_json::{json, Value};

use crate::{base64, de_base64, Brain, Config, Provedor};

/// as mesmas ferramentas do modo ao vivo do Gemini (`act`, `find`, `read`, `see`, `recall`, `state`)
fn ferramentas_qwen() -> Value {
    let lista: Value = serde_json::from_str(crate::gemini::FERRAMENTAS).unwrap_or(Value::Array(vec![]));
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
    let lista: Value = serde_json::from_str(crate::gemini::FERRAMENTAS).unwrap_or(Value::Array(vec![]));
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

/// o Doubao-Seed-Realtime-1.0 aceita quadros de tela (o Seeduplex sozinho e so voz)
pub fn aceita_video(cfg: &Config) -> bool {
    match cfg.provedor {
        Provedor::Qwen => true,
        Provedor::Doubao => {
            let m = cfg.modelo.to_lowercase();
            m.contains("seed-realtime") || m.contains("seed_realtime") || m.contains("1.0")
        }
        _ => false,
    }
}

/// o primeiro quadro do protocolo (configuracao da sessao, instrucoes, audio e ferramentas)
pub fn setup(cfg: &Config) -> String {
    match cfg.provedor {
        Provedor::Doubao => {
            let voz = if cfg.voz.trim().is_empty() { "zh_female_vv_uranus_bigtts" } else { cfg.voz.trim() };
            let modelo = if cfg.modelo.trim().is_empty() { "1.2.6.1" } else { cfg.modelo.trim() };
            let mut session = json!({
                "model": modelo,
                "instructions": sistema(cfg),
                "audio": {
                    "input": {"format": {"type": "pcm", "rate": 16000}},
                    "output": {"format": {"type": "pcm_s16le", "rate": 24000}, "voice": voz}
                },
                "tools": ferramentas_doubao()
            });
            if aceita_video(cfg) {
                session["video"] = json!({"frame_format": "JPEG"});
            }
            json!({"type": "session.create", "session": session}).to_string()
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
pub fn texto(_cfg: &Config, t: &str) -> String {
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

/// trata uma mensagem do servidor; devolve os eventos que precisam ser enviados de volta (resultado de ferramenta
/// e, no Qwen, o response.create que retoma a resposta)
pub fn trata(cfg: &Config, bruto: &str, brain: &dyn Brain, pendentes: &mut usize) -> Result<Vec<String>, String> {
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
            return Err(format!("realtime error: {msg}"));
        }
        "input_audio_buffer.speech_started" => {
            // a pessoa falou por cima (ou comecou a falar): cala o audio na hora
            brain.interrompido();
            brain.estado("interrupted");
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
                brain.texto(&t);
            }
        }
        "response.audio_transcript.done" => {
            let t = texto_de(&v, &["transcript", "text"]);
            if !t.trim().is_empty() {
                brain.texto(&t);
            }
        }
        "response.output_text.done" => {
            let t = texto_de(&v, &["text", "transcript"]);
            if !t.trim().is_empty() {
                brain.texto(&t);
            }
        }
        "conversation.item.input_audio_transcription.delta" | "conversation.item.input_audio_transcription.completed" => {
            let t = texto_de(&v, &["delta", "transcript", "text"]);
            if !t.trim().is_empty() {
                brain.texto(&t);
            }
        }
        "response.function_call_arguments.done" => {
            let mut chamadas: Vec<(String, String, String)> = Vec::new();
            if let Some(items) = v.get("items").and_then(|x| x.as_array()) {
                for it in items {
                    chamadas.push((texto_de(it, &["call_id"]), texto_de(it, &["name"]), texto_de(it, &["arguments"])));
                }
            } else if !texto_de(&v, &["name"]).is_empty() {
                chamadas.push((texto_de(&v, &["call_id"]), texto_de(&v, &["name"]), texto_de(&v, &["arguments"])));
            }
            for (call_id, nome, args) in chamadas {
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
                *pendentes += 1;
            }
        }
        "response.done" => {
            brain.estado("turn_complete");
            if *pendentes > 0 {
                *pendentes = 0;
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
        Config { provedor: p, chave: "k".into(), modelo: modelo.into(), fps: 1, sistema: "oi".into(), voz: String::new(), workspace: String::new() }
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
        assert_eq!(v2["session"]["video"]["frame_format"], "JPEG");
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
        let mut p = 0;
        let r = trata(&c, r#"{"type":"response.function_call_arguments.done","items":[{"call_id":"c1","name":"act","arguments":"{\"action\":\"click\"}"}]}"#, &B, &mut p).unwrap();
        assert_eq!(p, 1);
        assert_eq!(r.len(), 1);
        let v: Value = serde_json::from_str(&r[0]).unwrap();
        assert_eq!(v["items"][0]["role"], "tool");
        assert_eq!(v["items"][0]["call_id"], "c1");
        let mut p2 = 0;
        let r2 = trata(&c, r#"{"type":"response.done"}"#, &B, &mut p2).unwrap();
        assert!(r2.is_empty());
    }

    #[test]
    fn ferramenta_qwen_volta_e_pede_resposta() {
        let c = cfg(Provedor::Qwen, "m");
        let mut p = 0;
        let r = trata(&c, r#"{"type":"response.function_call_arguments.done","call_id":"c1","name":"find","arguments":"{}"}"#, &B, &mut p).unwrap();
        assert_eq!(r.len(), 1);
        assert!(r[0].contains("function_call_output"));
        let r2 = trata(&c, r#"{"type":"response.done"}"#, &B, &mut p).unwrap();
        assert_eq!(r2.len(), 1);
        assert!(r2[0].contains("response.create"));
        assert_eq!(p, 0);
    }
}
