//! Histórico das conversas do Jarvis e da Siri (registro-ia.jsonl em %APPDATA%\Shell).
//!
//! Uma linha por turno (pergunta + resposta + os passos das ferramentas), gravada em anexo: o arquivo cresce sem
//! reescrever nada, e o painel lê só o que precisa. O formato é texto com tabulações, com os campos escapados
//! (`\\`, `\t`, `\n` e os separadores internos), para não depender de serde e continuar legível num editor.
//!
//! Campos: id, ts(ms), quem, modo, provedor, modelo, dur(ms), flags, pedido, resposta, tarefa, capturas, passos
//!   flags: 1 = veio da voz, 2 = erro, 4 = cancelado, 8 = tarefa em segundo plano
//!   capturas: caminhos separados por 0x1E
//!   passos: t(ms desde o início) 0x1F nome 0x1F ok(0/1) 0x1F dur(ms) 0x1F args 0x1F saída

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

pub const FLAG_VOZ: u32 = 1;
pub const FLAG_ERRO: u32 = 2;
pub const FLAG_CANCELADO: u32 = 4;
pub const FLAG_TAREFA: u32 = 8;

const SEP_CAMPO: char = '\t';
const SEP_LISTA: char = '\u{1e}';
const SEP_PASSO: char = '\u{1f}';

#[derive(Clone, Debug, Default)]
pub struct Passo {
    /// milissegundos desde o começo do turno
    pub t_ms: u64,
    pub nome: String,
    pub ok: bool,
    pub dur_ms: u64,
    pub args: String,
    pub saida: String,
}

#[derive(Clone, Debug, Default)]
pub struct Chamada {
    pub id: u64,
    pub ts_ms: u64,
    pub quem: String,
    pub modo: String,
    pub provedor: String,
    pub modelo: String,
    pub dur_ms: u64,
    pub flags: u32,
    pub pedido: String,
    pub resposta: String,
    pub tarefa: String,
    pub capturas: Vec<String>,
    pub passos: Vec<Passo>,
}

impl Chamada {
    pub fn voz(&self) -> bool {
        self.flags & FLAG_VOZ != 0
    }
    pub fn erro(&self) -> bool {
        self.flags & FLAG_ERRO != 0
    }
    pub fn cancelada(&self) -> bool {
        self.flags & FLAG_CANCELADO != 0
    }
    pub fn eh_tarefa(&self) -> bool {
        self.flags & FLAG_TAREFA != 0
    }
    /// texto para a lista: a pergunta numa linha, sem quebras
    pub fn resumo(&self, max: usize) -> String {
        let t = self.pedido.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.chars().count() > max {
            format!("{}…", t.chars().take(max).collect::<String>())
        } else {
            t
        }
    }
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            SEP_LISTA => o.push_str("\\e"),
            SEP_PASSO => o.push_str("\\f"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

fn unesc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('t') => o.push('\t'),
            Some('n') => o.push('\n'),
            Some('e') => o.push(SEP_LISTA),
            Some('f') => o.push(SEP_PASSO),
            Some('\\') => o.push('\\'),
            // 不认识的转义原样保留（手写或旧文件里的单个反斜杠路径不该被吃掉）
            Some(x) => {
                o.push('\\');
                o.push(x);
            }
            None => o.push('\\'),
        }
    }
    o
}

fn linha(c: &Chamada) -> String {
    let passos = c
        .passos
        .iter()
        .map(|p| {
            [
                p.t_ms.to_string(),
                esc(&p.nome),
                if p.ok { "1".to_string() } else { "0".to_string() },
                p.dur_ms.to_string(),
                esc(&p.args),
                esc(&p.saida),
            ]
            .join(&SEP_PASSO.to_string())
        })
        .collect::<Vec<_>>()
        .join(&SEP_LISTA.to_string());
    let campos: [String; 13] = [
        c.id.to_string(),
        c.ts_ms.to_string(),
        esc(&c.quem),
        esc(&c.modo),
        esc(&c.provedor),
        esc(&c.modelo),
        c.dur_ms.to_string(),
        c.flags.to_string(),
        esc(&c.pedido),
        esc(&c.resposta),
        esc(&c.tarefa),
        c.capturas.iter().map(|s| esc(s)).collect::<Vec<_>>().join(&SEP_LISTA.to_string()),
        passos,
    ];
    campos.join(&SEP_CAMPO.to_string())
}

fn le_linha(l: &str) -> Option<Chamada> {
    let campos: Vec<&str> = l.split(SEP_CAMPO).collect();
    if campos.len() < 13 {
        return None;
    }
    let passos = if campos[12].is_empty() {
        Vec::new()
    } else {
        campos[12]
            .split(SEP_LISTA)
            .filter_map(|p| {
                let f: Vec<&str> = p.split(SEP_PASSO).collect();
                if f.len() < 6 {
                    return None;
                }
                Some(Passo {
                    t_ms: f[0].trim().parse().unwrap_or(0),
                    nome: unesc(f[1]),
                    ok: f[2].trim() != "0",
                    dur_ms: f[3].trim().parse().unwrap_or(0),
                    args: unesc(f[4]),
                    saida: unesc(f[5]),
                })
            })
            .collect()
    };
    let capturas = if campos[11].is_empty() {
        Vec::new()
    } else {
        campos[11].split(SEP_LISTA).map(unesc).collect()
    };
    Some(Chamada {
        id: campos[0].trim().parse().unwrap_or(0),
        ts_ms: campos[1].trim().parse().unwrap_or(0),
        quem: unesc(campos[2]),
        modo: unesc(campos[3]),
        provedor: unesc(campos[4]),
        modelo: unesc(campos[5]),
        dur_ms: campos[6].trim().parse().unwrap_or(0),
        flags: campos[7].trim().parse().unwrap_or(0),
        pedido: unesc(campos[8]),
        resposta: unesc(campos[9]),
        tarefa: unesc(campos[10]),
        capturas,
        passos,
    })
}

fn trava() -> &'static Mutex<()> {
    static L: Mutex<()> = Mutex::new(());
    &L
}

/// %APPDATA%\Shell (a mesma pasta do ajustes.txt)
pub fn pasta() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let p = base.join("Shell");
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn arquivo() -> PathBuf {
    pasta().join("registro-ia.jsonl")
}

/// anexa um turno (uma linha). Devolve false se não conseguiu gravar.
pub fn anexa(c: &Chamada) -> bool {
    let _g = trava().lock().unwrap_or_else(|e| e.into_inner());
    let caminho = arquivo();
    let l = format!("{}\n", linha(c));
    match std::fs::OpenOptions::new().create(true).append(true).open(&caminho) {
        Ok(mut f) => f.write_all(l.as_bytes()).is_ok() && f.flush().is_ok(),
        Err(_) => false,
    }
}

/// todas as chamadas, da mais antiga para a mais nova (linhas corrompidas são ignoradas)
pub fn le() -> Vec<Chamada> {
    let Ok(txt) = std::fs::read_to_string(arquivo()) else {
        return Vec::new();
    };
    txt.lines().filter_map(le_linha).collect()
}

fn reescreve(v: &[Chamada]) -> bool {
    let tmp = arquivo().with_extension("jsonl.tmp");
    {
        let mut f = match std::fs::File::create(&tmp) {
            Ok(f) => f,
            Err(_) => return false,
        };
        for c in v {
            if writeln!(f, "{}", linha(c)).is_err() {
                return false;
            }
        }
        if f.flush().is_err() {
            return false;
        }
    }
    std::fs::rename(&tmp, arquivo()).is_ok()
}

/// apaga as chamadas com estes ids; devolve quantas saíram
pub fn apaga_ids(ids: &[u64]) -> usize {
    if ids.is_empty() {
        return 0;
    }
    let _g = trava().lock().unwrap_or_else(|e| e.into_inner());
    let todas = le();
    let antes = todas.len();
    let ficam: Vec<Chamada> = todas.into_iter().filter(|c| !ids.contains(&c.id)).collect();
    let n = antes - ficam.len();
    if n > 0 && !reescreve(&ficam) {
        return 0;
    }
    n
}

/// apaga o arquivo inteiro
pub fn limpa() -> bool {
    let _g = trava().lock().unwrap_or_else(|e| e.into_inner());
    std::fs::remove_file(arquivo()).is_ok() || !arquivo().exists()
}

/// mantém só os últimos `dias` (0 = sem limite); devolve quantos turnos saíram
pub fn poda(dias: u64) -> usize {
    if dias == 0 {
        return 0;
    }
    let limite = agora_ms().saturating_sub(dias.saturating_mul(86_400_000));
    let _g = trava().lock().unwrap_or_else(|e| e.into_inner());
    let todas = le();
    let antes = todas.len();
    let ficam: Vec<Chamada> = todas.into_iter().filter(|c| c.ts_ms == 0 || c.ts_ms >= limite).collect();
    let n = antes - ficam.len();
    if n > 0 && !reescreve(&ficam) {
        return 0;
    }
    n
}

pub fn agora_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// exporta em Markdown (para colar num relatório ou mandar para alguém)
pub fn exporta_md(sel: &[Chamada], caminho: &std::path::Path) -> std::io::Result<()> {
    let mut s = String::from("# Nova — 对话与调用记录\n\n");
    for c in sel {
        s += &format!(
            "## {} · {} · {} / {} · {} ms{}\n\n",
            data_hora(c.ts_ms),
            if c.quem == "jarvis" { "Jarvis" } else { "Siri" },
            if c.provedor.is_empty() { "-" } else { c.provedor.as_str() },
            if c.modelo.is_empty() { "-" } else { c.modelo.as_str() },
            c.dur_ms,
            if c.erro() { " · 失败" } else if c.cancelada() { " · 已取消" } else { "" }
        );
        s += &format!("**你：** {}\n\n", c.pedido);
        if !c.resposta.trim().is_empty() {
            s += &format!("**回复：** {}\n\n", c.resposta.trim());
        }
        if !c.tarefa.trim().is_empty() {
            s += &format!("**后台任务：** {}\n\n", c.tarefa);
        }
        if !c.passos.is_empty() {
            s += "**调用链：**\n\n";
            for p in &c.passos {
                s += &format!(
                    "- `+{} ms` **{}** {} ({} ms)\n  - 参数：`{}`\n  - 返回：{}\n",
                    p.t_ms,
                    p.nome,
                    if p.ok { "成功" } else { "失败" },
                    p.dur_ms,
                    p.args.replace('\n', " ").replace('`', "\\`").chars().take(400).collect::<String>(),
                    p.saida.trim().replace('\n', " ").chars().take(400).collect::<String>()
                );
            }
            s += "\n";
        }
        if !c.capturas.is_empty() {
            s += "**截图：**\n\n";
            for p in &c.capturas {
                s += &format!("- {p}\n");
            }
            s += "\n";
        }
        s += "---\n\n";
    }
    std::fs::write(caminho, s)
}

/// data e hora locais a partir dos milissegundos unix
pub fn data_hora(ms: u64) -> String {
    let segs = (ms / 1000) as i64;
    let st = crate::app2d::from_min(segs / 60);
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond)
}

/// só a hora (HH:MM) para a lista
pub fn hora_min(ms: u64) -> String {
    let st = crate::app2d::from_min((ms / 1000) as i64 / 60);
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exemplo() -> Chamada {
        Chamada {
            id: 42,
            ts_ms: 1_700_000_000_000,
            quem: "jarvis".into(),
            modo: "实时".into(),
            provedor: "doubao".into(),
            modelo: "Doubao-Seed-Realtime-1.0".into(),
            dur_ms: 3210,
            flags: FLAG_VOZ,
            pedido: "帮我打开浏览器\n再搜索天气".into(),
            resposta: "好的，已经打开了。\t完成".into(),
            tarefa: String::new(),
            capturas: vec!["C:\\Users\\x\\Pictures\\Nova截图\\a.png".into()],
            passos: vec![Passo {
                t_ms: 120,
                nome: "act".into(),
                ok: true,
                dur_ms: 410,
                args: "{\"steps\":[{\"op\":\"open\",\"app\":\"chrome\"}]}".into(),
                saida: "opened chrome".into(),
            }],
        }
    }

    #[test]
    fn ida_e_volta_preserva_texto_e_passos() {
        let c = exemplo();
        let l = linha(&c);
        assert!(!l.contains('\n'), "a linha não pode ter quebra de linha");
        let d = le_linha(&l).expect("deve voltar");
        assert_eq!(d.pedido, c.pedido);
        assert_eq!(d.resposta, c.resposta);
        assert_eq!(d.capturas, c.capturas);
        assert_eq!(d.passos.len(), 1);
        assert_eq!(d.passos[0].args, c.passos[0].args);
        assert_eq!(d.passos[0].nome, "act");
        assert!(d.passos[0].ok);
    }

    #[test]
    fn linha_corrompida_e_ignorada() {
        assert!(le_linha("lixo").is_none());
        assert!(le_linha("").is_none());
    }

    #[test]
    fn resumo_curto_nao_passa_do_limite() {
        let mut c = exemplo();
        c.pedido = "一二三四五六七八九十".into();
        assert_eq!(c.resumo(4), "一二三四…");
    }
}
