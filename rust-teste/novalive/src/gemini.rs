//! As mensagens do Gemini Live (BidiGenerateContent) e a leitura das respostas.
//! O audio vai a 16 kHz PCM16 e a tela como JPEG; as respostas vem em `serverContent` (texto) e
//! `toolCall` (funcoes), que o Jarvis executa na hora pelo nova-drive.

use crate::{base64, Brain, Config};

const FERRAMENTAS: &str = r#"[
 {"name":"act","description":"Perform one UI action on the user's Windows desktop. Use action=click with target (visible text) or x,y; action=type with text; action=keys with keys (e.g. ctrl+s); action=scroll with direction and amount; action=drag with from and to. Clicking by target text uses UI Automation InvokePattern first.","parameters":{"type":"object","properties":{"action":{"type":"string","enum":["click","double_click","right_click","type","keys","scroll","drag","focus"]},"target":{"type":"string"},"x":{"type":"integer"},"y":{"type":"integer"},"text":{"type":"string"},"keys":{"type":"string"},"direction":{"type":"string","enum":["up","down"]},"amount":{"type":"integer"},"from":{"type":"array","items":{"type":"integer"}},"to":{"type":"array","items":{"type":"integer"}},"window":{"type":"string"}},"required":["action"]}},
 {"name":"find","description":"Find a control by its visible text on the screen and return its position.","parameters":{"type":"object","properties":{"text":{"type":"string"},"window":{"type":"string"}},"required":["text"]}},
 {"name":"read","description":"Read the controls of a window as compact text (id, role, name, value, bbox). Use it to see what is on screen before acting.","parameters":{"type":"object","properties":{"window":{"type":"string"},"max_nodes":{"type":"integer"}}}}
]"#;

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

/// o primeiro quadro: modelo, instrucoes e as ferramentas
pub fn setup(cfg: &Config) -> String {
    let modelo = if cfg.modelo.trim().is_empty() {
        "models/gemini-2.0-flash-exp".to_string()
    } else if cfg.modelo.starts_with("models/") {
        cfg.modelo.trim().to_string()
    } else {
        format!("models/{}", cfg.modelo.trim())
    };
    let sistema = if cfg.sistema.trim().is_empty() { "You are Jarvis, a concise voice assistant living in the Nova desktop." } else { cfg.sistema.as_str() };
    format!(
        "{{\"setup\":{{\"model\":{},\"generationConfig\":{{\"responseModalities\":[\"TEXT\"]}},\"systemInstruction\":{{\"parts\":[{{\"text\":{}}}]}},\"tools\":[{{\"functionDeclarations\":{FERRAMENTAS}}}]}}}}",
        json_str(&modelo),
        json_str(sistema)
    )
}

pub fn audio(_cfg: &Config, pcm: &[u8]) -> String {
    format!("{{\"realtimeInput\":{{\"mediaChunks\":[{{\"mimeType\":\"audio/pcm;rate=16000\",\"data\":\"{}\"}}]}}}}", base64(pcm))
}

pub fn quadro(_cfg: &Config, jpeg: &[u8]) -> String {
    format!("{{\"realtimeInput\":{{\"mediaChunks\":[{{\"mimeType\":\"image/jpeg\",\"data\":\"{}\"}}]}}}}", base64(jpeg))
}

pub fn texto(_cfg: &Config, t: &str) -> String {
    format!("{{\"realtimeInput\":{{\"text\":{}}}}}", json_str(t))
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

    #[test]
    fn setup_tem_modelo_e_ferramentas() {
        let cfg = Config { provedor: crate::Provedor::Gemini, chave: "k".into(), modelo: "gemini-2.0-flash-exp".into(), fps: 1, sistema: "oi".into() };
        let s = setup(&cfg);
        assert!(s.contains("models/gemini-2.0-flash-exp"));
        assert!(s.contains("functionDeclarations"));
        assert!(serde_json::from_str::<serde_json::Value>(&s).is_ok());
    }

    #[test]
    fn le_texto_e_executa_ferramenta() {
        let cfg = Config { provedor: crate::Provedor::Gemini, chave: "k".into(), modelo: "m".into(), fps: 1, sistema: String::new() };
        let msg = r#"{"serverContent":{"modelTurn":{"parts":[{"text":"abrindo"}]}}}"#;
        assert_eq!(textos(&cfg, msg), vec!["abrindo".to_string()]);
        let tc = r#"{"toolCall":{"functionCalls":[{"id":"1","name":"act","args":{"action":"click","target":"Send"}}]}}"#;
        let r = tool_response(&cfg, tc, &B).unwrap();
        assert!(r.contains("\"id\":\"1\""));
        assert!(r.contains("act:"));
        // o resultado vira JSON valido
        assert!(serde_json::from_str::<serde_json::Value>(&r).is_ok());
    }
}
