//! 记录面板（NovaRegistro.exe）：看 Jarvis 与 Siri 的每一轮对话——问句、回答、工具调用链（参数与返回）、
//! 截图路径、后台任务；可按调用者 / 模式 / 服务商 / 模型 / 时间 / 状态筛选，支持全文搜索（边打边筛）、
//! 日期分组、↑↓ 换条、调用链时间线（点开看参数与返回）、单条/多条删除、清空与导出 Markdown。
//!
//! 数据只在 `%APPDATA%\Shell\registro-ia.jsonl`（Shell 追加写，这里只读 + 删除/导出）；文件一变就自动刷新，
//! 所以 Jarvis / Siri 那边刚说完话，这边就能看到。关掉窗口不占内存。
#![windows_subsystem = "windows"]

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use comum::app2d::{self, *};
use comum::registro::{Chamada, Passo};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Gdi::{HDC, ScreenToClient};
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

const TOOL: f32 = 56.0; // 顶部工具条高
const ROW: f32 = 68.0; // 列表行高
const CAB: f32 = 24.0; // 列表里的日期分组标题高
const PAD: f32 = 16.0;

const QUEM_TODOS: u8 = 0;
const QUEM_JARVIS: u8 = 1;
const QUEM_SIRI: u8 = 2;

const MODO_TODOS: u8 = 0;
const MODO_LIVE: u8 = 1;
const MODO_API: u8 = 2;
const MODO_TAREFA: u8 = 3;

const ST_TODOS: u8 = 0;
const ST_ERRO: u8 = 1;
const ST_CANCEL: u8 = 2;

const D_TODOS: u8 = 0;
const D_HOJE: u8 = 1;
const D_7: u8 = 2;
const D_30: u8 = 3;

const H_LINHA: u8 = 1;
const H_QUEM: u8 = 2;
const H_MODO: u8 = 3;
const H_STATUS: u8 = 4;
const H_DIAS: u8 = 5;
const H_BUSCAR: u8 = 6;
const H_BOTAO: u8 = 7;
const H_PASSO: u8 = 8;
const H_CAPTURA: u8 = 9;
const H_PROV: u8 = 10;
const H_MODELO: u8 = 11;
const H_MARCA: u8 = 12;

#[derive(Clone, Copy)]
struct Hit {
    k: u8,
    a: u32,
    b: u64,
    r: RectF,
}

/// 按窗口大小算出的布局（小屏也放得下：侧栏/列表按比例收窄、项高收紧）
#[derive(Clone, Copy)]
struct Lay {
    sb: f32,
    list: f32,
    item: f32,
    item_gap: f32,
    top: f32,
    compact: bool,
    /// 侧栏放不下时只显示 3 组（调用者 / 模式 / 时间），状态筛选收进工具条
    sem_status: bool,
}

fn lay(w: f32, h: f32) -> Lay {
    let compact = w < 960.0;
    let sb = if compact { (w * 0.27).clamp(176.0, 216.0) } else { 232.0 };
    let list = if compact { (w * 0.34).clamp(240.0, 330.0) } else { 396.0 };
    let item = if h < 640.0 { 23.0 } else { 26.0 };
    let item_gap = item + 1.0;
    let top = if h < 560.0 { 44.0 } else { 62.0 };
    Lay { sb, list, item, item_gap, top, compact, sem_status: h < 560.0 }
}

#[derive(Clone)]
enum Linha {
    Dia(String),
    Item(usize),
}

struct St {
    w: f32,
    h: f32,
    todos: Vec<Chamada>,
    vis: Vec<usize>,
    /// 列表里真正画出来的行（日期分组标题 + 记录），滚动与命中都按它算
    linhas: Vec<Linha>,
    sel: Option<usize>,
    multi: HashSet<u64>,
    /// Shift+点击的范围选择锚点（todos 下标）
    ancora: Option<usize>,
    quem: u8,
    modo: u8,
    status: u8,
    dias: u8,
    /// 服务商 / 模型的筛选值（空 = 全部）与统计出来的可选值
    prov: String,
    modelo: String,
    provedores: Vec<(String, usize)>,
    modelos: Vec<(String, usize)>,
    busca: String,
    scroll_s: f32,
    scroll_l: f32,
    scroll_d: f32,
    hot: i32,
    hits: Vec<Hit>,
    abertos: HashSet<u64>,
    aviso: (String, Option<Instant>),
    /// 上次读到的 (修改时间, 大小)：变了就自动刷新（边聊边看）
    marca: Option<(u64, u64)>,
}

impl Default for St {
    fn default() -> Self {
        St {
            w: 1180.0,
            h: 760.0,
            todos: Vec::new(),
            vis: Vec::new(),
            linhas: Vec::new(),
            sel: None,
            multi: HashSet::new(),
            ancora: None,
            quem: QUEM_TODOS,
            modo: MODO_TODOS,
            status: ST_TODOS,
            dias: D_TODOS,
            prov: String::new(),
            modelo: String::new(),
            provedores: Vec::new(),
            modelos: Vec::new(),
            busca: String::new(),
            scroll_s: 0.0,
            scroll_l: 0.0,
            scroll_d: 0.0,
            hot: 0,
            hits: Vec::new(),
            abertos: HashSet::new(),
            aviso: (String::new(), None),
            marca: None,
        }
    }
}

static A: Global<Option<St>> = Global::new(None);
fn a() -> &'static mut St {
    A.get().as_mut().unwrap()
}

fn cor_jarvis() -> Cor {
    rgb(64, 210, 255, 1.0)
}
fn cor_siri() -> Cor {
    rgb(191, 90, 242, 1.0)
}
fn cor_erro() -> Cor {
    rgb(255, 69, 58, 1.0)
}
fn cor_cancel() -> Cor {
    rgb(255, 159, 10, 1.0)
}
fn cor_ok() -> Cor {
    rgb(52, 199, 89, 1.0)
}

fn alfa(c: Cor, a: f32) -> Cor {
    col(c.r, c.g, c.b, a)
}

fn tinta(escuro: bool, a: f32) -> Cor {
    if escuro {
        rgb(255, 255, 255, a)
    } else {
        rgb(0, 0, 0, a)
    }
}

fn fundo(escuro: bool) -> Cor {
    if escuro {
        rgb(28, 28, 30, 1.0)
    } else {
        rgb(247, 247, 248, 1.0)
    }
}

fn cartao(escuro: bool) -> Cor {
    if escuro {
        rgb(255, 255, 255, 0.06)
    } else {
        rgb(0, 0, 0, 0.045)
    }
}

fn mono(tam: f32, wrap: bool) -> IDWriteTextFormat {
    let fam = if has_font("Consolas") { "Consolas" } else { "Cascadia Mono" };
    fmt_full(tam, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, wrap, Some(fam))
}

/// 换行文本的真实高度
fn medir(t: &str, f: &IDWriteTextFormat, largura: f32) -> f32 {
    if t.is_empty() {
        return 0.0;
    }
    unsafe {
        if let Ok(lay) = dw().CreateTextLayout(&w(t), f, largura.max(8.0), 100000.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if lay.GetMetrics(&mut m).is_ok() {
                return m.height.ceil().max(13.0);
            }
        }
    }
    19.0
}

fn passos_txt(n: usize) -> String {
    if n == 0 {
        String::new()
    } else if n == 1 {
        tr_pick(" · 1 步", " · 1 step")
    } else {
        tr_pick(&format!(" · {n} 步"), &format!(" · {n} steps"))
    }
}

/// 文件指纹（修改时间 + 大小）：自动刷新用它判断有没有新记录
fn marca_arquivo() -> Option<(u64, u64)> {
    let md = std::fs::metadata(comum::registro::arquivo()).ok()?;
    let t = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
    Some((t, md.len()))
}

/// 服务商 / 模型的可选值（按条数多的排前面）；筛选值失效时回到“全部”
fn catalogo() {
    let st = a();
    let mut prov: HashMap<String, usize> = HashMap::new();
    let mut mod_: HashMap<String, usize> = HashMap::new();
    for c in &st.todos {
        if !c.provedor.trim().is_empty() {
            *prov.entry(c.provedor.clone()).or_default() += 1;
        }
        if !c.modelo.trim().is_empty() {
            *mod_.entry(c.modelo.clone()).or_default() += 1;
        }
    }
    let mut pv: Vec<(String, usize)> = prov.into_iter().collect();
    pv.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
    let mut mv: Vec<(String, usize)> = mod_.into_iter().collect();
    mv.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
    if !st.prov.is_empty() && !pv.iter().any(|(n, _)| *n == st.prov) {
        st.prov.clear();
    }
    if !st.modelo.is_empty() && !mv.iter().any(|(n, _)| *n == st.modelo) {
        st.modelo.clear();
    }
    st.provedores = pv;
    st.modelos = mv;
}

fn recarrega() {
    a().marca = marca_arquivo();
    let sel_id = {
        let st = a();
        st.sel.and_then(|i| st.todos.get(i).map(|c| c.id))
    };
    let mut v = comum::registro::le();
    v.sort_by_key(|c| c.ts_ms);
    {
        let st = a();
        st.todos = v;
        // 多选记录里已经不存在的 id 丢掉，避免删除后统计与操作对不上
        let todos = &st.todos;
        st.multi.retain(|id| todos.iter().any(|c| c.id == *id));
        st.ancora = None;
    }
    catalogo();
    refaz();
    a().scroll_l = 0.0;
    a().scroll_d = 0.0;
    // 选中项按 id 还原（删掉一条后下标会整体前移，不能只检查越界）
    if let Some(id) = sel_id {
        let st = a();
        if !st.vis.is_empty() {
            st.sel = st.todos.iter().position(|c| c.id == id).filter(|p| st.vis.contains(p)).or_else(|| st.vis.first().copied());
        }
    }
    invalidate();
}

/// 后台自动刷新：文件变了就重载，尽量保持当前选中与滚动位置
fn recarrega_auto() {
    let m = marca_arquivo();
    if m == a().marca {
        return;
    }
    let id_sel = a().sel.map(|i| a().todos[i].id);
    let abertos = a().abertos.clone();
    a().marca = m;
    let mut v = comum::registro::le();
    v.sort_by_key(|c| c.ts_ms);
    a().todos = v;
    catalogo();
    refaz();
    if let Some(id) = id_sel {
        let st = a();
        if let Some(p) = st.todos.iter().position(|c| c.id == id) {
            if st.vis.contains(&p) {
                st.sel = Some(p);
            }
        }
    }
    a().abertos = abertos;
    {
        let st = a();
        let todos = &st.todos;
        st.multi.retain(|id| todos.iter().any(|c| c.id == *id));
    }
    invalidate();
}

fn texto_bate(c: &Chamada, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let q = q.to_lowercase();
    if c.pedido.to_lowercase().contains(&q) || c.resposta.to_lowercase().contains(&q) {
        return true;
    }
    if c.provedor.to_lowercase().contains(&q) || c.modelo.to_lowercase().contains(&q) || c.tarefa.to_lowercase().contains(&q) {
        return true;
    }
    c.passos.iter().any(|p| p.nome.to_lowercase().contains(&q) || p.args.to_lowercase().contains(&q) || p.saida.to_lowercase().contains(&q))
}

fn so_dia(s: &str) -> &str {
    s.get(..10).unwrap_or(s)
}

/// 列表里的日期分组标题：今天 / 昨天 / 具体日期
fn rotulo_dia(ts: u64, agora: u64) -> String {
    let ds = comum::registro::data_hora(ts);
    let hs = comum::registro::data_hora(agora);
    let ys = comum::registro::data_hora(agora.saturating_sub(86_400_000));
    let dia = so_dia(&ds);
    if dia == so_dia(&hs) {
        tr_pick("今天", "Today").to_string()
    } else if dia == so_dia(&ys) {
        tr_pick("昨天", "Yesterday").to_string()
    } else {
        dia.to_string()
    }
}

fn refaz() {
    let st = a();
    let agora = comum::registro::agora_ms();
    let limite = match st.dias {
        D_HOJE => agora.saturating_sub(86_400_000),
        D_7 => agora.saturating_sub(7 * 86_400_000),
        D_30 => agora.saturating_sub(30 * 86_400_000),
        _ => 0,
    };
    let mut v: Vec<usize> = (0..st.todos.len())
        .filter(|i| {
            let c = &st.todos[*i];
            let quem_ok = match st.quem {
                QUEM_JARVIS => c.quem == "jarvis",
                QUEM_SIRI => c.quem == "siri",
                _ => true,
            };
            let modo_ok = match st.modo {
                MODO_LIVE => c.modo.contains("实时"),
                MODO_API => c.modo.contains("非实时"),
                MODO_TAREFA => c.eh_tarefa() || c.modo.contains("后台"),
                _ => true,
            };
            let st_ok = match st.status {
                ST_ERRO => c.erro(),
                ST_CANCEL => c.cancelada(),
                _ => true,
            };
            let tempo_ok = limite == 0 || c.ts_ms >= limite;
            let prov_ok = st.prov.is_empty() || c.provedor == st.prov;
            let modelo_ok = st.modelo.is_empty() || c.modelo == st.modelo;
            quem_ok && modo_ok && st_ok && tempo_ok && prov_ok && modelo_ok && texto_bate(c, &st.busca)
        })
        .collect();
    v.reverse();
    st.vis = v;
    // 按日期插小标题，列表读起来有段落
    let mut linhas = Vec::with_capacity(st.vis.len() + 4);
    let mut ultimo = String::new();
    for idx in &st.vis {
        let rot = rotulo_dia(st.todos[*idx].ts_ms, agora);
        if rot != ultimo {
            linhas.push(Linha::Dia(rot.clone()));
            ultimo = rot;
        }
        linhas.push(Linha::Item(*idx));
    }
    st.linhas = linhas;
    if st.sel.is_some_and(|i| !st.vis.contains(&i)) {
        st.sel = None;
    }
    if st.sel.is_none() {
        st.sel = st.vis.first().copied();
    }
}

fn altura_lista(st: &St) -> f32 {
    st.linhas
        .iter()
        .map(|l| match l {
            Linha::Dia(_) => CAB,
            Linha::Item(_) => ROW,
        })
        .sum()
}

/// 侧栏内容总高（分组：调用者 / 模式 / 时间 / 状态 / 服务商 / 模型）
fn altura_sidebar(l: &Lay, st: &St) -> f32 {
    let mut h = 0.0;
    h += 17.0 + 3.0 * l.item_gap + 6.0;
    h += 17.0 + 4.0 * l.item_gap + 6.0;
    h += 17.0 + 4.0 * l.item_gap + 6.0;
    if !l.sem_status {
        h += 17.0 + 3.0 * l.item_gap + 6.0;
    }
    if !st.provedores.is_empty() {
        h += 17.0 + (st.provedores.len() as f32 + 1.0) * l.item_gap + 6.0;
    }
    if !st.modelos.is_empty() {
        h += 17.0 + (st.modelos.len() as f32 + 1.0) * l.item_gap + 6.0;
    }
    h
}

/// 当前筛选结果的量化统计（评测用）：成功率、平均步数、平均耗时；没有记录时返回 None
fn stats_texto(st: &St) -> Option<String> {
    let n = st.vis.len();
    if n == 0 {
        return None;
    }
    let mut ok = 0usize;
    let mut passos = 0usize;
    let mut dur = 0u64;
    for i in &st.vis {
        let c = &st.todos[*i];
        if !c.erro() && !c.cancelada() {
            ok += 1;
        }
        passos += c.passos.len();
        dur += c.dur_ms;
    }
    let pct = ok * 100 / n;
    Some(tr_pick(
        &format!("成功 {pct}% · 均 {:.1} 步 · 均 {:.1}s", passos as f32 / n as f32, dur as f32 / 1000.0 / n as f32),
        &format!("{pct}% ok · {:.1} steps avg · {:.1}s avg", passos as f32 / n as f32, dur as f32 / 1000.0 / n as f32),
    ))
}

fn aviso(msg: &str) {
    a().aviso = (msg.to_string(), Some(Instant::now()));
    invalidate();
}

fn ids_selecionados() -> Vec<u64> {
    let st = a();
    if !st.multi.is_empty() {
        return st.multi.iter().copied().collect();
    }
    st.sel.map(|i| vec![st.todos[i].id]).unwrap_or_default()
}

/// ↑/↓ 在列表里换一条，让选中行始终留在可见范围内
fn passo_selecao(d: i32) {
    let st = a();
    if st.vis.is_empty() {
        return;
    }
    let pos = st.sel.and_then(|i| st.vis.iter().position(|x| *x == i));
    let novo = match pos {
        Some(p) => (p as i32 + d).clamp(0, st.vis.len() as i32 - 1) as usize,
        None => 0,
    };
    let idx = st.vis[novo];
    st.sel = Some(idx);
    st.ancora = Some(idx);
    st.scroll_d = 0.0;
    let mut y = 0.0;
    let mut topo = 0.0;
    for linha in st.linhas.clone() {
        match linha {
            Linha::Dia(_) => y += CAB,
            Linha::Item(i) => {
                if i == idx {
                    topo = y;
                }
                y += ROW;
            }
        }
    }
    let area = (st.h - TOOL - 8.0).max(40.0);
    if topo < st.scroll_l {
        st.scroll_l = topo;
    } else if topo + ROW > st.scroll_l + area {
        st.scroll_l = topo + ROW - area;
    }
    invalidate();
}

/// Shift+点击：按可见列表顺序选中锚点到当前项之间的一整段（替换原多选，锚点保持不变）
fn seleciona_faixa(ancora: usize, idx: usize) {
    let st = a();
    let Some(da) = st.vis.iter().position(|x| *x == ancora).or_else(|| st.vis.iter().position(|x| *x == idx)) else { return };
    let Some(ate) = st.vis.iter().position(|x| *x == idx) else { return };
    let (lo, hi) = if da <= ate { (da, ate) } else { (ate, da) };
    st.multi.clear();
    for p in lo..=hi {
        let id = st.todos[st.vis[p]].id;
        st.multi.insert(id);
    }
    st.sel = Some(idx);
    st.scroll_d = 0.0;
}

fn apaga_selecionados() {
    let ids = ids_selecionados();
    if ids.is_empty() {
        return;
    }
    let n = comum::registro::apaga_ids(&ids);
    a().multi.clear();
    recarrega();
    aviso(&tr_pick(&format!("已删除 {n} 条记录"), &format!("Deleted {n} record(s)")));
}

fn limpa_tudo() {
    let r = message_box(
        tr_pick("清空所有对话与调用记录？此操作无法撤销。", "Delete all conversation and tool records? This cannot be undone.").as_str(),
        tr_pick("清空记录", "Clear records").as_str(),
        MB_YESNO | MB_ICONWARNING,
    );
    if r == IDYES {
        comum::registro::limpa();
        a().multi.clear();
        a().sel = None;
        recarrega();
        aviso(&tr_pick("记录已清空", "Records cleared"));
    }
}

fn exporta() {
    let Some(p) = pick_file(true, &[("Markdown", "*.md")], Some("md"), Some("Nova-记录.md")) else { return };
    let st = a();
    let sel: Vec<Chamada> = if !st.multi.is_empty() {
        st.todos.iter().filter(|c| st.multi.contains(&c.id)).cloned().collect()
    } else {
        st.vis.iter().map(|i| st.todos[*i].clone()).collect()
    };
    match comum::registro::exporta_md(&sel, std::path::Path::new(&p)) {
        Ok(_) => aviso(&tr_pick(&format!("已导出 {} 条", sel.len()), &format!("Exported {} record(s)", sel.len()))),
        Err(e) => aviso(&format!("{e}")),
    }
}

// ---------------------------------------------------------------- 小部件

fn pill(r: RectF, rotulo: &str, ativo: bool, escuro: bool, hot: bool, tam: f32, f: &IDWriteTextFormat) {
    let base = if ativo {
        if escuro {
            rgb(255, 255, 255, 0.16)
        } else {
            rgb(0, 0, 0, 0.10)
        }
    } else if hot {
        if escuro {
            rgb(255, 255, 255, 0.085)
        } else {
            rgb(0, 0, 0, 0.05)
        }
    } else {
        rgb(0, 0, 0, 0.0)
    };
    fill(r, base, 7.0);
    let dy = (tam - 14.0) / 2.0;
    text(rotulo, f, rf(r.left + 10.0, r.top + dy + 1.0, r.right - 6.0, r.bottom - dy), if ativo { tinta(escuro, 0.95) } else { tinta(escuro, 0.62) });
}

fn badge(r: RectF, cor: Cor, rotulo: &str, f: &IDWriteTextFormat) {
    fill(r, alfa(cor, 0.16), (r.bottom - r.top) / 2.0);
    stroke_rect(r, alfa(cor, 0.36), (r.bottom - r.top) / 2.0, 1.0);
    text(rotulo, f, rf(r.left + 7.0, r.top + 1.5, r.right - 4.0, r.bottom - 1.0), cor);
}

fn eh_hot(st: &St, k: u8, a: u32) -> bool {
    st.hot != 0 && st.hot / 10_000 == k as i32 && st.hot % 10_000 == a as i32
}

fn botao(st: &mut St, r: RectF, rotulo: &str, id: u8, escuro: bool, f: &IDWriteTextFormat) {
    let hot = eh_hot(st, H_BOTAO, id as u32);
    let perigo = id == 3;
    let base = if perigo {
        if hot {
            alfa(cor_erro(), 0.28)
        } else {
            alfa(cor_erro(), 0.14)
        }
    } else if hot {
        if escuro {
            rgb(255, 255, 255, 0.15)
        } else {
            rgb(0, 0, 0, 0.08)
        }
    } else if escuro {
        rgb(255, 255, 255, 0.07)
    } else {
        rgb(0, 0, 0, 0.045)
    };
    fill(r, base, 9.0);
    text(rotulo, f, rf(r.left + 11.0, r.top + 8.0, r.right - 8.0, r.bottom - 4.0), if perigo { cor_erro() } else { tinta(escuro, 0.82) });
    st.hits.push(Hit { k: H_BOTAO, a: id as u32, b: 0, r });
}

// ---------------------------------------------------------------- 绘制

fn paint() {
    if !begin_paint() {
        return;
    }
    let escuro = dark();
    let st = a();
    st.hits.clear();
    clear(fundo(escuro));

    let st_w;
    let st_h;
    let k2 = sc();
    {
        // 每帧按客户区/当前 DPI 重新算逻辑尺寸：窗口在 200% 的高分屏上创建后 DPI 会变，
        // 只在 WM_SIZE 里算一次会用错比例，界面被放大一倍。
        let mut r = RECT::default();
        let k = k2.max(1.0);
        unsafe {
            let _ = GetClientRect(app2d::wnd(), &mut r);
        }
        st_w = ((r.right - r.left) as f32 / k).max(200.0);
        st_h = ((r.bottom - r.top) as f32 / k).max(160.0);
        st.w = st_w;
        st.h = st_h;
    }
    let l = lay(st_w, st_h);

    let f = fmt_wa(12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_b = fmt_wa(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_grp = fmt_wa(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_titulo = fmt_wa(17.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_mini = fmt_wa(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_bg = fmt_wa(10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_chk = fmt_wa(11.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    let f_chip = fmt_wa(if l.compact { 11.5 } else { 12.5 }, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);

    // ---------- 侧栏
    fill(rf(0.0, 0.0, l.sb, st_h), sidebar_color(), 0.0);
    text(&tr_pick("记录", "Records"), &f_titulo, rf(PAD, 14.0, l.sb - PAD, 40.0), tinta(escuro, 0.92));
    if !l.compact {
        text(
            &tr_pick("Jarvis 与 Siri 的对话与操作", "Jarvis & Siri conversations"),
            &fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING),
            rf(PAD, 38.0, l.sb - PAD, 54.0),
            tinta(escuro, 0.42),
        );
    }
    let itens_quem: [(String, u8); 3] = [(tr_pick("全部", "All"), QUEM_TODOS), ("Jarvis".into(), QUEM_JARVIS), ("Siri".into(), QUEM_SIRI)];
    let itens_modo: [(String, u8); 4] = [
        (tr_pick("全部", "All"), MODO_TODOS),
        (tr_pick("实时", "Realtime"), MODO_LIVE),
        (tr_pick("非实时", "Non-realtime"), MODO_API),
        (tr_pick("后台任务", "Background"), MODO_TAREFA),
    ];
    let itens_status: [(String, u8); 3] = [
        (tr_pick("全部", "All"), ST_TODOS),
        (tr_pick("仅失败", "Failed"), ST_ERRO),
        (tr_pick("仅取消", "Cancelled"), ST_CANCEL),
    ];
    let itens_dias: [(String, u8); 4] = [
        (tr_pick("全部", "All"), D_TODOS),
        (tr_pick("今天", "Today"), D_HOJE),
        (tr_pick("近 7 天", "7 days"), D_7),
        (tr_pick("近 30 天", "30 days"), D_30),
    ];
    // 侧栏可滚动：服务商 / 模型是从数据里长出来的分组，条目多时靠滚轮看
    let sb_top = l.top - 4.0;
    let sb_bot = st_h - 26.0;
    let total_s = altura_sidebar(&l, st);
    st.scroll_s = st.scroll_s.clamp(0.0, (total_s - (sb_bot - sb_top)).max(0.0));
    push_clip(rf(0.0, sb_top, l.sb, sb_bot));
    let mut y = l.top - st.scroll_s;
    {
        let grupos: [(&str, &[(String, u8)], u8, u8); 3] = [
            (&tr_pick("调用者", "Caller"), &itens_quem, st.quem, H_QUEM),
            (&tr_pick("模式", "Mode"), &itens_modo, st.modo, H_MODO),
            (&tr_pick("时间", "Time"), &itens_dias, st.dias, H_DIAS),
        ];
        for (titulo, itens, atual, tipo) in grupos {
            text(titulo, &f_grp, rf(PAD, y, l.sb - PAD, y + 14.0), tinta(escuro, 0.40));
            y += 17.0;
            for (rot, val) in itens {
                let r = rf(10.0, y, l.sb - 10.0, y + l.item);
                if r.bottom >= sb_top && r.top <= sb_bot {
                    pill(r, rot, atual == *val, escuro, eh_hot(st, tipo, *val as u32), l.item, &f_chip);
                    if r.top >= sb_top && r.bottom <= sb_bot {
                        st.hits.push(Hit { k: tipo, a: *val as u32, b: 0, r });
                    }
                }
                y += l.item_gap;
            }
            y += 6.0;
        }
        // 状态：窗口够高才显示（小屏时收起来）
        if !l.sem_status {
            text(&tr_pick("状态", "Status"), &f_grp, rf(PAD, y, l.sb - PAD, y + 14.0), tinta(escuro, 0.40));
            y += 17.0;
            for (rot, val) in itens_status {
                let r = rf(10.0, y, l.sb - 10.0, y + l.item);
                if r.bottom >= sb_top && r.top <= sb_bot {
                    pill(r, &rot, st.status == val, escuro, eh_hot(st, H_STATUS, val as u32), l.item, &f_chip);
                    if r.top >= sb_top && r.bottom <= sb_bot {
                        st.hits.push(Hit { k: H_STATUS, a: val as u32, b: 0, r });
                    }
                }
                y += l.item_gap;
            }
            y += 6.0;
        }
    }
    // 服务商 / 模型（谁答的、用的哪个模型）
    for (titulo, lista, tipo, atual) in [
        (tr_pick("服务商", "Provider"), st.provedores.clone(), H_PROV, st.prov.clone()),
        (tr_pick("模型", "Model"), st.modelos.clone(), H_MODELO, st.modelo.clone()),
    ] {
        if lista.is_empty() {
            continue;
        }
        text(&titulo, &f_grp, rf(PAD, y, l.sb - PAD, y + 14.0), tinta(escuro, 0.40));
        y += 17.0;
        let mut itens: Vec<(String, String)> = vec![(tr_pick("全部", "All"), String::new())];
        itens.extend(lista.iter().map(|(n, c)| (format!("{n} · {c}"), n.clone())));
        for (i, (rot, val)) in itens.iter().enumerate() {
            let r = rf(10.0, y, l.sb - 10.0, y + l.item);
            if r.bottom >= sb_top && r.top <= sb_bot {
                pill(r, rot, *val == atual, escuro, eh_hot(st, tipo, i as u32), l.item, &f_chip);
                if r.top >= sb_top && r.bottom <= sb_bot {
                    st.hits.push(Hit { k: tipo, a: i as u32, b: 0, r });
                }
            }
            y += l.item_gap;
        }
        y += 6.0;
    }
    pop_clip();
    if total_s > (sb_bot - sb_top) + 1.0 {
        let vh = sb_bot - sb_top;
        let hgt = (vh * vh / total_s).max(30.0);
        let pos = sb_top + (vh - hgt) * (st.scroll_s / (total_s - vh));
        fill(rf(l.sb - 7.0, pos, l.sb - 3.0, pos + hgt), tinta(escuro, 0.22), 2.0);
    }
    {
        let mut linha = tr_pick(
            &format!("共 {} 条 · 显示 {}", st.todos.len(), st.vis.len()),
            &format!("{} total · {} shown", st.todos.len(), st.vis.len()),
        );
        let falhas = st.todos.iter().filter(|c| c.erro()).count();
        if falhas > 0 {
            linha += &tr_pick(&format!(" · {falhas} 失败"), &format!(" · {falhas} failed"));
        }
        if !st.multi.is_empty() {
            linha += &tr_pick(&format!(" · 已选 {} 条", st.multi.len()), &format!(" · {} selected", st.multi.len()));
        }
        text(&linha, &f_mini, rf(PAD, st_h - 22.0, l.sb - PAD, st_h - 6.0), if st.multi.is_empty() { tinta(escuro, 0.45) } else { rgb(10, 132, 255, 0.95) });
        // 当前筛选的量化统计：成功率 / 平均步数 / 平均耗时（改动前后可以直接对比）
        if let Some(s) = stats_texto(st) {
            text(&s, &f_mini, rf(PAD, st_h - 38.0, l.sb - PAD, st_h - 24.0), tinta(escuro, 0.38));
        }
    }

    // ---------- 顶部工具条
    fill(rf(l.sb, 0.0, st_w, TOOL), if escuro { rgb(255, 255, 255, 0.03) } else { rgb(255, 255, 255, 0.62) }, 0.0);
    let br_rect = rf(l.sb + 12.0, 12.0, l.sb + l.list - 10.0, 44.0);
    if escuro {
        fill(br_rect, rgb(255, 255, 255, 0.07), 9.0);
    } else {
        fill(br_rect, rgb(255, 255, 255, 0.92), 9.0);
    }
    stroke_rect(br_rect, tinta(escuro, 0.10), 9.0, 1.0);
    icon_search(pt(br_rect.left + 15.0, (br_rect.top + br_rect.bottom) / 2.0), tinta(escuro, 0.45), 1.1);
    let vazio = st.busca.is_empty();
    let busca_txt = if vazio {
        tr_pick("搜索…", "Search…")
    } else {
        st.busca.clone()
    };
    text(&busca_txt, &f, rf(br_rect.left + 30.0, br_rect.top + 7.0, br_rect.right - 8.0, br_rect.bottom - 4.0), if vazio { tinta(escuro, 0.36) } else { tinta(escuro, 0.88) });
    st.hits.push(Hit { k: H_BUSCAR, a: 0, b: 0, r: br_rect });

    let mut bx = st_w - 10.0;
    let botoes = [(tr_pick("清空", "Clear"), 3u8), (tr_pick("删除", "Delete"), 2), (tr_pick("导出", "Export"), 1), (tr_pick("刷新", "Refresh"), 0)];
    for (rot, id) in botoes {
        let wdt = text_w(&f_b, &rot) + 20.0;
        let r = rf(bx - wdt, 12.0, bx, 44.0);
        if r.left < l.sb + l.list + 4.0 {
            break; // 窗口太窄：先保留左侧的搜索
        }
        botao(st, r, &rot, id, escuro, &f_b);
        bx = r.left - 8.0;
    }

    // ---------- 列表
    fill(rf(l.sb, TOOL, l.sb + l.list, st_h), if escuro { rgb(0, 0, 0, 0.10) } else { rgb(255, 255, 255, 0.45) }, 0.0);
    let area_lista = st_h - TOOL - 8.0;
    let total_h = altura_lista(st);
    st.scroll_l = st.scroll_l.clamp(0.0, (total_h - area_lista).max(0.0));
    push_clip(rf(l.sb, TOOL, l.sb + l.list, st_h));
    let mut yy = TOOL + 6.0 - st.scroll_l;
    for linha in st.linhas.clone() {
        if let Linha::Dia(rot) = &linha {
            if yy + CAB >= TOOL && yy <= st_h {
                text(rot, &f_grp, rf(l.sb + 14.0, yy + 3.0, l.sb + l.list - 10.0, yy + CAB - 2.0), tinta(escuro, 0.42));
            }
            yy += CAB;
            continue;
        }
        let Linha::Item(idx) = linha else { continue };
        let r = rf(l.sb + 6.0, yy, l.sb + l.list - 6.0, yy + ROW - 6.0);
        if r.bottom >= TOOL && r.top <= st_h {
            let c = &st.todos[idx];
            let atual = st.sel == Some(idx);
            let marcado = st.multi.contains(&c.id);
            if atual || marcado {
                fill(r, if escuro { rgb(255, 255, 255, 0.12) } else { rgb(0, 0, 0, 0.07) }, 10.0);
            } else if eh_hot(st, H_LINHA, idx as u32) {
                fill(r, if escuro { rgb(255, 255, 255, 0.06) } else { rgb(0, 0, 0, 0.035) }, 10.0);
            }
            // 每行左侧的复选框：点它把这条加入/移出多选（不影响其它已选条目）
            let cb = rf(r.left + 10.0, r.top + 11.0, r.left + 26.0, r.top + 27.0);
            let cb_hot = eh_hot(st, H_MARCA, idx as i32 as u32);
            fill(cb, if marcado { rgb(10, 132, 255, 0.95) } else if cb_hot { tinta(escuro, 0.12) } else { tinta(escuro, 0.05) }, 4.5);
            if !marcado {
                stroke_rect(cb, tinta(escuro, 0.30), 4.5, 1.2);
            } else {
                text("✓", &f_chk, rf(cb.left, cb.top + 0.5, cb.right, cb.bottom + 1.0), rgb(255, 255, 255, 0.98));
            }
            let cor = if c.quem == "jarvis" { cor_jarvis() } else { cor_siri() };
            fill(rf(r.left + 32.0, r.top + 12.0, r.left + 35.0, r.bottom - 12.0), cor, 1.5);
            text(&comum::registro::hora_min(c.ts_ms), &f_grp, rf(r.left + 41.0, r.top + 8.0, r.left + 84.0, r.top + 24.0), tinta(escuro, 0.48));
            let mut bx2 = r.left + 85.0;
            let nome_quem = if c.quem == "jarvis" { "Jarvis" } else { "Siri" };
            let wq = text_w(&f_bg, nome_quem) + 13.0;
            badge(rf(bx2, r.top + 6.0, bx2 + wq, r.top + 22.0), cor, nome_quem, &f_bg);
            bx2 += wq + 5.0;
            if c.erro() || c.cancelada() {
                let (rot, cc) = if c.erro() { (tr_pick("失败", "Failed"), cor_erro()) } else { (tr_pick("取消", "Cancelled"), cor_cancel()) };
                let wr = text_w(&f_bg, &rot) + 13.0;
                if bx2 + wr < r.right - 8.0 {
                    badge(rf(bx2, r.top + 6.0, bx2 + wr, r.top + 22.0), cc, &rot, &f_bg);
                    bx2 += wr + 5.0;
                }
            }
            if c.eh_tarefa() {
                let rot = tr_pick("任务", "Task");
                let wr = text_w(&f_bg, &rot) + 13.0;
                if bx2 + wr < r.right - 8.0 {
                    badge(rf(bx2, r.top + 6.0, bx2 + wr, r.top + 22.0), cor_ok(), &rot, &f_bg);
                }
            }
            if c.voz() {
                text(tr_pick("语音", "voice").as_str(), &f_bg, rf(r.right - 34.0, r.top + 7.0, r.right - 8.0, r.top + 21.0), tinta(escuro, 0.42));
            }
            let f_res = fmt_wa(12.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING);
            text(&c.resumo(44), &f_res, rf(r.left + 41.0, r.top + 26.0, r.right - 10.0, r.top + 44.0), tinta(escuro, 0.86));
            let meta = format!(
                "{} · {}{} · {:.1}s",
                if c.modo.is_empty() { "-" } else { c.modo.as_str() },
                if c.modelo.is_empty() {
                    if c.provedor.is_empty() {
                        "-"
                    } else {
                        c.provedor.as_str()
                    }
                } else {
                    c.modelo.as_str()
                },
                passos_txt(c.passos.len()),
                c.dur_ms as f32 / 1000.0
            );
            text(&meta, &fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING), rf(r.left + 41.0, r.top + 45.0, r.right - 10.0, r.top + 61.0), tinta(escuro, 0.42));
            // 复选框命中区比图标稍大，放在整行命中之前，点方框优先切换多选
            st.hits.push(Hit { k: H_MARCA, a: idx as u32, b: 0, r: rf(r.left + 4.0, r.top + 4.0, r.left + 31.0, r.bottom - 4.0) });
            st.hits.push(Hit { k: H_LINHA, a: idx as u32, b: 0, r });
        }
        yy += ROW;
    }
    pop_clip();
    if st.vis.is_empty() {
        text(
            &tr_pick("还没有记录（和 Jarvis / Siri 说句话就会出现在这里）", "No records yet — talk to Jarvis or Siri"),
            &fmt_wa(12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER),
            rf(l.sb + 16.0, TOOL + 40.0, l.sb + l.list - 16.0, TOOL + 96.0),
            tinta(escuro, 0.4),
        );
    }
    fill(rf(l.sb + l.list, TOOL, l.sb + l.list + 1.0, st_h), tinta(escuro, 0.08), 0.0);

    // ---------- 详情
    let dr = rf(l.sb + l.list + 1.0, TOOL, st_w, st_h);
    if let Some(idx) = st.sel {
        paint_detalhe(dr, idx, escuro, st, &f_b);
    } else {
        text(
            &tr_pick("选择左边的一条记录查看详情", "Select a record to see the details"),
            &fmt_wa(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER),
            rf(dr.left + 30.0, dr.top + 110.0, dr.right - 30.0, dr.top + 160.0),
            tinta(escuro, 0.4),
        );
    }

    // ---------- 提示条
    if let (msg, Some(t0)) = st.aviso.clone() {
        if t0.elapsed().as_secs_f32() < 2.6 {
            let wdt = text_w(&f_b, &msg) + 30.0;
            let r = rf((st_w - wdt) / 2.0, st_h - 52.0, (st_w + wdt) / 2.0, st_h - 20.0);
            fill(r, if escuro { rgb(58, 58, 62, 0.97) } else { rgb(28, 28, 30, 0.94) }, 10.0);
            text(&msg, &f_b, rf(r.left + 15.0, r.top + 7.0, r.right - 12.0, r.bottom - 3.0), rgb(255, 255, 255, 0.95));
            invalidate();
        }
    }

    end_paint();
}

fn paint_detalhe(dr: RectF, idx: usize, escuro: bool, st: &mut St, f_b: &IDWriteTextFormat) {
    let c = st.todos[idx].clone();
    let largura = (dr.right - dr.left - 52.0).max(120.0);
    let x0 = dr.left + 24.0;

    let rot = tr_pick("复制全文", "Copy all");
    let wdt = text_w(f_b, &rot) + 22.0;
    let rb = rf(dr.right - wdt - 16.0, dr.top + 10.0, dr.right - 16.0, dr.top + 34.0);
    let hb = eh_hot(st, H_BOTAO, 9);
    fill(rb, if hb { rgb(255, 255, 255, 0.17) } else if escuro { rgb(255, 255, 255, 0.08) } else { rgb(0, 0, 0, 0.05) }, 8.0);
    text(&rot, f_b, rf(rb.left + 11.0, rb.top + 5.5, rb.right - 8.0, rb.bottom - 3.0), tinta(escuro, 0.75));
    st.hits.push(Hit { k: H_BOTAO, a: 9, b: 0, r: rb });

    // 头部（复制按钮）固定，正文从它下面开始滚动——问句必须落在裁剪区内，否则会被裁掉
    push_clip(rf(dr.left, dr.top + 42.0, dr.right, dr.bottom));
    let mut y = dr.top + 46.0 - st.scroll_d;

    let f_q = fmt_full(16.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true, None);
    let h_q = medir(&c.pedido, &f_q, largura);
    text(&c.pedido, &f_q, rf(x0, y, x0 + largura, y + h_q), tinta(escuro, 0.94));
    y += h_q + 9.0;

    let cor = if c.quem == "jarvis" { cor_jarvis() } else { cor_siri() };
    let f_bg = fmt_wa(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_meta = fmt_wa(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    let nome_quem = if c.quem == "jarvis" { "Jarvis" } else { "Siri" };
    let wq = text_w(&f_bg, nome_quem) + 14.0;
    badge(rf(x0, y, x0 + wq, y + 18.0), cor, nome_quem, &f_bg);
    let meta = format!(
        "{} · {}{} · {:.1}s{}{}",
        if c.modo.is_empty() { "-" } else { c.modo.as_str() },
        if c.provedor.is_empty() { "-" } else { c.provedor.as_str() },
        if c.modelo.is_empty() { String::new() } else { format!(" / {}", c.modelo) },
        c.dur_ms as f32 / 1000.0,
        passos_txt(c.passos.len()),
        if c.voz() { tr_pick(" · 语音", " · voice") } else { String::new() }
    );
    text(&meta, &f_meta, rf(x0 + wq + 8.0, y + 1.0, dr.right - 20.0, y + 17.0), tinta(escuro, 0.5));
    text(&comum::registro::data_hora(c.ts_ms), &f_meta, rf(x0, y + 21.0, x0 + largura, y + 35.0), tinta(escuro, 0.36));
    y += 42.0;

    if !c.resposta.trim().is_empty() {
        let f = fmt_full(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true, None);
        let h = medir(&c.resposta, &f, largura - 24.0);
        fill(rf(x0 - 6.0, y, x0 + largura + 6.0, y + h + 22.0), cartao(escuro), 10.0);
        text(&c.resposta, &f, rf(x0 + 8.0, y + 11.0, x0 + largura - 8.0, y + h + 12.0), tinta(escuro, 0.90));
        y += h + 30.0;
    }

    if !c.tarefa.trim().is_empty() {
        let f = fmt_wa(12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
        let linha = format!("{} {}", tr_pick("后台任务：", "Background task:"), c.tarefa);
        let h = medir(&linha, &f, largura - 24.0) + 20.0;
        fill(rf(x0 - 6.0, y, x0 + largura + 6.0, y + h), alfa(cor_jarvis(), 0.10), 10.0);
        text(&linha, &f, rf(x0 + 8.0, y + 9.0, x0 + largura - 8.0, y + h - 6.0), tinta(escuro, 0.86));
        y += h + 12.0;
    }

    if !c.passos.is_empty() {
        let f_sec = fmt_wa(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
        text(&tr_pick("调用链（点一步看参数与返回）", "Tool calls (click a step)"), &f_sec, rf(x0, y, x0 + largura, y + 18.0), tinta(escuro, 0.55));
        y += 22.0;
        for (i, p) in c.passos.iter().enumerate() {
            let chave = (c.id << 8) | (i as u64 & 0xff);
            let aberto = st.abertos.contains(&chave);
            y = paint_passo(x0, y, largura, p, i, aberto, escuro, st, chave);
        }
        y += 6.0;
    }

    if !c.capturas.is_empty() {
        let f_sec = fmt_wa(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
        text(&tr_pick("截图（点击用图片查看器打开）", "Screenshots (click to open)"), &f_sec, rf(x0, y, x0 + largura, y + 18.0), tinta(escuro, 0.55));
        y += 22.0;
        let f = fmt_wa(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
        for (i, p) in c.capturas.iter().enumerate() {
            let r = rf(x0 - 6.0, y, x0 + largura + 6.0, y + 26.0);
            let hot = eh_hot(st, H_CAPTURA, i as u32);
            fill(r, if hot { alfa(cor_jarvis(), 0.18) } else { cartao(escuro) }, 8.0);
            text(p, &f, rf(x0 + 8.0, y + 6.0, x0 + largura - 8.0, y + 22.0), if escuro { cor_jarvis() } else { rgb(0, 110, 200, 1.0) });
            st.hits.push(Hit { k: H_CAPTURA, a: i as u32, b: 0, r });
            y += 30.0;
        }
        y += 4.0;
    }

    let total = (y + st.scroll_d) - dr.top + 40.0;
    let visivel = dr.bottom - dr.top - 46.0;
    let max_s = (total - visivel).max(0.0);
    st.scroll_d = st.scroll_d.clamp(0.0, max_s);
    if max_s > 1.0 {
        let hgt = (visivel * visivel / total).max(30.0);
        let pos = dr.top + 46.0 + (visivel - hgt) * (st.scroll_d / max_s);
        fill(rf(dr.right - 7.0, pos, dr.right - 3.0, pos + hgt), tinta(escuro, 0.18), 2.0);
    }
    pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn paint_passo(x0: f32, y: f32, largura: f32, p: &Passo, i: usize, aberto: bool, escuro: bool, st: &mut St, chave: u64) -> f32 {
    let f_nome = fmt_wa(11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_meta = fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    let f_mono = mono(11.0, true);
    let hot = eh_hot(st, H_PASSO, i as u32);
    let cab = rf(x0 - 6.0, y, x0 + largura + 6.0, y + 26.0);
    if hot || aberto {
        fill(cab, if hot { cartao(escuro) } else { rgb(0, 0, 0, 0.028) }, 7.0);
    }
    let linha = format!(
        "{} {} · {} ms",
        if !p.ok {
            "✕"
        } else if p.saida.contains("verify=mismatch") || p.saida.contains("verify=failed") || p.saida.contains("no_visible_change") || p.saida.contains("page_changed=no") {
            "⚠"
        } else if p.saida.contains("verify=ok") || p.saida.contains("page_changed=yes") {
            "✓"
        } else {
            "●"
        },
        p.nome,
        p.dur_ms
    );
    let cor_nome = if !p.ok {
        cor_erro()
    } else if p.saida.contains("verify=mismatch") || p.saida.contains("verify=failed") || p.saida.contains("no_visible_change") || p.saida.contains("page_changed=no") {
        cor_cancel()
    } else {
        tinta(escuro, 0.82)
    };
    text(&linha, &f_nome, rf(x0 + 4.0, y + 5.0, x0 + largura - 110.0, y + 21.0), cor_nome);
    // 相对时间靠右，窄窗口也不会被裁掉
    let f_dir = fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    text(&format!("+{} ms", p.t_ms), &f_dir, rf(x0 + largura - 108.0, y + 6.0, x0 + largura - 20.0, y + 20.0), tinta(escuro, 0.38));
    text(if aberto { "▾" } else { "▸" }, &f_meta, rf(x0 + largura - 14.0, y + 5.0, x0 + largura + 4.0, y + 21.0), tinta(escuro, 0.4));
    st.hits.push(Hit { k: H_PASSO, a: i as u32, b: chave, r: cab });
    let mut yy = y + 28.0;
    if aberto {
        let args = if p.args.trim().is_empty() { "-" } else { p.args.trim() };
        let h_args = medir(args, &f_mono, largura - 24.0);
        fill(rf(x0, yy - 3.0, x0 + largura, yy + h_args + 10.0), if escuro { rgb(0, 0, 0, 0.28) } else { rgb(0, 0, 0, 0.04) }, 7.0);
        text(args, &f_mono, rf(x0 + 9.0, yy + 3.0, x0 + largura - 9.0, yy + h_args + 6.0), tinta(escuro, 0.78));
        yy += h_args + 16.0;
        let saida = if p.saida.trim().is_empty() { "-" } else { p.saida.trim() };
        let h_s = medir(saida, &f_mono, largura - 24.0);
        fill(rf(x0, yy - 3.0, x0 + largura, yy + h_s + 10.0), if escuro { rgb(0, 0, 0, 0.28) } else { rgb(0, 0, 0, 0.04) }, 7.0);
        text(saida, &f_mono, rf(x0 + 9.0, yy + 3.0, x0 + largura - 9.0, yy + h_s + 6.0), tinta(escuro, 0.66));
        yy += h_s + 16.0;
    }
    // 时间线：左边一条细线 + 圆点，复杂任务一眼看出先后
    fill(rf(x0 - 15.0, y + 13.0, x0 - 13.5, yy - 2.0), tinta(escuro, 0.12), 0.0);
    circle(pt(x0 - 14.2, y + 13.0), 3.0, if p.ok { cor_ok() } else { cor_erro() }, true, 0.0);
    yy + 2.0
}

// ---------------------------------------------------------------- 交互

fn ao_clicar(x: f32, y: f32) {
    let hit = {
        let st = a();
        st.hits.iter().find(|h| in_rect(&h.r, x, y)).copied()
    };
    let Some(h) = hit else {
        let st = a();
        st.multi.clear();
        st.ancora = None;
        invalidate();
        return;
    };
    match h.k {
        H_MARCA => {
            // 点复选框：批量选择（单选点击行仍显示详情；多选后可复制/删除/导出）
            let st = a();
            let idx = h.a as usize;
            if idx < st.todos.len() {
                let id = st.todos[idx].id;
                if !st.multi.remove(&id) {
                    st.multi.insert(id);
                }
                st.sel = Some(idx);
                st.ancora = Some(idx);
                st.scroll_d = 0.0;
            }
            invalidate();
        }
        H_LINHA => {
            let ctrl = key_down(VK_CONTROL.0);
            let shift = key_down(VK_SHIFT.0);
            let idx = h.a as usize;
            if idx >= a().todos.len() {
                return;
            }
            if shift {
                let anc = {
                    let st = a();
                    st.ancora.or(st.sel).unwrap_or(idx)
                };
                seleciona_faixa(anc, idx);
                invalidate();
                return;
            }
            let st = a();
            if ctrl {
                let id = st.todos[idx].id;
                if !st.multi.remove(&id) {
                    st.multi.insert(id);
                }
                st.sel = Some(idx);
                st.ancora = Some(idx);
            } else {
                st.multi.clear();
                st.sel = Some(idx);
                st.ancora = Some(idx);
                st.scroll_d = 0.0;
            }
            invalidate();
        }
        H_QUEM => {
            a().quem = h.a as u8;
            refaz();
            invalidate();
        }
        H_MODO => {
            a().modo = h.a as u8;
            refaz();
            invalidate();
        }
        H_STATUS => {
            a().status = h.a as u8;
            refaz();
            invalidate();
        }
        H_DIAS => {
            a().dias = h.a as u8;
            refaz();
            invalidate();
        }
        H_PROV | H_MODELO => {
            let st = a();
            let lista = if h.k == H_PROV { st.provedores.clone() } else { st.modelos.clone() };
            let v = if h.a == 0 {
                String::new()
            } else {
                lista.get(h.a as usize - 1).map(|(n, _)| n.clone()).unwrap_or_default()
            };
            if h.k == H_PROV {
                st.prov = v;
            } else {
                st.modelo = v;
            }
            st.scroll_l = 0.0;
            refaz();
            invalidate();
        }
        H_BUSCAR => {
            let atual = a().busca.clone();
            field_open(h.r, &atual, 12.5, false, |t: String, k: i32| {
                let st = a();
                st.busca = if k == VK_ESCAPE.0 as i32 { String::new() } else { t };
                refaz();
                invalidate();
            });
        }
        H_BOTAO => match h.a {
            0 => recarrega(),
            1 => exporta(),
            2 => apaga_selecionados(),
            3 => limpa_tudo(),
            9 => {
                // 单选复制这一条；多选就把选中的都拼起来（按列表顺序，新→旧）
                let (txt, n) = {
                    let st = a();
                    let alvos: Vec<usize> = if st.multi.is_empty() {
                        st.sel.map(|i| vec![i]).unwrap_or_default()
                    } else {
                        st.vis.iter().copied().filter(|i| st.multi.contains(&st.todos[*i].id)).collect()
                    };
                    let mut s = String::new();
                    for i in alvos.iter() {
                        let c = &st.todos[*i];
                        s += &format!(
                            "{} · {} · {} / {}\n\n{}：{}\n\n{}：{}\n\n",
                            comum::registro::data_hora(c.ts_ms),
                            if c.quem == "jarvis" { "Jarvis" } else { "Siri" },
                            c.provedor,
                            c.modelo,
                            tr_pick("你", "You"),
                            c.pedido,
                            tr_pick("回复", "Reply"),
                            c.resposta
                        );
                        if alvos.len() > 1 && i != alvos.last().unwrap() {
                            s += "---\n\n";
                        }
                    }
                    (s, alvos.len())
                };
                if n > 0 {
                    let _ = clipboard_set_text(app2d::wnd(), &txt);
                    aviso(&tr_pick(&format!("已复制 {n} 条到剪贴板"), &format!("Copied {n} record(s)")));
                }
            }
            _ => {}
        },
        H_PASSO => {
            let chave = h.b;
            let st = a();
            if !st.abertos.remove(&chave) {
                st.abertos.insert(chave);
            }
            invalidate();
        }
        H_CAPTURA => {
            let alvo = {
                let st = a();
                let Some(idx) = st.sel else { return };
                st.todos[idx].capturas.get(h.a as usize).cloned()
            };
            if let Some(p) = alvo {
                let _ = shell_open(&p, None);
            }
        }
        _ => {}
    }
}

fn tamanho_inicial() -> (i32, i32) {
    // 只是“想要的逻辑尺寸”；每帧布局按客户区/当前 DPI 重新计算（见 paint），
    // 所以在 150% / 200% 的屏幕上比例也是对的。
    (1160, 740)
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let k = sc();
        match m {
            WM_PAINT => return wm_paint(h, paint),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                on_size(l);
            }
            WM_DPICHANGED => on_dpi(w_, l),
            WM_SETTINGCHANGE => {
                update_family();
                invalidate();
            }
            WM_CTLCOLOREDIT => return field_colors(HDC(w_.0 as *mut _), if dark() { colorref(30, 30, 30) } else { colorref(255, 255, 255) }),
            // WM_APP + 77: o campo de busca perdeu o foco (commit + fecha)
            32_845 => {
                let fh = app2d::s().field.h;
                if !fh.0.is_null() && GetFocus() != fh {
                    field_close();
                }
                return LRESULT(0);
            }
            // 搜索框边打边筛（EN_CHANGE 从子 EDIT 冒上来）
            WM_COMMAND => {
                let fh = app2d::s().field.h;
                if !fh.0.is_null() && l.0 == fh.0 as isize && hiword(w_.0 as usize) == 0x0300 {
                    let mut buf = [0u16; 512];
                    let n = GetWindowTextW(fh, &mut buf).max(0) as usize;
                    let t = String::from_utf16_lossy(&buf[..n]);
                    let st = a();
                    if st.busca != t {
                        st.busca = t;
                        refaz();
                        invalidate();
                    }
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (x, y) = (get_x_lparam(l) as f32 / k, get_y_lparam(l) as f32 / k);
                let t = {
                    let st = a();
                    st.hits.iter().find(|hit| in_rect(&hit.r, x, y)).map(|hit| hit.k as i32 * 10_000 + hit.a as i32).unwrap_or(0)
                };
                if t != a().hot {
                    a().hot = t;
                    invalidate();
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = (get_x_lparam(l) as f32 / k, get_y_lparam(l) as f32 / k);
                ao_clicar(x, y);
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(h, &mut p);
                let mx = p.x as f32 / k;
                let d = wheel_delta(w_);
                let st = a();
                let l2 = lay(st.w, st.h);
                if mx < l2.sb {
                    st.scroll_s = (st.scroll_s - d * 0.9).max(0.0);
                } else if mx <= l2.sb + l2.list {
                    st.scroll_l = (st.scroll_l - d * 0.9).max(0.0);
                    let total = altura_lista(st);
                    st.scroll_l = st.scroll_l.clamp(0.0, (total - (st.h - TOOL - 8.0)).max(0.0));
                } else {
                    st.scroll_d = (st.scroll_d - d * 0.9).max(0.0);
                }
                invalidate();
            }
            WM_TIMER => {
                // 最小化时不用跟着文件变化重排
                if !IsIconic(h).as_bool() {
                    recarrega_auto();
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let vk = w_.0 as u16;
                if vk == VK_DELETE.0 || vk == VK_BACK.0 {
                    apaga_selecionados();
                } else if vk == VK_UP.0 {
                    passo_selecao(-1);
                } else if vk == VK_DOWN.0 {
                    passo_selecao(1);
                } else if vk == VK_ESCAPE.0 {
                    let st = a();
                    st.multi.clear();
                    st.ancora = None;
                    invalidate();
                } else if vk == VK_F5.0 {
                    recarrega();
                } else if vk == b'A' as u16 && key_down(VK_CONTROL.0) {
                    let st = a();
                    st.multi.clear();
                    for i in st.vis.clone() {
                        st.multi.insert(st.todos[i].id);
                    }
                    if let Some(i) = st.vis.first() {
                        st.ancora = Some(*i);
                    }
                    invalidate();
                }
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w_, l),
        }
        LRESULT(0)
    }
}

fn main() {
    if !app2d::init() {
        std::process::exit(1);
    }
    *A.get() = Some(St::default());
    recarrega();
    let (w0, h0) = tamanho_inicial();
    {
        let st = a();
        st.w = w0 as f32;
        st.h = h0 as f32;
    }
    let Some(h) = create_main("NovaRegistroJanela", &tr_pick("记录", "Records"), proc_, w0, h0) else { std::process::exit(1) };
    unsafe {
        // 每 1.5 秒看一次文件：Jarvis / Siri 那边刚说完话，这里就能看到新记录
        let _ = SetTimer(h, 1, 1500, None);
    }
    show(h, SW_SHOWNORMAL);
    std::process::exit(app2d::run());
}
