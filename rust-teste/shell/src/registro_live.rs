//! 记录 Jarvis / Siri 的每一轮：问句、回答、工具调用链（含参数与返回）、截图路径、后台任务。
//!
//! 数据落在 `comum::registro`（%APPDATA%\Shell\registro-ia.jsonl，一轮一行，追加写）。这里只负责把一次对话
//! 过程攒起来，在结束时写一行；任何时刻只有一个“进行中的轮次”，开始新的一轮会自动把上一轮补写成
//! “（未完成）”记录，避免丢数据。

use std::sync::Mutex;
use std::time::Instant;

use comum::registro::{Chamada, Passo, FLAG_CANCELADO, FLAG_ERRO, FLAG_TAREFA, FLAG_VOZ};

/// 工具返回/参数各自最多记这么多字符（命令与返回值原样记录，只是防止极端长的输出把文件撑爆）
const MAX_TEXTO: usize = 16_000;

struct Turno {
    quem: String,
    modo: String,
    provedor: String,
    modelo: String,
    pedido: String,
    voz: bool,
    ts_ms: u64,
    inicio: Instant,
    passos: Vec<Passo>,
    capturas: Vec<String>,
    tarefa: String,
    resposta: String,
}

static ATUAL: Mutex<Option<Turno>> = Mutex::new(None);

fn corta(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    format!("{}…（共 {} 字）", s.chars().take(max).collect::<String>(), s.chars().count())
}

/// 记录开关（设置页「记录」分组：ilha_registro，默认开）
pub fn ativo() -> bool {
    crate::shell::setting("ilha_registro", "1") != "0"
}

/// 是否有正在记录的轮次
pub fn aberto() -> bool {
    trava().is_some()
}

static QUEM: Mutex<String> = Mutex::new(String::new());
/// 入口处记录“这一问是谁在问”（Siri 还是 Jarvis），供非实时代理写记录时使用
pub fn define_quem(quem: &str) {
    if let Ok(mut g) = QUEM.lock() {
        *g = quem.to_string();
    }
}
pub fn quem_atual() -> String {
    let q = QUEM.lock().map(|g| g.clone()).unwrap_or_default();
    if q.is_empty() { "siri".to_string() } else { q }
}

/// 保留天数（默认 90）
pub fn dias() -> u64 {
    crate::shell::setting("ilha_registro_dias", "90").trim().parse::<u64>().unwrap_or(90)
}

/// 实时模式的“服务商 / 模型”用于记录（取不到就留空，面板显示 “-”）
pub fn meta_live() -> (String, String) {
    let prov = crate::shell::setting("ilha_live_provedor", "gemini");
    let modelo = crate::ilha_live::live_valor(&prov, "ilha_live_modelo", "", |_, _| true);
    (prov, modelo)
}

/// 开始一轮（会先把还没结束的上一轮补写出去）
pub fn comeca(quem: &str, modo: &str, pedido: &str) {
    comeca_com(quem, modo, pedido, false)
}

pub fn comeca_voz(quem: &str, modo: &str, pedido: &str) {
    comeca_com(quem, modo, pedido, true)
}

fn comeca_com(quem: &str, modo: &str, pedido: &str, voz: bool) {
    if !ativo() {
        return;
    }
    // 上一轮开始新的一轮：已经有回答的按正常完成收尾；完全没有回答的才标记为取消
    let anterior_cancelada = trava().as_ref().map(|t| t.resposta.trim().is_empty()).unwrap_or(false);
    termina(None, false, anterior_cancelada);
    let (provedor, modelo) = meta_live();
    let t = Turno {
        quem: quem.to_string(),
        modo: modo.to_string(),
        provedor,
        modelo,
        pedido: pedido.trim().to_string(),
        voz,
        ts_ms: comum::registro::agora_ms(),
        inicio: Instant::now(),
        passos: Vec::new(),
        capturas: Vec::new(),
        tarefa: String::new(),
        resposta: String::new(),
    };
    *trava() = Some(t);
}

fn trava() -> std::sync::MutexGuard<'static, Option<Turno>> {
    ATUAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// 判断实时转写的新片段是不是同一句话的延续（而不是新一轮发言）。
/// 同一句是累计整句（新文本包含旧文本，或旧文本包含新文本）或开头大部分相同；
/// 仅靠时间间隔会把用户紧接着说的“嗯好/现在/关闭”等新一轮发言并进上一轮，导致回答被拼接、问句被覆盖。
fn mesma_fala(anterior: &str, novo: &str) -> bool {
    let a = anterior.trim();
    let b = novo.trim();
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b || a.starts_with(b) || b.starts_with(a) {
        return true;
    }
    let ca: Vec<char> = a.chars().collect();
    let cb: Vec<char> = b.chars().collect();
    let min = ca.len().min(cb.len());
    if min < 2 {
        return false;
    }
    let pref = ca.iter().zip(cb.iter()).take_while(|(x, y)| x == y).count();
    pref * 3 >= min * 2
}

static ULTIMO_INICIO: Mutex<Option<Instant>> = Mutex::new(None);
/// 实时路径的转写是一小段一小段来的：同一句话里只开一次记录，后面的片段只更新问句内容，
/// 避免一句话生成几十条记录；但间隔内出现不相干的新发言必须开新一轮，不能把两轮的回答拼在一起。
pub fn comeca_fala(quem: &str, modo: &str, pedido: &str, gap_ms: u64) {
    if !ativo() {
        return;
    }
    let agora = Instant::now();
    let mut ultimo = ULTIMO_INICIO.lock().unwrap_or_else(|e| e.into_inner());
    let perto = match *ultimo {
        Some(t) => agora.duration_since(t).as_millis() as u64 <= gap_ms,
        None => false,
    };
    let continua = {
        let g = trava();
        match g.as_ref() {
            Some(t) => perto && mesma_fala(&t.pedido, pedido),
            None => false,
        }
    };
    if continua {
        *ultimo = Some(agora);
        if let Some(t) = trava().as_mut() {
            let p = pedido.trim();
            if !p.is_empty() && p.chars().count() >= t.pedido.chars().count() {
                t.pedido = p.to_string();
            }
        }
        return;
    }
    *ultimo = Some(agora);
    drop(ultimo);
    comeca_com(quem, modo, pedido, true);
}

/// 非实时路径拿到真实的服务商/模型后补上
pub fn meta(provedor: &str, modelo: &str) {
    if let Some(t) = trava().as_mut() {
        if !provedor.trim().is_empty() {
            t.provedor = provedor.trim().to_string();
        }
        if !modelo.trim().is_empty() {
            t.modelo = modelo.trim().to_string();
        }
    }
}

/// 记一个工具步骤（参数与返回原样，只有超长才截断）
pub fn passo(nome: &str, args: &str, saida: &str, ok: bool, dur_ms: u64) {
    let cmds = crate::shell::setting("ilha_registro_cmd", "1") != "0";
    let shots = crate::shell::setting("ilha_registro_shot", "1") != "0";
    let mut capturou: Option<String> = None;
    if shots && matches!(nome, "screenshot" | "capture" | "screenshot_save" | "drive_screenshot") {
        if let Some(p) = caminho_da_captura(saida) {
            capturou = Some(p);
        }
    }
    let mut g = trava();
    let Some(t) = g.as_mut() else { return };
    let t_ms = t.inicio.elapsed().as_millis() as u64;
    t.passos.push(Passo {
        t_ms,
        nome: nome.to_string(),
        ok,
        dur_ms,
        args: if cmds { corta(args, MAX_TEXTO) } else { String::new() },
        saida: corta(saida, MAX_TEXTO),
    });
    if let Some(p) = capturou {
        t.capturas.push(p);
    }
}

/// 从 screenshot 的返回里取出保存路径（第一行 “screenshot saved: <路径>”）
fn caminho_da_captura(saida: &str) -> Option<String> {
    for l in saida.lines() {
        let l = l.trim();
        if let Some(p) = l.strip_prefix("screenshot saved:").or_else(|| l.strip_prefix("screenshot saved：")) {
            let p = p.trim();
            if !p.is_empty() {
                return Some(p.to_string());
            }
        }
        if let Some(p) = l.strip_prefix("latest saved screenshot:") {
            let p = p.trim();
            if !p.is_empty() {
                return Some(p.to_string());
            }
        }
    }
    None
}

/// 模型这一轮的输出（实时路径边流边攒）
pub fn resposta(trecho: &str) {
    if let Some(t) = trava().as_mut() {
        if t.resposta.chars().count() < MAX_TEXTO {
            t.resposta.push_str(trecho);
        }
    }
}

/// 这轮被交给了后台任务（复杂任务）
pub fn tarefa(nome: &str) {
    if let Some(t) = trava().as_mut() {
        t.tarefa = nome.trim().to_string();
    }
}

/// 记录 id：用开始时间，但保证进程内严格递增（同一毫秒里的两轮不会撞 id，删一条不会带走另一条）
static ULTIMO_ID: Mutex<u64> = Mutex::new(0);
fn proximo_id(ts: u64) -> u64 {
    let mut g = ULTIMO_ID.lock().unwrap_or_else(|e| e.into_inner());
    let v = if ts > *g { ts } else { *g + 1 };
    *g = v;
    v
}

/// 结束并写入；`resposta_final` 给定时用它，否则用攒下来的文本
pub fn termina(resposta_final: Option<&str>, erro: bool, cancelado: bool) {
    let t = trava().take();
    let Some(t) = t else { return };
    let resposta = resposta_final.map(|s| s.to_string()).unwrap_or(t.resposta);
    let mut flags = 0u32;
    if t.voz {
        flags |= FLAG_VOZ;
    }
    if erro {
        flags |= FLAG_ERRO;
    }
    if cancelado {
        flags |= FLAG_CANCELADO;
    }
    if !t.tarefa.is_empty() {
        flags |= FLAG_TAREFA;
    }
    let c = Chamada {
        id: proximo_id(t.ts_ms),
        ts_ms: t.ts_ms,
        quem: t.quem,
        modo: t.modo,
        provedor: t.provedor,
        modelo: t.modelo,
        dur_ms: t.inicio.elapsed().as_millis() as u64,
        flags,
        pedido: t.pedido,
        resposta,
        tarefa: t.tarefa,
        capturas: t.capturas,
        passos: t.passos,
    };
    if !c.pedido.is_empty() || !c.passos.is_empty() {
        comum::registro::anexa(&c);
    }
}

/// 启动时清理过期记录，之后每 6 小时一次（保留天数在设置里；90 = 默认）。
/// 先等设置加载完再清理：否则刚启动时读到的是默认 90 天，会把用户设成“永久保留”的老记录删掉。
pub fn inicia() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(25));
        loop {
            let n = comum::registro::poda(dias());
            if n > 0 {
                crate::log!("registro: {n} 条超过 {} 天的记录已清理", dias());
            }
            std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{caminho_da_captura, mesma_fala};

    #[test]
    fn extrai_o_caminho_da_captura() {
        let s = "screenshot saved: C:\\Users\\a\\Pictures\\Nova截图\\截图-1.png\nimage=1920x1080 region=0,0,1920,1080";
        assert_eq!(caminho_da_captura(s).as_deref(), Some("C:\\Users\\a\\Pictures\\Nova截图\\截图-1.png"));
        assert!(caminho_da_captura("ERROR: could not capture").is_none());
    }

    #[test]
    fn mesma_fala_agrupa_so_a_mesma_frase() {
        assert!(mesma_fala("打开微信", "打开微信"));
        assert!(mesma_fala("打开微", "打开微信"));
        assert!(mesma_fala("打开微信然后发消息", "打开微信"));
        // 紧接着的新一轮发言不能被并进上一轮（否则回答被拼接、问句被覆盖）
        assert!(!mesma_fala("打开备忘录", "现在"));
        assert!(!mesma_fala("最毒的是吧", "现在。"));
        assert!(!mesma_fala("", "在吗"));
    }
}
