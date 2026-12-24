//! Macros do assistente: gravar uma sequência de ações feita na tela e repeti-la depois com um nome.
//!
//! Pedido no espírito do MiniSkydive ("aprende com o que já foi feito"): em vez de o modelo redescobrir os mesmos
//! cliques toda vez, a pessoa diz "começa a gravar", faz o trabalho, diz "salva como organizar notas" e na próxima vez
//! basta "toca organizar notas".
//!
//! - A gravação pega só o que age na tela (drive_act e drive_wait), com os mesmos argumentos que o modelo usou.
//! - A reprodução passa pelo Nova Drive como qualquer ação: respeita o nível de permissão, a trava de risco, o
//!   "PAUSED" quando a pessoa encosta no mouse e a auditoria.
//! - Ficam em `%LOCALAPPDATA%\Nova\macros.json`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone)]
pub struct Macro {
    pub nome: String,
    pub criado: u64,
    pub passos: Vec<(String, String)>,
}

fn arq() -> std::path::PathBuf {
    let p = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova");
    let _ = std::fs::create_dir_all(&p);
    p.join("macros.json")
}

fn lista_slot() -> &'static Mutex<Vec<Macro>> {
    static L: OnceLock<Mutex<Vec<Macro>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(carrega_do_disco()))
}

fn rec_slot() -> &'static Mutex<Option<Vec<(String, String)>>> {
    static R: OnceLock<Mutex<Option<Vec<(String, String)>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}

/// tocando uma macro agora: não grava os próprios passos da reprodução
static TOCANDO: AtomicBool = AtomicBool::new(false);

fn agora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn carrega_do_disco() -> Vec<Macro> {
    let Ok(txt) = std::fs::read_to_string(arq()) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { return Vec::new() };
    let Some(itens) = v.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for it in itens {
        let nome = it.get("nome").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if nome.is_empty() {
            continue;
        }
        let criado = it.get("criado").and_then(|x| x.as_u64()).unwrap_or(0);
        let passos = it
            .get("passos")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        let t = p.get("t").and_then(|x| x.as_str())?.to_string();
                        let a = p.get("a").and_then(|x| x.as_str()).unwrap_or("{}").to_string();
                        Some((t, a))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        out.push(Macro { nome, criado, passos });
    }
    out
}

fn grava_no_disco(v: &[Macro]) {
    let itens: Vec<serde_json::Value> = v
        .iter()
        .map(|m| {
            serde_json::json!({
                "nome": m.nome,
                "criado": m.criado,
                "passos": m.passos.iter().map(|(t, a)| serde_json::json!({"t": t, "a": a})).collect::<Vec<_>>(),
            })
        })
        .collect();
    if let Ok(txt) = serde_json::to_string_pretty(&serde_json::Value::Array(itens)) {
        let _ = std::fs::write(arq(), txt);
    }
}

/// está gravando?
pub fn gravando() -> bool {
    rec_slot().lock().map(|r| r.is_some()).unwrap_or(false)
}

/// começa a gravar (de novo enquanto grava: recomeça do zero)
pub fn comeca() -> String {
    if TOCANDO.load(Ordering::SeqCst) {
        return "a macro está tocando; espere terminar".into();
    }
    *rec_slot().lock().unwrap() = Some(Vec::new());
    "gravando: faça o que quiser na tela e depois salve com um nome".into()
}

/// um passo executado entra na gravação (chamado pelo Nova Drive; só o que age na tela)
pub fn grava(ferramenta: &str, args: &str) {
    if !gravando() || TOCANDO.load(Ordering::SeqCst) {
        return;
    }
    if !matches!(ferramenta, "drive_act" | "drive_wait") {
        return;
    }
    let a: String = args.chars().take(1200).collect();
    if let Ok(mut r) = rec_slot().lock() {
        if let Some(v) = r.as_mut() {
            if v.len() < 40 {
                v.push((ferramenta.to_string(), a));
            }
        }
    }
}

/// cancela a gravação
pub fn cancela() -> String {
    *rec_slot().lock().unwrap() = None;
    "gravação cancelada".into()
}

/// salva a gravação com um nome (substitui a de mesmo nome)
pub fn salva(nome: &str) -> String {
    let nome = nome.trim();
    if nome.is_empty() {
        return "faltou o nome da macro".into();
    }
    let passos = match rec_slot().lock().unwrap().take() {
        Some(v) => v,
        None => return "não estava gravando".into(),
    };
    if passos.is_empty() {
        return "nada foi gravado (nenhuma ação na tela)".into();
    }
    let n = passos.len();
    let mut lista = lista_slot().lock().unwrap();
    lista.retain(|m| m.nome.to_lowercase() != nome.to_lowercase());
    lista.push(Macro { nome: nome.to_string(), criado: agora(), passos });
    if lista.len() > 60 {
        lista.remove(0);
    }
    grava_no_disco(&lista);
    format!("macro \"{nome}\" salva com {n} passo(s)")
}

/// toca uma macro pelo nome (passo a passo, com uma pausa curta entre eles)
pub fn toca(nome: &str) -> String {
    let alvo = lista_slot()
        .lock()
        .unwrap()
        .iter()
        .find(|m| m.nome.to_lowercase() == nome.trim().to_lowercase())
        .cloned();
    let Some(m) = alvo else {
        return format!("não achei a macro \"{nome}\" (veja as que existem com list)");
    };
    if m.passos.is_empty() {
        return format!("a macro \"{}\" está vazia", m.nome);
    }
    if !crate::permissoes::pode_agir() {
        return crate::permissoes::recusa("macro");
    }
    TOCANDO.store(true, Ordering::SeqCst);
    let mut feitos = 0;
    let mut falhou = String::new();
    for (i, (t, a)) in m.passos.iter().enumerate() {
        std::thread::sleep(std::time::Duration::from_millis(if i == 0 { 120 } else { 320 }));
        let r = crate::drive::executar(t, a);
        if r.starts_with("ERROR") || r.starts_with("BLOCKED") || r.starts_with("NOT RUN") || r.contains("verify=failed") {
            falhou = format!("parou no passo {} de {}: {}", i + 1, m.passos.len(), r.chars().take(220).collect::<String>());
            break;
        }
        feitos += 1;
    }
    TOCANDO.store(false, Ordering::SeqCst);
    crate::visao::registra_acao(&format!("macro \"{}\" tocada ({feitos}/{} passos)", m.nome, m.passos.len()));
    if falhou.is_empty() {
        format!("macro \"{}\" terminou ({feitos} passos)", m.nome)
    } else {
        format!("macro \"{}\": {falhou}", m.nome)
    }
}

/// as macros salvas, uma por linha
pub fn lista() -> String {
    let lista = lista_slot().lock().unwrap();
    if lista.is_empty() {
        return "nenhuma macro salva ainda".into();
    }
    let mut s = String::from("macros salvas:\n");
    for m in lista.iter().rev().take(30) {
        s.push_str(&format!("- \"{}\" ({} passos)\n", m.nome, m.passos.len()));
    }
    s.trim_end().to_string()
}

pub fn remove(nome: &str) -> String {
    let mut lista = lista_slot().lock().unwrap();
    let antes = lista.len();
    lista.retain(|m| m.nome.to_lowercase() != nome.trim().to_lowercase());
    if lista.len() == antes {
        return format!("não achei a macro \"{nome}\"");
    }
    grava_no_disco(&lista);
    format!("macro \"{nome}\" apagada")
}

/// o comando @macro (e o que o modelo escreve nas instruções)
pub fn comando(sub: &str, arg: &str) -> String {
    match sub {
        "rec" | "record" | "gravar" | "start" => {
            if matches!(arg.trim(), "start" | "comecar" | "começar" | "") {
                comeca()
            } else {
                comeca()
            }
        }
        "stop" | "save" | "salvar" | "salva" => {
            let nome = arg.trim().trim_start_matches("como ").trim_start_matches("as ").trim();
            salva(nome)
        }
        "cancel" | "cancelar" => cancela(),
        "play" | "tocar" | "toca" | "run" => toca(arg.trim()),
        "list" | "lista" => lista(),
        "remove" | "delete" | "apagar" | "apaga" => remove(arg.trim()),
        outro => format!("use @macro rec | @macro save <nome> | @macro play <nome> | @macro list | @macro remove <nome> (recebi \"{outro}\")"),
    }
}

/// a ferramenta drive_macro do modo agente (mesmas operações do @macro, em JSON)
pub fn ferramenta(args: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    let acao = v.get("action").and_then(|x| x.as_str()).unwrap_or("list");
    let nome = v.get("name").and_then(|x| x.as_str()).unwrap_or("");
    match acao {
        "record_start" => comeca(),
        "record_stop" => salva(nome),
        "cancel" => cancela(),
        "play" => toca(nome),
        "remove" => remove(nome),
        _ => lista(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn passa_pelo_formato_do_disco() {
        let v = vec![Macro {
            nome: "organizar notas".into(),
            criado: 1,
            passos: vec![("drive_act".into(), "{\"action\":\"click\",\"target\":\"Nova nota\"}".into())],
        }];
        // o mesmo formato que grava_no_disco produz e carrega_do_disco entende
        let itens: Vec<serde_json::Value> = v
            .iter()
            .map(|m| serde_json::json!({"nome": m.nome, "criado": m.criado, "passos": m.passos.iter().map(|(t, a)| serde_json::json!({"t": t, "a": a})).collect::<Vec<_>>()}))
            .collect();
        let txt = serde_json::to_string(&serde_json::Value::Array(itens)).unwrap();
        let lido = serde_json::from_str::<serde_json::Value>(&txt).unwrap();
        let p = &lido.as_array().unwrap()[0];
        assert_eq!(p.get("nome").unwrap().as_str(), Some("organizar notas"));
        assert_eq!(p.get("passos").unwrap().as_array().unwrap().len(), 1);
    }
}
