//! As mensagens do Gemini Live (BidiGenerateContent) e a leitura das respostas.
//! A entrada é áudio PCM16 a 16 kHz e a tela como JPEG; a saída é a voz do modelo (PCM16 a 24 kHz, em pedaços),
//! além das legendas do que cada lado falou e dos toolCall, que o Jarvis executa na hora pelo nova-drive.

use crate::{base64, de_base64, Brain, Config};

/// as ferramentas da sessão ao vivo: geradas pela mesma tabela única do resto do Nova
pub(crate) fn ferramentas() -> String {
    comum::ferramentas::declaracoes_live()
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

/// o primeiro quadro: modelo, voz, instruções, legendas e as ferramentas
pub fn setup(cfg: &Config) -> String {
    let modelo = if cfg.modelo.trim().is_empty() {
        "models/gemini-2.0-flash-exp".to_string()
    } else if cfg.modelo.starts_with("models/") {
        cfg.modelo.trim().to_string()
    } else {
        format!("models/{}", cfg.modelo.trim())
    };
    let sistema = if cfg.sistema.trim().is_empty() { "You are Jarvis, a concise voice assistant living in the Nova desktop." } else { cfg.sistema.as_str() };
    // resposta em áudio (o texto continua chegando pelas legendas); a voz é a escolhida nos Ajustes
    let voz = if cfg.voz.trim().is_empty() {
        String::new()
    } else {
        format!(
            ",\"speechConfig\":{{\"voiceConfig\":{{\"prebuiltVoiceConfig\":{{\"voiceName\":{}}}}}}}",
            json_str(cfg.voz.trim())
        )
    };
    format!(
        "{{\"setup\":{{\"model\":{},\"generationConfig\":{{\"responseModalities\":[\"AUDIO\"]{voz}}},\
         \"systemInstruction\":{{\"parts\":[{{\"text\":{}}}]}},\
         \"inputAudioTranscription\":{{}},\"outputAudioTranscription\":{{}},\
         \"tools\":[{{\"functionDeclarations\":{}}}]}}}}",
        json_str(&modelo),
        json_str(sistema),
        ferramentas()
    )
}

pub fn audio(_cfg: &Config, pcm: &[u8]) -> String {
    format!("{{\"realtimeInput\":{{\"mediaChunks\":[{{\"mimeType\":\"audio/pcm;rate=16000\",\"data\":\"{}\"}}]}}}}", base64(pcm))
}

pub fn quadro(_cfg: &Config, jpeg: &[u8]) -> String {
    format!("{{\"realtimeInput\":{{\"mediaChunks\":[{{\"mimeType\":\"image/jpeg\",\"data\":\"{}\"}}]}}}}", base64(jpeg))
}

/// texto escrito no meio da sessão: entra como um turno do usuário (sem áudio)
pub fn texto(_cfg: &Config, t: &str) -> String {
    format!(
        "{{\"clientContent\":{{\"turns\":[{{\"role\":\"user\",\"parts\":[{{\"text\":{}}}]}}],\"turnComplete\":true}}}}",
        json_str(t)
    )
}

/// os textos que o modelo escreveu nesta mensagem
pub fn textos(_cfg: &Config, bruto: &str) -> Vec<String> {
    let mut saida = Vec::new();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(bruto) else { return saida };
    let partes = v
        .get("serverContent")
        .and_then(|s| s.get("modelTurn"))
        .and_then(|m| m.get("parts"))
        .and_then(|p| p.as_array());
    if let Some(ps) = partes {
        for p in ps {
            if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
                if !t.trim().is_empty() {
                    saida.push(t.to_string());
                }
            }
        }
    }
    saida
}

/// as legendas: o que a pessoa falou (entrada) e o que o Jarvis está falando (saída)
pub fn transcricoes(_cfg: &Config, bruto: &str) -> Vec<(bool, String)> {
    let mut saida = Vec::new();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(bruto) else { return saida };
    let Some(sc) = v.get("serverContent") else { return saida };
    if let Some(t) = sc.get("inputTranscription").and_then(|x| x.get("text")).and_then(|x| x.as_str()) {
        if !t.trim().is_empty() {
            saida.push((true, t.to_string()));
        }
    }
    if let Some(t) = sc.get("outputTranscription").and_then(|x| x.get("text")).and_then(|x| x.as_str()) {
        if !t.trim().is_empty() {
            saida.push((false, t.to_string()));
        }
    }
    saida
}

/// o áudio da resposta (PCM16 mono) que veio nesta mensagem, com a taxa que o serviço mandou
pub fn audio_parts(_cfg: &Config, bruto: &str) -> Vec<(Vec<u8>, u32)> {
    let mut saida = Vec::new();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(bruto) else { return saida };
    let Some(ps) = v
        .get("serverContent")
        .and_then(|s| s.get("modelTurn"))
        .and_then(|m| m.get("parts"))
        .and_then(|p| p.as_array())
    else {
        return saida;
    };
    for p in ps {
        let Some(d) = p.get("inlineData") else { continue };
        let Some(b64) = d.get("data").and_then(|x| x.as_str()) else { continue };
        if b64.is_empty() {
            continue;
        }
        let mime = d.get("mimeType").and_then(|x| x.as_str()).unwrap_or("");
        if !mime.starts_with("audio/") {
            continue; // a imagem (se voltar) não é para tocar
        }
        let taxa = mime
            .split("rate=")
            .nth(1)
            .and_then(|x| x.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|x| x.parse::<u32>().ok())
            .filter(|x| (8000..=48000).contains(x))
            .unwrap_or(24000);
        let pcm = de_base64(b64);
        if !pcm.is_empty() {
            saida.push((pcm, taxa));
        }
    }
    saida
}

/// se a mensagem traz toolCall, executa cada funcao e devolve o JSON do toolResponse
pub fn tool_response(_cfg: &Config, bruto: &str, brain: &dyn Brain) -> Option<String> {
    let v = serde_json::from_str::<serde_json::Value>(bruto).ok()?;
    let chamadas = v.get("toolCall")?.get("functionCalls")?.as_array()?;
    if chamadas.is_empty() {
        return None;
    }
    let mut respostas = Vec::new();
    for c in chamadas {
        let id = c.get("id").and_then(|x| x.as_str()).unwrap_or("");
        let nome = c.get("name").and_then(|x| x.as_str()).unwrap_or("");
        let args = c.get("args").map(|a| a.to_string()).unwrap_or_else(|| "{}".to_string());
        let resultado = brain.ferramenta(nome, &args);
        respostas.push(format!(
            "{{\"id\":{},\"name\":{},\"response\":{{\"result\":{}}}}}",
            json_str(id),
            json_str(nome),
            json_str(&resultado)
        ));
    }
    Some(format!("{{\"toolResponse\":{{\"functionResponses\":[{}]}}}}", respostas.join(",")))
}

#[cfg(test)]
mod testes {
    use super::*;

    struct B;
    impl Brain for B {
        fn texto(&self, _t: &str) {}
        fn ferramenta(&self, nome: &str, args: &str) -> String {
            format!("{nome}:{args}")
        }
    }

    fn cfg() -> Config {
        Config { provedor: crate::Provedor::Gemini, chave: "k".into(), modelo: "gemini-2.0-flash-exp".into(), fps: 1, sistema: "oi".into(), voz: "Puck".into(), workspace: String::new(), gate_voz: None, mudo_ate: None, barge_in: false }
    }

    #[test]
    fn setup_tem_modelo_voz_e_ferramentas() {
        let s = setup(&cfg());
        assert!(s.contains("models/gemini-2.0-flash-exp"));
        assert!(s.contains("functionDeclarations"));
        assert!(s.contains("\"AUDIO\""), "a resposta tem de ser falada: {s}");
        assert!(s.contains("Puck"));
        assert!(s.contains("outputAudioTranscription"));
        assert!(serde_json::from_str::<serde_json::Value>(&s).is_ok());
    }

    #[test]
    fn le_texto_e_executa_ferramenta() {
        let cfg = cfg();
        let msg = r#"{"serverContent":{"modelTurn":{"parts":[{"text":"abrindo"}]}}}"#;
        assert_eq!(textos(&cfg, msg), vec!["abrindo".to_string()]);
        let tc = r#"{"toolCall":{"functionCalls":[{"id":"1","name":"act","args":{"action":"click","target":"Send"}}]}}"#;
        let r = tool_response(&cfg, tc, &B).unwrap();
        assert!(r.contains("\"id\":\"1\""));
        assert!(r.contains("act:"));
        assert!(serde_json::from_str::<serde_json::Value>(&r).is_ok());
    }

    #[test]
    fn le_audio_da_resposta_e_as_legendas() {
        let cfg = cfg();
        let pcm = vec![1u8, 2, 3, 4, 5];
        let msg = format!(
            "{{\"serverContent\":{{\"modelTurn\":{{\"parts\":[{{\"inlineData\":{{\"mimeType\":\"audio/pcm;rate=24000\",\"data\":\"{}\"}}}}]}}}}}}",
            base64(&pcm)
        );
        let a = audio_parts(&cfg, &msg);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].0, pcm);
        assert_eq!(a[0].1, 24000);
        let tr = r#"{"serverContent":{"inputTranscription":{"text":"abre o chrome"},"outputTranscription":{"text":"abrindo"}}}"#;
        let t = transcricoes(&cfg, tr);
        assert_eq!(t.len(), 2);
        assert!(t[0].0 && t[1].0 == false);
        assert_eq!(t[0].1, "abre o chrome");
    }

    #[test]
    fn imagem_nao_vira_som() {
        let cfg = cfg();
        let msg = r#"{"serverContent":{"modelTurn":{"parts":[{"inlineData":{"mimeType":"image/jpeg","data":"aGk="}}]}}}"#;
        assert!(audio_parts(&cfg, msg).is_empty());
    }
}
