//! assistente.cpp: o que a IA da Ilha guarda para a pessoa (pedido de 01/12/2026: "deixar a ilha completa", como o app do
//! vídeo): tarefas, lembretes, hábitos, memória (fatos que ela deve lembrar) e rotinas (quando eu disser X, faça Y). Tudo num
//! arquivo só, %APPDATA%\Shell\assistente.bin, cifrado com o DPAPI (só esta conta deste PC abre) — o mesmo do C++.
//! A IA mexe por comandos @ (`executa`); a aba "Assistente" da ilha mostra e deixa marcar/apagar com o mouse.
//! Formato (antes de cifrar, UTF-8), uma linha por item, campos separados por tabulação:
//!   T <0|1 feita> <criada aaaa-mm-dd> <texto>      L <aaaa-mm-dd hh:mm> <0|1 avisado> <texto>
//!   H <nome> <dias feitos aaaa-mm-dd separados por vírgula>      M <texto>      R <gatilho> <o que fazer>
//! Só a thread da interface do Shell mexe nestas listas.
#![allow(dead_code)]

use std::ffi::c_void;

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Security::Cryptography::*;
use comum::windows::Win32::System::SystemInformation::GetLocalTime;
use comum::*;

use crate::log;

#[derive(Clone, Default)]
pub struct Tarefa {
    pub texto: String,
    pub feita: bool,
    pub criada: String,
    /// "aaaa-mm-dd" ou "aaaa-mm-dd hh:mm" (opcional)
    pub prazo: String,
}
#[derive(Clone, Default)]
pub struct Lembrete {
    pub texto: String,
    pub quando: String, // "aaaa-mm-dd hh:mm" (hora local)
    pub avisado: bool,
}
#[derive(Clone, Default)]
pub struct Habito {
    pub nome: String,
    pub dias: Vec<String>, // dias feitos, "aaaa-mm-dd"
}
#[derive(Clone, Default)]
pub struct Rotina {
    pub gatilho: String,
    pub acao: String,
}
/// 结构化长期记忆条目：区分事实/偏好/长期指令/习惯/联系人，可带标签与过期日期，便于检索、遗忘与隐私控制
#[derive(Clone, Default, Debug)]
pub struct Memoria {
    pub texto: String,
    pub tipo: String,
    pub criado: String,
    pub expira: String,
    pub tags: Vec<String>,
}

#[derive(Default)]
pub struct Dados {
    lido: bool,
    pub tarefas: Vec<Tarefa>,
    pub lembretes: Vec<Lembrete>,
    pub habitos: Vec<Habito>,
    pub memoria: Vec<String>,
    pub memorias: Vec<Memoria>,
    pub rotinas: Vec<Rotina>,
    /// apps e pedidos que a pessoa mais usa (aprendido sozinho: nome, vezes)
    pub uso: Vec<(String, i32)>,
    /// quantas conversas já terminaram (para a reflexão de tempos em tempos)
    pub turnos: i32,
    /// como a pessoa prefere ser chamada (aprendido de "me chame de..." / "my name is...")
    pub apelido: String,
    /// os pontos do mascote (nível)
    pub xp: i32,
}
static D: Global<Option<Dados>> = Global::new(None);
/// as listas (lidas do arquivo na primeira vez)
pub fn dados() -> &'static mut Dados {
    let d = D.get().get_or_insert_with(Dados::default);
    if !d.lido {
        d.lido = true;
        // as fotos (guia, GitHub) não leem as tarefas, lembretes e memória reais: só o que o modo foto põe de exemplo
        if !crate::shell::foto() {
            carrega(d);
            // 旧数据里同一条偏好被不同措辞反复写入（如 6 条“喜欢深色模式”）：加载时合并并落盘
            if deduplica_memorias(d) {
                salva();
            }
        }
    }
    d
}

fn arquivo() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Shell").join("assistente.bin")
}
fn limpo(t: &str) -> String {
    t.replace(['\t', '\r', '\n'], " ").trim().to_string()
}
fn minusculo(t: &str) -> String {
    const DE: &str = "áàâãäéèêëíìîïóòôõöúùûüç";
    const PA: &str = "aaaaaeeeeiiiiooooouuuuc";
    t.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| DE.chars().position(|x| x == c).and_then(|i| PA.chars().nth(i)).unwrap_or(c))
        .collect()
}
/// o item pelo número (1, 2...) ou pelo pedaço do texto (sem acento nem maiúscula)
fn acha<T>(v: &[T], pedido: &str, texto: impl Fn(&T) -> String) -> Option<usize> {
    let q = minusculo(&limpo(pedido));
    if q.is_empty() {
        return None;
    }
    if q.chars().all(|c| c.is_ascii_digit()) {
        let n = q.parse::<usize>().ok()?;
        return if n >= 1 && n <= v.len() { Some(n - 1) } else { None };
    }
    let t: Vec<String> = v.iter().map(|x| minusculo(&texto(x))).collect();
    t.iter().position(|x| *x == q).or_else(|| t.iter().position(|x| x.contains(&q))).or_else(|| t.iter().position(|x| !x.is_empty() && q.contains(x.as_str())))
}

// ---- datas em hora local, sem biblioteca: dias desde 1970 (algoritmo de Howard Hinnant)
fn dias_de(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
fn data_de(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}
/// "aaaa-mm-dd hh:mm" daqui a `minutos` (hora local); so_dia: só "aaaa-mm-dd"
fn agora(minutos: i64, so_dia: bool) -> String {
    let st = unsafe { GetLocalTime() };
    let total = dias_de(st.wYear as i64, st.wMonth as i64, st.wDay as i64) * 1440 + st.wHour as i64 * 60 + st.wMinute as i64 + minutos;
    let (y, m, d) = data_de(total.div_euclid(1440));
    let r = total.rem_euclid(1440);
    if so_dia {
        format!("{y:04}-{m:02}-{d:02}")
    } else {
        format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", r / 60, r % 60)
    }
}
fn ontem(dia: &str) -> String {
    let p = |a: usize, b: usize| dia.get(a..b).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    if dia.len() < 10 {
        return String::new();
    }
    let (y, m, d) = data_de(dias_de(p(0, 4), p(5, 7), p(8, 10)) - 1);
    format!("{y:04}-{m:02}-{d:02}")
}
pub fn hoje() -> String {
    agora(0, true)
}
/// dias seguidos feitos até hoje (ou até ontem, se hoje ainda não foi)
pub fn sequencia(h: &Habito) -> i32 {
    let feito = |x: &str| h.dias.iter().any(|d| d == x);
    let mut d = hoje();
    if !feito(&d) {
        d = ontem(&d);
    }
    let mut n = 0;
    while !d.is_empty() && feito(&d) && n < 3650 {
        n += 1;
        d = ontem(&d);
    }
    n
}

/// "aaaa-mm-dd hh:mm" com dígitos ASCII e separadores nos lugares certos: as fatias por byte usadas
/// na formatação ([..10], [8..10], [5..7], [11..]) só são seguras assim
fn quando_valido(q: &str) -> bool {
    let b = q.as_bytes();
    b.len() == 16
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b' '
        && b[13] == b':'
        && b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7 | 10 | 13) || c.is_ascii_digit())
}

fn carrega(d: &mut Dados) {
    let Ok(b) = std::fs::read(arquivo()) else { return };
    if b.is_empty() || b.len() >= 8 << 20 {
        return;
    }
    let t = unsafe {
        let inb = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptUnprotectData(&inb, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).is_err() {
            log!("assistente: não abriu o arquivo");
            return;
        }
        let s = String::from_utf8_lossy(std::slice::from_raw_parts(out.pbData, out.cbData as usize)).to_string();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        let _ = LocalFree(HLOCAL(out.pbData as *mut c_void));
        s
    };
    for l in t.split('\n') {
        let c: Vec<&str> = l.split('\t').collect();
        match (c[0], c.len()) {
            ("T", n) if n >= 4 => d.tarefas.push(Tarefa { texto: c[3].into(), feita: c[1] == "1", criada: c[2].into(), prazo: c.get(4).map(|x| x.to_string()).unwrap_or_default() }),
            ("L", n) if n >= 4 => {
                if quando_valido(c[1]) {
                    d.lembretes.push(Lembrete { texto: c[3].into(), quando: c[1].into(), avisado: c[2] == "1" });
                } else {
                    log!("assistente: lembrete com data inválida ignorado");
                }
            }
            ("H", n) if n >= 2 => d.habitos.push(Habito { nome: c[1].into(), dias: c.get(2).map(|x| x.split(',').filter(|s| !s.is_empty()).map(String::from).collect()).unwrap_or_default() }),
            ("M", n) if n >= 2 => d.memoria.push(c[1].into()),
            ("E", n) if n >= 4 => {
                let tags: Vec<String> = c.get(5).map(|x| x.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
                if !c[1].trim().is_empty() {
                    d.memorias.push(Memoria {
                        texto: c[1].to_string(),
                        tipo: if c[2].trim().is_empty() { "fact".into() } else { c[2].trim().to_lowercase() },
                        criado: c[3].to_string(),
                        expira: c.get(4).map(|s| s.to_string()).unwrap_or_default(),
                        tags,
                    });
                }
            }
            ("R", n) if n >= 3 => d.rotinas.push(Rotina { gatilho: c[1].into(), acao: c[2].into() }),
            ("U", n) if n >= 3 => {
                let vezes = c[1].trim().parse::<i32>().unwrap_or(1).max(1);
                let chave = c[2].trim().to_string();
                if !chave.is_empty() {
                    d.uso.push((chave, vezes));
                }
            }
            ("S", n) if n >= 2 => d.turnos = c[1].trim().parse().unwrap_or(0),
            ("N", n) if n >= 2 => d.apelido = c[1].trim().to_string(),
            ("X", n) if n >= 2 => d.xp = c[1].trim().parse().unwrap_or(0),
            _ => {}
        }
    }
    log!(
        "assistente: {} tarefas, {} lembretes, {} hábitos, {} na memória, {} rotinas, {} usos",
        d.tarefas.len(),
        d.lembretes.len(),
        d.habitos.len(),
        d.memoria.len(),
        d.rotinas.len(),
        d.uso.len()
    );
}

/// 语音/工具直接保存一条用户偏好或事实（SayHand 的 remember/preferences 语义）
pub fn lembrar(texto: &str) -> String {
    let t = texto.trim().trim_start_matches('@').trim().to_string();
    if t.is_empty() {
        return "ERROR: remember needs text".into();
    }
    let d = dados();
    let ja = d.memoria.iter().any(|m| mem_duplicada(m.trim_start_matches(MARCA_AUTO), &t)) || d.memorias.iter().any(|m| mem_duplicada(&m.texto, &t));
    if !ja {
        d.memoria.push(t.clone());
        if d.memoria.len() > 200 {
            d.memoria.remove(0);
        }
        salva();
    }
    format!("已记住：{t}")
}

/// 结构化长期记忆（drive_remember / @remember 带类别时使用）：按类型/标签/过期日保存，自动去重
pub fn lembrar_estruturado(texto: &str, tipo: &str, tags: &str, expira: &str) -> String {
    let t = limpo(texto).trim_start_matches('@').trim().to_string();
    if t.is_empty() {
        return "ERROR: remember needs text".into();
    }
    let tipo_norm = match minusculo(tipo).trim() {
        "preference" | "preferencia" | "偏好" => "preference",
        "instruction" | "instrucao" | "rule" | "指令" | "长期指令" => "instruction",
        "habit" | "habito" | "习惯" => "habit",
        "contact" | "contato" | "联系人" | "person" => "contact",
        "task_note" | "episode" => "episode",
        _ => "fact",
    };
    let exp = limpo(expira);
    let exp_valida = if exp.len() >= 10 && exp.as_bytes()[4] == b'-' && exp.as_bytes()[7] == b'-' { exp.chars().take(10).collect::<String>() } else { String::new() };
    let tag_list: Vec<String> = tags.split([',', '，', ';', ' ']).map(|s| limpo(s)).filter(|s| !s.is_empty()).take(12).collect();
    let d = dados();
    let nova = Memoria { texto: t.clone(), tipo: tipo_norm.to_string(), criado: hoje(), expira: exp_valida.clone(), tags: tag_list };
    // 与已有结构化记忆近似重复（同一条偏好被换措辞重复说）：合并到已有条目，保留更完整的文本并合并标签
    if let Some(pos) = d.memorias.iter().position(|m| mem_duplicada(&m.texto, &t)) {
        let mudou = mem_mescla_em(&mut d.memorias[pos], &nova);
        if mudou {
            salva();
        }
        let final_txt = d.memorias[pos].texto.clone();
        return format!("已记住（{}）：{}{}（已合并到已有记忆）", tipo_norm, final_txt, if exp_valida.is_empty() { String::new() } else { format!("（有效期至 {exp_valida}）") });
    }
    // 与简单记忆列表重复：不再重复写结构化条目
    if d.memoria.iter().any(|m| mem_duplicada(m.trim_start_matches(MARCA_AUTO), &t)) {
        return format!("已记住（{}）：{}（已有相同记忆）", tipo_norm, t);
    }
    d.memorias.push(nova);
    if d.memorias.len() > 150 {
        d.memorias.remove(0);
    }
    salva();
    format!("已记住（{}）：{}{}", tipo_norm, t, if exp_valida.is_empty() { String::new() } else { format!("（有效期至 {exp_valida}）") })
}

/// 供工具调用（drive_remember / live remember）统一解析：支持 action=list|search、kind/tipo、tags、expires
pub fn lembrar_de_args(args: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    let acao = v.get("action").and_then(|x| x.as_str()).unwrap_or("add").to_lowercase();
    if matches!(acao.as_str(), "list" | "search" | "all" | "listar" | "buscar") {
        let q = v.get("query").or_else(|| v.get("text")).and_then(|x| x.as_str()).unwrap_or("");
        return memorias_relatorio(q);
    }
    let texto = v.get("text").and_then(|x| x.as_str()).unwrap_or("").trim();
    let tipo = v.get("kind").or_else(|| v.get("type")).or_else(|| v.get("tipo")).and_then(|x| x.as_str()).unwrap_or("fact");
    let tags = v.get("tags").map(|t| match t {
        serde_json::Value::Array(a) => a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(","),
        serde_json::Value::String(s) => s.clone(),
        _ => String::new(),
    }).unwrap_or_default();
    let expira = v.get("expires").or_else(|| v.get("expiry")).or_else(|| v.get("expira")).and_then(|x| x.as_str()).unwrap_or("");
    if v.get("kind").is_some() || v.get("type").is_some() || v.get("tags").is_some() || v.get("expires").is_some() || v.get("expiry").is_some() {
        return lembrar_estruturado(texto, tipo, &tags, expira);
    }
    lembrar(texto)
}

/// 列出/搜索结构化长期记忆（drive_remember action=list/search 使用）
pub fn memorias_relatorio(consulta: &str) -> String {
    let q = minusculo(&limpo(consulta));
    let d = dados();
    let h = hoje();
    let mut out = String::new();
    for (i, m) in d.memorias.iter().enumerate() {
        if !m.expira.is_empty() && m.expira.as_str() < h.as_str() {
            continue;
        }
        let linha = format!("{} {} [{}] {}{}", i + 1, m.texto, m.tipo, if m.expira.is_empty() { String::new() } else { format!(" (expires {})", m.expira) }, if m.tags.is_empty() { String::new() } else { format!(" #{}", m.tags.join(" #")) });
        if q.is_empty() || minusculo(&linha).contains(&q) {
            out += &format!("{linha}\n");
        }
    }
    for (i, m) in d.memoria.iter().enumerate() {
        let linha = format!("{} {}{}", i + 1, m.trim_start_matches(MARCA_AUTO), if m.starts_with(MARCA_AUTO) { " [auto]" } else { "" });
        if !q.is_empty() && !minusculo(&linha).contains(&q) {
            continue;
        }
        if q.is_empty() || minusculo(&linha).contains(&q) {
            out += &format!("{linha}\n");
        }
    }
    if out.is_empty() {
        "no memories found".into()
    } else {
        out
    }
}

/// 删除记忆里包含某段文字的条目（同时清理结构化与自动学习记忆）
pub fn esquecer(alvo: &str) -> String {
    let a = alvo.trim();
    if a.is_empty() {
        return "ERROR: forget needs text".into();
    }
    let d = dados();
    let antes = d.memoria.len() + d.memorias.len();
    let low = a.to_lowercase();
    d.memoria.retain(|m| !m.to_lowercase().contains(&low));
    d.memorias.retain(|m| !m.texto.to_lowercase().contains(&low));
    if d.memoria.len() + d.memorias.len() < antes {
        salva();
        format!("已忘记包含「{a}」的记忆")
    } else {
        format!("没有找到包含「{a}」的记忆")
    }
}

pub fn salva() {
    if crate::shell::foto() {
        return; // o modo foto não leu o arquivo: gravar apagaria os dados reais
    }
    let d = dados();
    let mut t = String::new();
    for x in &d.tarefas {
        t += &format!("T\t{}\t{}\t{}{}\n", if x.feita { 1 } else { 0 }, x.criada, limpo(&x.texto), if x.prazo.is_empty() { String::new() } else { format!("\t{}", limpo(&x.prazo)) });
    }
    for x in &d.lembretes {
        t += &format!("L\t{}\t{}\t{}\n", x.quando, if x.avisado { 1 } else { 0 }, limpo(&x.texto));
    }
    for x in &d.habitos {
        t += &format!("H\t{}\t{}\n", limpo(&x.nome), x.dias.join(","));
    }
    for x in &d.memoria {
        t += &format!("M\t{}\n", limpo(x));
    }
    for m in &d.memorias {
        t += &format!("E\t{}\t{}\t{}\t{}\t{}\n", limpo(&m.texto), limpo(&m.tipo), limpo(&m.criado), limpo(&m.expira), limpo(&m.tags.join(",")));
    }
    for x in &d.rotinas {
        t += &format!("R\t{}\t{}\n", limpo(&x.gatilho), limpo(&x.acao));
    }
    for (k, n) in &d.uso {
        t += &format!("U\t{}\t{}\n", n, limpo(k));
    }
    if d.turnos > 0 {
        t += &format!("S\t{}\n", d.turnos);
    }
    if !d.apelido.is_empty() {
        t += &format!("N\t{}\n", limpo(&d.apelido));
    }
    if d.xp > 0 {
        t += &format!("X\t{}\n", d.xp);
    }
    let f = arquivo();
    if t.is_empty() {
        let _ = std::fs::remove_file(&f);
        return;
    }
    unsafe {
        let inb = CRYPT_INTEGER_BLOB { cbData: t.len() as u32, pbData: t.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptProtectData(&inb, w!("Nova"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).is_err() {
            return;
        }
        let tmp = f.with_extension("bin.tmp");
        if std::fs::write(&tmp, std::slice::from_raw_parts(out.pbData, out.cbData as usize)).is_ok() {
            let _ = std::fs::rename(&tmp, &f);
        }
        let _ = LocalFree(HLOCAL(out.pbData as *mut c_void));
    }
}

/// o que a IA precisa saber disto (vai junto com cada pergunta, em inglês como as instruções)
pub fn contexto() -> String {
    let d = dados();
    let mut s = String::new();
    let nome = primeiro_nome();
    if !nome.is_empty() {
        s += &format!("\nThe user's first name: {nome}.");
    }
    s += &agenda();
    // as instruções e fatos guardados à mão (@remember) e o que foi aprendido sozinho pelas conversas (marca [auto])
    let (aprendidos, guardados): (Vec<&String>, Vec<&String>) = d.memoria.iter().partition(|m| m.starts_with("[auto] "));
    if !guardados.is_empty() {
        // GitLab #5: instruções guardadas ("sempre responda em turco") eram lidas como fatos e esquecidas
        s += "\nThings the user asked you to remember (facts about them, and standing instructions: follow every instruction in this list in all your answers):";
        for m in &guardados {
            s += &format!("\n- {m}");
        }
    }
    if !aprendidos.is_empty() {
        s += "\nLearned over time about the user from past conversations (preferences, habits and style — adapt to them naturally in every reply; never recite this list and never say you read notes):";
        for m in aprendidos.iter().take(60) {
            s += &format!("\n- {}", m.trim_start_matches("[auto] "));
        }
    }
    if !d.memorias.is_empty() {
        let h = hoje();
        let validas: Vec<&Memoria> = d.memorias.iter().filter(|m| m.expira.is_empty() || m.expira.as_str() >= h.as_str()).collect();
        if !validas.is_empty() {
            s += "\nStructured long-term memory (typed facts/preferences/instructions; obey instructions and preferences, use facts for context; use drive_forget to remove):";
            for m in validas.iter().take(80) {
                let tags = if m.tags.is_empty() { String::new() } else { format!(" [{}]", m.tags.join(", ")) };
                let exp = if m.expira.is_empty() { String::new() } else { format!(" (expires {})", m.expira) };
                s += &format!("\n- [{}] {}{}{}", m.tipo, m.texto, tags, exp);
            }
        }
    }
    if !d.uso.is_empty() {
        let mut v: Vec<(String, i32)> = d.uso.clone();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        let top: Vec<(String, i32)> = v.into_iter().filter(|x| x.1 >= 2).take(8).collect();
        if !top.is_empty() {
            s += "\nApps and requests this user uses most often (learned from past use; helpful to anticipate habits, but never assume they always want the same):";
            for (k, n) in top {
                s += &format!("\n- {k} ({n}x)");
            }
        }
    }
    if !d.rotinas.is_empty() {
        s += "\nRoutines the user defined (when the user says the trigger, do what it says, with your commands):";
        for r in &d.rotinas {
            s += &format!("\n- \"{}\": {}", r.gatilho, r.acao);
        }
    }
    let ag = agora(0, false);
    for (i, t) in d.tarefas.iter().filter(|t| !t.feita).take(15).enumerate() {
        if i == 0 {
            s += "\nOpen tasks (numbered):";
        }
        s += &format!("\n{}. {}", i + 1, t.texto);
        if !t.prazo.is_empty() {
            let atrasada = if t.prazo.len() >= 16 { t.prazo.as_str() < ag.as_str() } else { t.prazo.as_str() < &ag[..10] };
            s += &format!(" (due {}{})", t.prazo, if atrasada { ", OVERDUE" } else { "" });
        }
    }
    for (i, l) in d.lembretes.iter().filter(|l| !l.avisado).take(10).enumerate() {
        if i == 0 {
            s += "\nUpcoming reminders:";
        }
        s += &format!("\n- {} {}", l.quando, l.texto);
    }
    if !d.habitos.is_empty() {
        s += "\nHabits (done today?, streak in days):";
        let h0 = hoje();
        for h in &d.habitos {
            s += &format!("\n- {}: {}, streak {}", h.nome, if h.dias.contains(&h0) { "done today" } else { "not yet today" }, sequencia(h));
        }
    }
    s
}

// ---- aprender sozinho com o uso: preferências ditas na conversa, apelido, apps/pedidos frequentes e uma reflexão
// periódica do modelo (estilo MiniSkydive / memory reflection): no máximo 2 fatos duráveis a cada 4 conversas

pub const MARCA_AUTO: &str = "[auto] ";

fn mem_norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// 去重键：只取第一分句（括号/逗号/句号等之前），去掉开头的人称主语与常见偏好动词后归一化。
/// 例：「用户喜欢深色模式（暗色主题）」「用户喜欢深色模式（dark mode），界面优先深色」→ 同一个键「深色模式」。
/// 「不喜欢深色模式」不会被剥成「深色模式」，避免把相反偏好误合并。
fn mem_chave(s: &str) -> String {
    let t = s.trim();
    let corte = t.find(['（', '(', '，', ',', '。', '.', ';', '；', '：', ':', '！', '!', '？', '?', '\n']).unwrap_or(t.len());
    let mut n = mem_norm(t[..corte].trim());
    const SUJEITOS: &[&str] = &["theuser", "用户", "使用者", "我", "user"];
    const VERBOS: &[&str] = &["喜欢", "偏好", "偏爱", "希望", "想要", "要求", "习惯", "常用", "使用", "likes", "like", "prefers", "prefer", "wants", "want", "uses", "use"];
    for _ in 0..3 {
        let mut mudou = false;
        for p in SUJEITOS {
            if let Some(r) = n.strip_prefix(p) {
                if !r.is_empty() {
                    n = r.to_string();
                    mudou = true;
                }
                break;
            }
        }
        if !mudou {
            for p in VERBOS {
                if let Some(r) = n.strip_prefix(p) {
                    if !r.is_empty() {
                        n = r.to_string();
                        mudou = true;
                    }
                    break;
                }
            }
        }
        if !mudou {
            break;
        }
    }
    n
}

/// 字符二元组 Dice 相似度（0..1）
fn mem_dice(a: &str, b: &str) -> f32 {
    let ca: Vec<char> = a.chars().collect();
    let cb: Vec<char> = b.chars().collect();
    if ca.len() < 2 || cb.len() < 2 {
        return if a == b { 1.0 } else { 0.0 };
    }
    let ga: Vec<(char, char)> = ca.windows(2).map(|w| (w[0], w[1])).collect();
    let gb: Vec<(char, char)> = cb.windows(2).map(|w| (w[0], w[1])).collect();
    let inter = ga.iter().filter(|g| gb.contains(g)).count();
    (2.0 * inter as f32) / (ga.len() + gb.len()) as f32
}

/// 两条记忆是不是同一条：归一化相等、去重键相同，或整句/键高度相似
fn mem_duplicada(a: &str, b: &str) -> bool {
    let na = mem_norm(a);
    let nb = mem_norm(b);
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    let ka = mem_chave(a);
    let kb = mem_chave(b);
    if !ka.is_empty() && ka == kb {
        return true;
    }
    if ka.chars().count() >= 4 && kb.chars().count() >= 4 && mem_dice(&ka, &kb) >= 0.8 {
        return true;
    }
    let (sa, sb) = (na.chars().count(), nb.chars().count());
    sa >= 8 && sb >= 8 && mem_dice(&na, &nb) >= 0.85
}

/// 把新条目合并进已有重复条目：保留更完整的文本，合并标签，补全类型与过期日
fn mem_mescla_em(existente: &mut Memoria, nova: &Memoria) -> bool {
    let mut mudou = false;
    if nova.texto.chars().count() > existente.texto.chars().count() {
        existente.texto = nova.texto.clone();
        mudou = true;
    }
    if existente.tipo == "fact" && !nova.tipo.is_empty() && nova.tipo != "fact" {
        existente.tipo = nova.tipo.clone();
        mudou = true;
    }
    if existente.expira.is_empty() && !nova.expira.is_empty() {
        existente.expira = nova.expira.clone();
        mudou = true;
    }
    for t in &nova.tags {
        if !existente.tags.contains(t) {
            existente.tags.push(t.clone());
            mudou = true;
        }
    }
    mudou
}

/// 合并重复记忆：结构化列表内近似重复保留信息最完整的一条；简单列表与结构化重复的去重；简单列表内部近似重复也合并
fn deduplica_memorias(d: &mut Dados) -> bool {
    let mut mudou = false;
    let mut saida: Vec<Memoria> = Vec::with_capacity(d.memorias.len());
    for m in d.memorias.drain(..) {
        if let Some(pos) = saida.iter().position(|x| mem_duplicada(&x.texto, &m.texto)) {
            mem_mescla_em(&mut saida[pos], &m);
            mudou = true;
        } else {
            saida.push(m);
        }
    }
    d.memorias = saida;
    let estruturadas: Vec<String> = d.memorias.iter().map(|m| m.texto.clone()).collect();
    let antes = d.memoria.len();
    d.memoria.retain(|m| !estruturadas.iter().any(|e| mem_duplicada(m.trim_start_matches(MARCA_AUTO), e)));
    if d.memoria.len() != antes {
        mudou = true;
    }
    let mut simples: Vec<String> = Vec::with_capacity(d.memoria.len());
    for m in d.memoria.drain(..) {
        let base = m.trim_start_matches(MARCA_AUTO);
        if let Some(pos) = simples.iter().position(|x| mem_duplicada(x.trim_start_matches(MARCA_AUTO), base)) {
            let antigo = simples[pos].clone();
            if base.chars().count() > antigo.trim_start_matches(MARCA_AUTO).chars().count() {
                let auto = antigo.starts_with(MARCA_AUTO) && m.starts_with(MARCA_AUTO);
                simples[pos] = if auto { format!("{MARCA_AUTO}{base}") } else { base.to_string() };
            }
            mudou = true;
        } else {
            simples.push(m);
        }
    }
    d.memoria = simples;
    mudou
}

fn ja_na_memoria(d: &Dados, texto: &str) -> bool {
    let n = mem_norm(texto);
    if n.chars().count() < 4 {
        return true;
    }
    if d.memorias.iter().any(|m| mem_duplicada(&m.texto, texto)) {
        return true;
    }
    d.memoria.iter().any(|m| {
        let k = mem_norm(m.trim_start_matches(MARCA_AUTO));
        if k.is_empty() {
            return false;
        }
        k == n || (k.chars().count() >= 6 && n.contains(&k)) || (n.chars().count() >= 6 && k.contains(&n))
    })
}

fn lembra_auto_em(d: &mut Dados, texto: &str) -> bool {
    let mut t = limpo(texto);
    if t.chars().count() > 180 {
        t = t.chars().take(180).collect::<String>() + "…";
    }
    if t.chars().count() < 5 || ja_na_memoria(d, &t) {
        return false;
    }
    d.memoria.push(format!("{MARCA_AUTO}{t}"));
    // limita os aprendidos sozinho (os guardados à mão ficam)
    let mut auto = d.memoria.iter().filter(|m| m.starts_with(MARCA_AUTO)).count();
    if auto > 80 {
        let mut remover = auto - 80;
        d.memoria.retain(|m| {
            if remover > 0 && m.starts_with(MARCA_AUTO) {
                remover -= 1;
                false
            } else {
                true
            }
        });
    }
    let _ = &mut auto;
    true
}

/// guarda um fato aprendido sozinho (para outros módulos, ex.: reflexão) e grava
pub fn lembra_auto(texto: &str) -> bool {
    let d = dados();
    if lembra_auto_em(d, texto) {
        salva();
        true
    } else {
        false
    }
}

/// registra um app/site/pedido usado (para o Jarvis conhecer os hábitos); grava no assistente.bin
pub fn registra_uso(chave: &str) {
    let c = limpo(chave);
    if c.chars().count() < 2 || c.chars().count() > 60 {
        return;
    }
    let d = dados();
    let low = minusculo(&c);
    if let Some((_, n)) = d.uso.iter_mut().find(|(k, _)| minusculo(k) == low) {
        *n = n.saturating_add(1);
    } else {
        d.uso.push((c, 1));
    }
    if d.uso.len() > 100 {
        d.uso.sort_by(|a, b| b.1.cmp(&a.1));
        d.uso.truncate(100);
    }
    salva();
}

/// tira um apelido de frases como "me chame de Bia", "叫我小明", "call me Alex", "my name is Sam"
fn extrai_apelido(raw: &str) -> Option<String> {
    let low = minusculo(raw);
    let gatilhos = ["me chame de ", "me chame de", "pode me chamar de ", "pode me chamar de", "meu nome e ", "meu nome e", "call me ", "my name is ", "you can call me ", "叫我", "我的名字是", "我叫"];
    for g in gatilhos {
        if let Some(pos) = low.find(g) {
            // o índice em bytes do texto minúsculo pode diferir se a pessoa usou maiúsculas acentuadas; pega pelo
            // tamanho em caracteres (os gatilhos não têm acento e o minusculo não muda o tamanho em chars)
            let ci = low[..pos].chars().count();
            let resto: String = raw.chars().skip(ci + g.chars().count()).collect();
            let nome: String = resto
                .trim_start_matches(|c: char| c == ' ' || c == '"' || c == '\'' || c == '“' || c == '「' || c == '「')
                .chars()
                .take_while(|c| !matches!(c, '。' | '！' | '!' | '？' | '?' | '，' | ',' | '；' | ';' | '\n' | '\r') && !c.is_whitespace())
                .take(16)
                .collect();
            let mut limpo_nome = nome.trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '。' | '"' | '\'' | '”' | '」' | '）' | ')')).to_string();
            loop {
                let antes = limpo_nome.clone();
                for s in ["就可以了", "就行了", "一下", "就行", "就好", "可以", "好了", "得了", "起床", "醒", "吃饭", "吧", "啊", "哦", "呀", "啦", "哈", "嘛"] {
                    if limpo_nome.ends_with(s) && limpo_nome.chars().count() > s.chars().count() {
                        let keep = limpo_nome.len() - s.len();
                        limpo_nome.truncate(keep);
                    }
                }
                if limpo_nome == antes {
                    break;
                }
            }
            if limpo_nome.chars().count() >= 1 && limpo_nome.chars().count() <= 12 && !limpo_nome.contains(['?', '？', '吗', 'な']) {
                let baixo = minusculo(&limpo_nome);
                if !["o que", "que", "quem", "como", "onde", "porque", "isso", "ele", "ela", "voce", "帮我", "我去", "你", "他", "她"].iter().any(|x| baixo == *x) {
                    return Some(limpo_nome);
                }
            }
        }
    }
    None
}

/// preferências e instruções estáveis ditas em linguagem natural (não perguntas): o que ele gosta/odeia, hábitos,
/// jeito de responder, formato, idioma, tratamento
fn extrai_preferencias(raw: &str) -> Vec<String> {
    let low = minusculo(raw);
    if low.contains('?') || low.contains('？') || low.contains("什么") || low.contains("什麼") || low.contains("吗") {
        return Vec::new(); // pergunta não é preferência
    }
    const MARCADORES: &[&str] = &[
        "我喜欢", "我最喜欢", "我不喜欢", "我不太喜欢", "我讨厌", "我习惯", "我通常", "我一般", "我每天", "我经常", "我常用", "我偏好", "我更愿意", "我更喜欢",
        "以后请", "以后都", "以后别", "以后不要", "以后每次", "以后别再用", "以后再", "别再", "每次都要", "每次不要", "回答简短", "简短一点", "说短一点", "短一点", "详细一点", "说详细", "别啰嗦", "不要啰嗦",
        "少说废话", "不要用表情", "别用表情", "不要用emoji", "别用emoji", "不要用符号", "用中文回答", "用英文回答", "说中文", "说英文", "请用中文", "请用英文",
        "i like", "i love", "i prefer", "i usually", "i always", "i often", "i hate", "i don't like", "i dont like", "i'm used to", "from now on", "always answer", "always reply",
        "keep answers short", "keep it short", "be brief", "short answers", "no emojis", "don't use markdown", "dont use markdown", "answer in chinese", "answer in english",
        "eu gosto", "eu prefiro", "eu nao gosto", "eu odeio", "eu costumo", "sempre responda", "a partir de agora", "respostas curtas", "sem emoji", "sem emojis",
        "记住我", "请记住我", "me lembra que eu", "lembre que eu", "remember that i",
    ];
    if !MARCADORES.iter().any(|m| low.contains(m)) {
        return Vec::new();
    }
    let mut frase = limpo(raw);
    // pega só a frase com o marcador até a pontuação final; limita o tamanho
    if frase.chars().count() > 180 {
        frase = frase.chars().take(180).collect::<String>() + "…";
    }
    if frase.chars().count() >= 5 {
        vec![frase]
    } else {
        Vec::new()
    }
}

fn aprende_heuristica(d: &mut Dados, usuario: &str) -> bool {
    let mut mudou = false;
    let raw = limpo(usuario);
    if raw.is_empty() || raw.starts_with('@') {
        return false;
    }
    if let Some(ap) = extrai_apelido(&raw) {
        if d.apelido != ap {
            d.apelido = ap;
            mudou = true;
        }
    }
    for p in extrai_preferencias(&raw) {
        if lembra_auto_em(d, &p) {
            mudou = true;
        }
    }
    mudou
}

/// aplica itens vindos da reflexão (thread da interface): devolve quantos entraram
pub fn aplica_reflexao(itens: Vec<String>) -> usize {
    let d = dados();
    let mut n = 0;
    for it in itens {
        let t = limpo(&it);
        if t.chars().count() < 6 || t.contains("[auto]") {
            continue;
        }
        if lembra_auto_em(d, &t) {
            n += 1;
        }
    }
    if n > 0 {
        salva();
    }
    n
}

static REFLETOR_RODANDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// reflexão de tempos em tempos: noutra thread, pede ao modelo para extrair até 2 fatos/preferências duráveis das
/// últimas trocas; se falhar (sem internet, sem chave) fica quieto e tenta de novo mais à frente
fn inicia_reflexao(usuario: String, resposta: String, lembrancas: Vec<String>) {
    if REFLETOR_RODANDO.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let sistema = "You maintain the long-term memory of Jarvis, a personal desktop assistant (like JARVIS from Iron Man). Read the latest exchange between the user and the assistant. Extract at most 2 NEW, durable facts about the USER that would help the assistant know them better in future conversations: stable preferences (tone, length, language, format, how they want to be addressed), likes/dislikes, habits/routines, work or study context, tools and apps they often use, important people/places/goals. Only facts stated or clearly implied about the user; ignore one-off tasks, temporary states, questions, general knowledge, the assistant's own words and anything already remembered. Never store passwords, API keys, emails, phone numbers, addresses or other secrets. Write each item in the user's language, short and self-contained (max 25 words), one per line, without bullets or numbering. If nothing durable, reply exactly NONE.";
    let ja = if lembrancas.is_empty() {
        "(nothing yet)".to_string()
    } else {
        lembrancas.iter().take(40).map(|m| format!("- {}", m.trim_start_matches("[auto] ") )).collect::<Vec<_>>().join("\n")
    };
    let pergunta = format!("Already remembered:\n{ja}\n\nLatest exchange:\nUser: {}\nAssistant: {}", usuario.chars().take(1200).collect::<String>(), resposta.chars().take(1500).collect::<String>());
    std::thread::spawn(move || {
        let (txt, erro) = crate::siri::refletir(&sistema, &pergunta);
        let mut itens: Vec<String> = Vec::new();
        if !erro {
            for l in txt.lines() {
                let l = l.trim();
                if l.is_empty() || ["none", "nada", "无", "没有", "(nothing)", "nenhum"].contains(&minusculo(l).as_str()) {
                    continue;
                }
                let mut t = l.trim_start_matches(|c: char| matches!(c, '-' | '*' | '•' | '·' | '–' | ' ')).to_string();
                let sem_num = t.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ')' | '、' | ':')).trim_start().to_string();
                if sem_num.chars().count() + 2 < t.chars().count() {
                    t = sem_num;
                }
                let t = limpo(&t);
                if t.chars().count() >= 6 && t.chars().count() <= 200 && !t.contains("[auto]") {
                    itens.push(t);
                }
                if itens.len() >= 2 {
                    break;
                }
            }
        } else {
            log!("aprendizado: reflexão falhou (serviço indisponível); tenta depois");
        }
        if !itens.is_empty() {
            log!("aprendizado: reflexão achou {} item(ns)", itens.len());
            crate::shell::na_interface(Box::new(move || {
                let n = aplica_reflexao(itens);
                if n > 0 {
                    log!("aprendizado: {} novo(s) guardado(s)", n);
                }
            }));
        }
        REFLETOR_RODANDO.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// chamar depois de cada resposta bem-sucedida (Jarvis ou Siri): aprende preferências na hora, registra o turno e de
/// vez em quando pede uma reflexão ao modelo
pub fn turno_concluido(usuario: &str, resposta: &str) {
    let usuario = limpo(usuario);
    let resposta = limpo(resposta);
    if usuario.is_empty() {
        return;
    }
    let d = dados();
    d.turnos = d.turnos.saturating_add(1);
    let turno = d.turnos;
    let mudou = aprende_heuristica(d, &usuario);
    if mudou {
        log!("aprendizado: nova preferência/hábito guardado ({} na memória)", d.memoria.len());
    }
    let refletir = turno % 4 == 0 && !resposta.is_empty();
    let lembrancas: Vec<String> = d.memoria.iter().take(200).cloned().collect();
    if mudou || turno % 4 == 0 {
        salva();
    }
    if refletir {
        inicia_reflexao(usuario, resposta, lembrancas);
    }
}

/// os comandos que a IA pode usar para estas listas (a descrição vai nas instruções da ilha)
pub const COMANDOS: &str = "@task add <text>   or   @task add <YYYY-MM-DD> <text>   or   @task add <YYYY-MM-DD HH:MM> <text>   (with a due date)\n\
@task done <number or text> | @task remove <number or text>\n\
@remind <YYYY-MM-DD HH:MM> <text>   or   @remind +<minutes> <text>   (a reminder the island shows and says at that time)\n\
@remind remove <text>\n\
@habit add <name> | @habit done <name> | @habit remove <name>\n\
@remember [People|Work|Likes|Health|Places|Other] <fact about the user>   |   @forget <part of the fact>\n\
@routine <trigger phrase> => <what to do>   |   @routine remove <trigger>\n\
@event <YYYY-MM-DD HH:MM> <title>   or   @event <YYYY-MM-DD> <title> (all day)   (adds it to the Nova Calendar)\n\
@macro rec   |   @macro save <name>   |   @macro play <name>   |   @macro list   |   @macro remove <name>   (record the next on-screen actions and replay them later: use rec when the user asks to record a routine they are about to do, save with the name they give, play when they ask to run that routine again)\n\
Use @remember, @forget and @routine only when the user's own words ask you to remember, forget or create a routine, and store what the user said (in their words), never your own reply. Choose the category that fits the fact; a standing instruction (\"always answer in English\") goes in Other.\n";

fn matches_stamp(input: &[char], pattern: &str) -> bool {
    input.len() >= pattern.len() && input.iter().zip(pattern.chars()).all(|(&ch, expected)| {
        if expected == '#' { ch.is_ascii_digit() } else { ch == expected }
    })
}

#[test]
fn stamp_fields_require_ascii_digits() {
    let valid = |s: &str| matches_stamp(&s.chars().collect::<Vec<_>>(), "####-##-## ##:##");
    assert!(valid("2026-12-12 15:30 café"));
    assert!(!valid("2026-1é-12 15:30"));
    assert!(!valid("2026-12-12 1９:30"));
    assert!(!valid("2026-12-12"));
}

pub fn eh_comando(cmd: &str) -> bool {
    matches!(cmd, "task" | "remind" | "habit" | "remember" | "forget" | "routine" | "event" | "macro")
}

/// faz um comando @ destas listas; devolve o resumo para a ilha ("Tarefa anotada"); vazio = não deu
pub fn executa(cmd: &str, arg_bruto: &str) -> String {
    let d = dados();
    let arg = limpo(arg_bruto);
    let (sub, depois) = match arg.split_once(' ') {
        Some((a, b)) => (minusculo(a), limpo(b)),
        None => (minusculo(&arg), String::new()),
    };
    let mut r = String::new();
    match cmd {
        // macros: gravar uma sequência de ações na tela e repeti-la depois
        "macro" => return crate::macros::comando(&sub, &depois),
        "task" => {
            if sub == "add" && !depois.is_empty() {
                // o prazo opcional no começo: aaaa-mm-dd [hh:mm]
                let b: Vec<char> = depois.chars().collect();
                let (mut prazo, mut texto) = (String::new(), depois.clone());
                if b.len() >= 11 && matches_stamp(&b, "####-##-##") {
                    let hora = b.len() >= 17 && matches_stamp(&b, "####-##-## ##:##");
                    let n = if hora { 16 } else { 10 };
                    prazo = b[..n].iter().collect();
                    texto = limpo(&b[n..].iter().collect::<String>());
                }
                if !texto.is_empty() {
                    r = tr("Tarefa anotada");
                    if !prazo.is_empty() {
                        r += &format!(" · {}/{}{}", &prazo[8..10], &prazo[5..7], if prazo.len() >= 16 { format!(" {}", &prazo[11..]) } else { String::new() });
                    }
                    d.tarefas.push(Tarefa { texto, feita: false, criada: hoje(), prazo });
                }
            } else if sub == "done" || sub == "remove" {
                // o número é o da lista de abertas (o que a IA vê); o texto procura em todas
                let abertas: Vec<usize> = (0..d.tarefas.len()).filter(|&i| !d.tarefas[i].feita).collect();
                let i = if !depois.is_empty() && depois.chars().all(|c| c.is_ascii_digit()) {
                    depois.parse::<usize>().ok().filter(|n| *n >= 1 && *n <= abertas.len()).map(|n| abertas[n - 1])
                } else {
                    acha(&d.tarefas, &depois, |t| t.texto.clone())
                };
                if let Some(i) = i {
                    if sub == "done" {
                        d.tarefas[i].feita = true;
                        r = tr("Tarefa concluída");
                    } else {
                        d.tarefas.remove(i);
                        r = tr("Tarefa apagada");
                    }
                }
            }
        }
        "remind" => {
            if sub == "remove" {
                if let Some(i) = acha(&d.lembretes, &depois, |l| l.texto.clone()) {
                    d.lembretes.remove(i);
                    r = tr("Lembrete apagado");
                }
            } else {
                let b: Vec<char> = arg.chars().collect();
                let (mut quando, mut texto) = (String::new(), String::new());
                if b.first() == Some(&'+') {
                    let m = arg[1..].split(' ').next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
                    if m > 0 && m <= 60 * 24 * 366 {
                        quando = agora(m, false);
                        texto = depois.clone();
                    }
                } else if matches_stamp(&b, "####-##-## ##:##") {
                    quando = b[..16].iter().collect();
                    texto = limpo(&b[16..].iter().collect::<String>());
                } else if matches_stamp(&b, "##:##") {
                    // hh:mm: hoje, ou amanhã se já passou
                    let hm: String = b[..5].iter().collect();
                    quando = format!("{} {hm}", hoje());
                    if quando <= agora(0, false) {
                        quando = format!("{} {hm}", agora(24 * 60, true));
                    }
                    texto = limpo(&b[5..].iter().collect::<String>());
                }
                if !quando.is_empty() && !texto.is_empty() {
                    d.lembretes.push(Lembrete { texto, quando: quando.clone(), avisado: false });
                    d.lembretes.sort_by(|a, b| a.quando.cmp(&b.quando));
                    let quando_curto = if quando[..10] == hoje() { quando[11..].to_string() } else { format!("{}/{} {}", &quando[8..10], &quando[5..7], &quando[11..]) };
                    r = format!("{} {quando_curto}", tr("Lembrete"));
                }
            }
        }
        "habit" => {
            let i = acha(&d.habitos, &depois, |h| h.nome.clone());
            if sub == "add" && !depois.is_empty() {
                if i.is_none() {
                    d.habitos.push(Habito { nome: depois.clone(), dias: Vec::new() });
                }
                r = tr("Hábito criado");
            } else if let (true, Some(i)) = (sub == "done", i) {
                let h0 = hoje();
                let dias = &mut d.habitos[i].dias;
                if !dias.contains(&h0) {
                    dias.push(h0);
                }
                if dias.len() > 400 {
                    let sobra = dias.len() - 400;
                    dias.drain(..sobra);
                }
                r = format!("{} · {} {}", tr("Hábito feito"), sequencia(&d.habitos[i]), tr("dias"));
            } else if let (true, Some(i)) = (sub == "remove", i) {
                d.habitos.remove(i);
                r = tr("Hábito apagado");
            }
        }
        "remember" if !arg.trim_start_matches('@').trim().is_empty() => {
            // GitLab #4: nada de "@comando" guardado na memória (ela volta em toda pergunta)
            let arg = arg.trim_start_matches('@').trim().to_string();
            if !d.memoria.contains(&arg) {
                d.memoria.push(arg.clone());
            }
            if d.memoria.len() > 200 {
                d.memoria.remove(0);
            }
            r = tr("Guardado na memória");
        }
        "forget" => {
            if let Some(i) = acha(&d.memoria, &arg, |m| m.clone()) {
                d.memoria.remove(i);
                r = tr("Esquecido");
            }
        }
        "routine" => {
            if sub == "remove" {
                if let Some(i) = acha(&d.rotinas, &depois, |x| x.gatilho.clone()) {
                    d.rotinas.remove(i);
                    r = tr("Rotina apagada");
                }
            } else if let Some((g, a)) = arg.split_once("=>") {
                let mut g = limpo(g);
                let a = limpo(a);
                if g.len() >= 2 && g.starts_with('"') && g.ends_with('"') {
                    g = g[1..g.len() - 1].to_string();
                }
                if !g.is_empty() && !a.is_empty() {
                    match acha(&d.rotinas, &g, |x| x.gatilho.clone()) {
                        Some(i) if minusculo(&d.rotinas[i].gatilho) == minusculo(&g) => d.rotinas[i].acao = a,
                        _ => d.rotinas.push(Rotina { gatilho: g, acao: a }),
                    }
                    r = tr("Rotina salva");
                }
            }
        }
        "event" => r = cria_evento(&arg),
        _ => {}
    }
    if !r.is_empty() {
        // os pontos do mascote
        d.xp += match (cmd, sub.as_str()) {
            ("task", "done") => 10,
            ("habit", "done") => 8,
            ("routine", _) | ("event", _) => 3,
            _ => 2,
        };
        salva();
    }
    r
}

/// os lembretes que chegaram na hora (marca como avisados e grava)
pub fn vencidos() -> Vec<String> {
    let d = dados();
    let a = agora(0, false);
    let mut v = Vec::new();
    for l in d.lembretes.iter_mut() {
        if !l.avisado && l.quando <= a {
            l.avisado = true;
            v.push(l.texto.clone());
        }
    }
    if !v.is_empty() {
        // avisados há mais de um dia saem da lista
        let o = ontem(&hoje());
        d.lembretes.retain(|l| !(l.avisado && l.quando.get(..10).unwrap_or("") < o.as_str()));
        salva();
    }
    v
}
pub fn tem_pendentes() -> bool {
    dados().lembretes.iter().any(|l| !l.avisado)
}

// ---------------------------------------------------------------- nível (XP), agenda, resumo e o PC (o mesmo do C++)
// O mascote sobe de nível com o uso: conversa +3, tarefa feita +10, hábito +8, o resto +2/+3. Nível n começa em 25·(n−1)².
pub fn xp() -> i32 {
    dados().xp
}
pub fn nivel(xp: i32) -> i32 {
    1 + (xp.max(0) as f64 / 25.0).sqrt() as i32
}
pub fn progresso_nivel(xp: i32) -> f32 {
    let n = nivel(xp);
    let (a, b) = (25 * (n - 1) * (n - 1), 25 * n * n);
    ((xp - a) as f32 / (b - a).max(1) as f32).clamp(0.0, 1.0)
}
/// true = subiu de nível
pub fn ganha_xp(n: i32) -> bool {
    let d = dados();
    let antes = nivel(d.xp);
    d.xp += n;
    salva();
    nivel(dados().xp) > antes
}
/// o nome da conta do Windows (o primeiro), como o "Olá, ..." do app do vídeo; se a pessoa disse como quer ser
/// chamada em alguma conversa, esse apelido aprendido vale mais
pub fn primeiro_nome() -> String {
    if crate::shell::foto() {
        return "Alex".into(); // as fotos (guia, GitHub) com um perfil de exemplo, nunca o nome da conta
    }
    let apelido = dados().apelido.clone();
    if !apelido.is_empty() {
        return apelido;
    }
    static N: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    N.get_or_init(|| unsafe {
        use comum::windows::Win32::NetworkManagement::NetManagement::*;
        let mut u = [0u16; 256];
        let mut n = 256u32;
        let _ = comum::windows::Win32::System::WindowsProgramming::GetUserNameW(PWSTR(u.as_mut_ptr()), &mut n);
        let mut nome = String::from_utf16_lossy(&u[..(n as usize).saturating_sub(1)]);
        let mut p: *mut u8 = std::ptr::null_mut();
        if NetUserGetInfo(PCWSTR::null(), PCWSTR(u.as_ptr()), 2, &mut p) == 0 && !p.is_null() {
            let ui = &*(p as *const USER_INFO_2);
            if !ui.usri2_full_name.is_null() {
                let f = ui.usri2_full_name.to_string().unwrap_or_default();
                if !f.is_empty() {
                    nome = f;
                }
            }
            let _ = NetApiBufferFree(Some(p as *const c_void));
        }
        nome.split(' ').next().unwrap_or("").to_string()
    })
    .clone()
}
fn arquivo_shell(nome: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Shell").join(nome)
}
/// as linhas do Calendário/Lembretes do Nova (UTF-8, campos por tabulação; \t e \n escapados viram espaço)
fn le_tsv(nome: &str) -> Vec<Vec<String>> {
    let Ok(t) = std::fs::read_to_string(arquivo_shell(nome)) else { return Vec::new() };
    t.trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.split('\t').map(|c| c.replace("\\t", " ").replace("\\n", " ").replace("\\\\", "\\")).collect())
        .collect()
}
fn epoch_min() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64 / 60).unwrap_or(0)
}
/// a diferença local − UTC em minutos agora (fuso e horário de verão)
fn fuso_min() -> i64 {
    unsafe {
        let l = GetLocalTime();
        let u = comum::windows::Win32::System::SystemInformation::GetSystemTime();
        let ml = dias_de(l.wYear as i64, l.wMonth as i64, l.wDay as i64) * 1440 + l.wHour as i64 * 60 + l.wMinute as i64;
        let mu = dias_de(u.wYear as i64, u.wMonth as i64, u.wDay as i64) * 1440 + u.wHour as i64 * 60 + u.wMinute as i64;
        ml - mu
    }
}
/// minutos desde 1970 (UTC) da meia-noite local de hoje + dias
fn meia_noite(dias_depois: i64) -> i64 {
    let st = unsafe { GetLocalTime() };
    (dias_de(st.wYear as i64, st.wMonth as i64, st.wDay as i64) + dias_depois) * 1440 - fuso_min()
}
fn hm(minutos: i64) -> String {
    let m = (minutos + fuso_min()).rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}
struct Ev {
    ini: i64,
    dia: bool,
    titulo: String,
}
fn eventos(de: i64, ate: i64) -> Vec<Ev> {
    let mut v: Vec<Ev> = le_tsv("calendario.txt")
        .into_iter()
        .filter(|c| c.len() >= 6 && c[0] == "E")
        .filter_map(|c| {
            let s = c[2].parse::<i64>().ok()?;
            (s >= de && s < ate).then(|| Ev { ini: s, dia: c[4] == "1", titulo: c[5].clone() })
        })
        .collect();
    v.sort_by_key(|e| e.ini);
    v
}
#[derive(Default)]
pub struct ResumoDia {
    pub eventos_hoje: usize,
    pub tarefas_abertas: usize,
    pub habitos: usize,
    pub habitos_hoje: usize,
    pub proximo_evento: String,
    pub proximo_lembrete: String,
}
pub fn resumo() -> ResumoDia {
    let d = dados();
    let mut r = ResumoDia::default();
    let agora = epoch_min();
    let hj = eventos(meia_noite(0), meia_noite(1));
    r.eventos_hoje = hj.len();
    if let Some(e) = hj.iter().find(|e| e.dia || e.ini >= agora) {
        r.proximo_evento = format!("{} {}", if e.dia { tr("o dia todo") } else { hm(e.ini) }, e.titulo);
    }
    r.tarefas_abertas = d.tarefas.iter().filter(|t| !t.feita).count();
    r.habitos = d.habitos.len();
    let h0 = hoje();
    r.habitos_hoje = d.habitos.iter().filter(|x| x.dias.contains(&h0)).count();
    if let Some(l) = d.lembretes.iter().find(|l| !l.avisado && quando_valido(&l.quando)) {
        r.proximo_lembrete = format!("{} {}", if l.quando.get(..10) == Some(h0.as_str()) { l.quando[11..].to_string() } else { format!("{}/{}", &l.quando[8..10], &l.quando[5..7]) }, l.texto);
    }
    r
}
/// a agenda de hoje e de amanhã (Calendário do Nova) e os lembretes do app Lembretes que vencem hoje (para as instruções)
pub fn agenda() -> String {
    let mut s = String::new();
    for (titulo, de, ate) in [("Today's calendar:", meia_noite(0), meia_noite(1)), ("Tomorrow's calendar:", meia_noite(1), meia_noite(2))] {
        let v = eventos(de, ate);
        if !v.is_empty() {
            s += &format!("\n{titulo}");
            for e in v.iter().take(8) {
                s += &format!("\n- {} {}", if e.dia { "all day".to_string() } else { hm(e.ini) }, e.titulo);
            }
        }
    }
    let fim = meia_noite(1);
    let mut n = 0;
    for c in le_tsv("lembretes.txt") {
        // R id lista feito data título notas sinal
        if c.len() >= 6 && c[0] == "R" && c[3] != "1" {
            let d = c[4].parse::<i64>().unwrap_or(0);
            if d != 0 && d < fim {
                if n == 0 {
                    s += "\nReminders app, due today or overdue:";
                }
                s += &format!("\n- {} {}", hm(d), c[5]);
                n += 1;
                if n >= 8 {
                    break;
                }
            }
        }
    }
    s
}
/// @event: um evento no Calendário do Nova (calendario.txt: E id início fim diaInteiro título cor notas calendário)
fn cria_evento(arg: &str) -> String {
    let b: Vec<char> = arg.chars().collect();
    if b.len() < 11 || b[4] != '-' || b[7] != '-' {
        return String::new();
    }
    let num = |a: usize, z: usize| b[a..z].iter().collect::<String>().parse::<i64>().unwrap_or(0);
    let dia = !(b.len() >= 16 && b[13] == ':');
    let (hh, mm, titulo) = if dia { (0, 0, limpo(&b[10..].iter().collect::<String>())) } else { (num(11, 13), num(14, 16), limpo(&b[16..].iter().collect::<String>())) };
    if titulo.is_empty() {
        return String::new();
    }
    let ini = dias_de(num(0, 4), num(5, 7), num(8, 10)) * 1440 + hh * 60 + mm - fuso_min();
    let f = arquivo_shell("calendario.txt");
    // Under the store lock so an open Calendar cannot save over this event in between.
    let criado = comum::app2d::with_store_lock(&f, || acrescenta_evento(&f, ini, dia, &titulo));
    let Ok(Some(id)) = criado else { return String::new() };
    log!("assistente: evento criado no Calendário (id {id})");
    let data: String = format!("{}/{}", b[8..10].iter().collect::<String>(), b[5..7].iter().collect::<String>());
    format!("{} {}", tr("Evento"), if dia { data } else { format!("{data} {}", b[11..16].iter().collect::<String>()) })
}
fn acrescenta_evento(f: &std::path::Path, ini: i64, dia: bool, titulo: &str) -> Option<i32> {
    let mut linhas = comum::app2d::read_store(f, true).ok()?;
    let mut id = 1;
    for l in &linhas {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() >= 2 && (c[0] == "E" || c[0] == "C") {
            let next = c[1].parse::<i32>().ok().and_then(|n| n.checked_add(1))?;
            id = id.max(next);
        }
    }
    if linhas.is_empty() {
        linhas.push("# Calendário do Nova (E = evento: id, início, fim em minutos desde 1970, dia inteiro, título, cor, notas)".into());
    }
    linhas.push(format!("E\t{id}\t{ini}\t{}\t{}\t{titulo}\t0\t\t1", ini + if dia { 1440 } else { 60 }, if dia { 1 } else { 0 }));
    (id != i32::MAX && comum::app2d::write_lines(f, &linhas)).then_some(id)
}
/// o estado do PC (memória, bateria, disco, tempo ligado), quando a pergunta é sobre ele
pub fn estado_do_pc() -> String {
    use comum::windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use comum::windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use comum::windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, GetTickCount64, MEMORYSTATUSEX};
    let mut s = String::from("PC status:");
    unsafe {
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            s += &format!(" RAM {}% used of {} GB;", m.dwMemoryLoad, (m.ullTotalPhys as f64 / 1073741824.0).round());
        }
        let mut ps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut ps).is_ok() && ps.BatteryFlag & 128 == 0 && ps.BatteryLifePercent <= 100 {
            s += &format!(" battery {}%{};", ps.BatteryLifePercent, if ps.ACLineStatus == 1 { " (charging)" } else { "" });
        }
        let (mut livre, mut total) = (0u64, 0u64);
        if GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut livre), Some(&mut total), None).is_ok() {
            s += &format!(" disk C: {} GB free of {} GB;", livre / 1073741824, total / 1073741824);
        }
        s += &format!(" up for {} h.", GetTickCount64() / 3600000);
    }
    s
}
/// o prazo de uma tarefa na lista ("hoje 18:00", "05/12", "atrasada 3 dias"); true = atrasada
pub fn prazo_texto(p: &str, feita: bool) -> (String, bool) {
    if p.len() < 10 || !p.is_ascii() {
        return (String::new(), false);
    }
    let ag = agora(0, false);
    let hoje = &ag[..10];
    let hora = if p.len() >= 16 { p[11..16].to_string() } else { String::new() };
    let atrasada = !feita && if p.len() >= 16 { &p[..16] < ag.as_str() } else { &p[..10] < hoje };
    let dia = |d: &str| dias_de(d[0..4].parse().unwrap_or(0), d[5..7].parse().unwrap_or(0), d[8..10].parse().unwrap_or(0));
    if atrasada {
        let d = dia(hoje) - dia(p);
        if d <= 0 {
            return (format!("{}{}", tr("atrasada"), if hora.is_empty() { String::new() } else { format!(" {hora}") }), true);
        }
        return (format!("{} {} {}", tr("atrasada"), d, tr(if d == 1 { "dia" } else { "dias" })), true);
    }
    if &p[..10] == hoje {
        return (if hora.is_empty() { tr("hoje") } else { hora }, false);
    }
    (format!("{}/{}{}", &p[8..10], &p[5..7], if hora.is_empty() { String::new() } else { format!(" {hora}") }), false)
}

#[cfg(test)]
mod memoria_tests {
    use super::*;

    fn mem(texto: &str, tipo: &str, tags: &[&str]) -> Memoria {
        Memoria { texto: texto.into(), tipo: tipo.into(), criado: "2026-01-01".into(), expira: String::new(), tags: tags.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn chave_ignora_explicacoes_e_pessoas() {
        assert_eq!(mem_chave("用户喜欢深色模式（暗色主题）"), "深色模式");
        assert_eq!(mem_chave("我喜欢深色模式，界面优先深色"), "深色模式");
        assert_eq!(mem_chave("用户偏好深色模式（Dark Mode）。在可选主题里默认深色"), "深色模式");
        assert_eq!(mem_chave("the user prefers dark mode (night theme)"), "darkmode");
        assert_ne!(mem_chave("用户喜欢深色模式"), mem_chave("用户不喜欢深色模式"));
    }

    #[test]
    fn reconhece_preferencia_repetida_com_variacoes() {
        let variacoes = [
            "用户喜欢深色模式（暗色主题）",
            "用户喜欢深色模式（dark mode），界面/应用/网页优先使用深色主题。",
            "用户喜欢深色模式（网页、应用界面优先使用深色主题）",
            "用户喜欢深色模式（dark mode），在界面、主题、应用外观等场景优先使用深色主题",
            "用户喜欢深色模式（Dark Mode）。在可选主题/外观的应用或网页里默认使用深色主题，新装或需要设置外观的软件可主动询问/切换为深色。",
            "用户喜欢深色模式（深色主题/夜间模式），界面和应用的显示偏好优先用深色。",
        ];
        for i in 0..variacoes.len() {
            for j in (i + 1)..variacoes.len() {
                assert!(mem_duplicada(variacoes[i], variacoes[j]), "应视为重复: {} <> {}", variacoes[i], variacoes[j]);
            }
        }
        assert!(mem_duplicada("用户偏好深色模式", "用户喜欢深色模式（暗色主题）"));
        assert!(mem_duplicada("用户使用 Chrome", "用户常用 Chrome"));
    }

    #[test]
    fn nao_mescla_preferencias_diferentes() {
        let distintos = [
            ("用户希望助手说话慢一点", "用户希望助手说话更热情一点"),
            ("用户喜欢深色模式", "用户不喜欢深色模式"),
            ("用户喜欢猫", "用户喜欢猫粮"),
            ("用户使用 Chrome", "用户使用微信"),
            ("用户希望被称呼为“老大”，而不是“子辰”。", "用户希望被称呼“老大”，但不需要每条回复都加上这个称呼。"),
        ];
        for (a, b) in distintos {
            assert!(!mem_duplicada(a, b), "不应视为重复: {} <> {}", a, b);
        }
    }

    #[test]
    fn deduplica_dados_existentes_preserva_mais_completo() {
        let mut d = Dados::default();
        d.memorias = vec![
            mem("用户喜欢深色模式（暗色主题）", "preference", &["外观", "主题"]),
            mem("用户喜欢深色模式（dark mode），界面/应用/网页优先使用深色主题。", "preference", &["深色模式", "dark"]),
            mem("用户喜欢深色模式（Dark Mode）。在可选主题/外观的应用或网页里默认使用深色主题，新装或需要设置外观的软件可主动询问/切换为深色。", "preference", &["偏好"]),
            mem("用户使用微信", "fact", &["社交"]),
        ];
        d.memoria = vec!["[auto] 用户喜欢深色模式（暗色主题）".into(), "用户叫子辰。".into()];
        assert!(deduplica_memorias(&mut d));
        assert_eq!(d.memorias.len(), 2, "偏好合并为 1 条 + 微信 1 条");
        let pref = d.memorias.iter().find(|m| m.texto.contains("深色模式")).unwrap();
        assert!(pref.texto.contains("主动询问"), "保留最完整的文本: {}", pref.texto);
        assert!(pref.tags.contains(&"外观".to_string()) && pref.tags.contains(&"偏好".to_string()));
        assert_eq!(d.memoria, vec!["用户叫子辰。".to_string()], "简单列表里与结构化重复的被清掉");
        assert!(!deduplica_memorias(&mut d), "再次去重不再有改动");
    }

    #[test]
    fn merge_mantem_texto_mais_completo_e_tags() {
        let mut existente = mem("用户喜欢深色模式（暗色主题）", "fact", &["外观"]);
        let nova = mem("用户喜欢深色模式（深色主题/夜间模式），界面和应用的显示偏好优先用深色。", "preference", &["主题", "偏好"]);
        assert!(mem_mescla_em(&mut existente, &nova));
        assert!(existente.texto.contains("夜间模式"));
        assert_eq!(existente.tipo, "preference");
        assert!(existente.tags.contains(&"外观".to_string()) && existente.tags.contains(&"偏好".to_string()));
    }
}

#[cfg(test)]
mod aprendizado_tests {
    use super::*;

    #[test]
    fn aprende_preferencia_e_apelido() {
        let mut d = Dados::default();
        assert!(aprende_heuristica(&mut d, "以后回答请简短一点，我喜欢直接给结论"));
        assert!(d.memoria.iter().any(|m| m.starts_with("[auto] ") && m.contains("简短")), "memoria: {:?}", d.memoria);
        assert!(!aprende_heuristica(&mut d, "我喜欢什么？"), "pergunta nao deve virar memoria");
        assert_eq!(d.memoria.len(), 1);
        let mut d2 = Dados::default();
        assert!(aprende_heuristica(&mut d2, "叫我小明就行"));
        assert_eq!(d2.apelido, "小明");
        assert!(aprende_heuristica(&mut d2, "I prefer short answers and no emojis"));
        assert!(!aprende_heuristica(&mut d2, "I prefer short answers and no emojis"), "nao duplica");
        assert_eq!(d2.memoria.len(), 1);
    }
}
