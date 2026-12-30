//! 屏幕标注/教学浮层（SayHand annotate 思路）：在屏幕上画圈、框、箭头、下划线、文字标签，点击穿透、不抢焦点。
//! 风格向 Nova 的玻璃质感看齐：可配置主题/颜色/背景/字体/字号/线宽/圆角/填充/透明度/位置/显示时长；
//! 每次 mark 调用也可以临时覆盖任意样式（只对本次标注生效，不写入设置）。
//! 工具调用：mark(annotate/draw) 添加标注并显示；clear_marks 清空。

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ui;

const TIMER_EXPIRA: usize = 0x5A17;
const MAX_MARCAS: usize = 60;
const DURACAO_PADRAO_MS: u64 = 25_000;
const PONTEIRO_PADRAO_MS: u64 = 2_500;

fn agora_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rgb {
    r: f32,
    g: f32,
    b: f32,
}
impl Rgb {
    fn cor(self, a: f32) -> Cor {
        col(self.r.clamp(0.0, 1.0), self.g.clamp(0.0, 1.0), self.b.clamp(0.0, 1.0), a.clamp(0.0, 1.0))
    }
}

#[derive(Clone, Debug)]
struct Estilo {
    tema: String,
    cor: Rgb,
    cor2: Rgb,
    fundo: Rgb,
    texto_cor: Rgb,
    fonte: String,
    fonte_tam: f32,
    escala: f32,
    espessura: f32,
    raio: f32,
    preenchimento: f32,
    opacidade: f32,
    fundo_opacidade: f32,
    sombra: bool,
    forma: String,
    posicao: String,
    duracao_ms: u64,
    margem: f32,
    ponteiro_cor: Rgb,
    ponteiro_tam: f32,
    ponteiro_ms: u64,
}
impl Default for Estilo {
    fn default() -> Self {
        Estilo {
            tema: "nova".into(),
            cor: Rgb { r: 0.04, g: 0.52, b: 1.0 },
            cor2: Rgb { r: 0.39, g: 0.82, b: 1.0 },
            fundo: Rgb { r: 0.11, g: 0.11, b: 0.12 },
            texto_cor: Rgb { r: 1.0, g: 1.0, b: 1.0 },
            fonte: String::new(),
            fonte_tam: 18.0,
            escala: 1.0,
            espessura: 3.5,
            raio: 14.0,
            preenchimento: 0.22,
            opacidade: 1.0,
            fundo_opacidade: 0.88,
            sombra: true,
            forma: "vidro".into(),
            posicao: "center".into(),
            duracao_ms: DURACAO_PADRAO_MS,
            margem: 10.0,
            ponteiro_cor: Rgb { r: 0.39, g: 0.82, b: 1.0 },
            ponteiro_tam: 18.0,
            ponteiro_ms: PONTEIRO_PADRAO_MS,
        }
    }
}

fn parse_cor(s: &str, def: Rgb) -> Rgb {
    let t = s.trim().trim_start_matches('#').trim();
    if t.len() == 6 || t.len() == 8 {
        if let (Ok(r), Ok(g), Ok(b)) = (u8::from_str_radix(&t[0..2], 16), u8::from_str_radix(&t[2..4], 16), u8::from_str_radix(&t[4..6], 16)) {
            return Rgb { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0 };
        }
    }
    match t.to_lowercase().as_str() {
        "azul" | "blue" => Rgb { r: 0.04, g: 0.52, b: 1.0 },
        "ciano" | "cyan" | "jarvis" => Rgb { r: 0.39, g: 0.82, b: 1.0 },
        "roxo" | "purple" | "siri" => Rgb { r: 0.75, g: 0.35, b: 0.95 },
        "rosa" | "pink" => Rgb { r: 1.0, g: 0.22, b: 0.37 },
        "vermelho" | "red" => Rgb { r: 1.0, g: 0.27, b: 0.23 },
        "laranja" | "orange" | "sunset" => Rgb { r: 1.0, g: 0.62, b: 0.04 },
        "amarelo" | "yellow" => Rgb { r: 1.0, g: 0.84, b: 0.04 },
        "verde" | "green" | "emerald" => Rgb { r: 0.19, g: 0.82, b: 0.35 },
        "branco" | "white" => Rgb { r: 1.0, g: 1.0, b: 1.0 },
        "preto" | "black" => Rgb { r: 0.0, g: 0.0, b: 0.0 },
        _ => def,
    }
}

fn tema_cores(tema: &str) -> (Rgb, Rgb, Rgb, Rgb) {
    match tema.trim().to_lowercase().as_str() {
        "siri" | "roxo" | "purple" => (
            Rgb { r: 0.75, g: 0.35, b: 0.95 },
            Rgb { r: 1.0, g: 0.22, b: 0.37 },
            Rgb { r: 0.11, g: 0.10, b: 0.14 },
            Rgb { r: 1.0, g: 1.0, b: 1.0 },
        ),
        "jarvis" | "ciano" | "cyan" => (
            Rgb { r: 0.39, g: 0.82, b: 1.0 },
            Rgb { r: 0.04, g: 0.52, b: 1.0 },
            Rgb { r: 0.06, g: 0.11, b: 0.17 },
            Rgb { r: 1.0, g: 1.0, b: 1.0 },
        ),
        "sunset" | "laranja" | "orange" => (
            Rgb { r: 1.0, g: 0.62, b: 0.04 },
            Rgb { r: 1.0, g: 0.22, b: 0.37 },
            Rgb { r: 0.15, g: 0.09, b: 0.06 },
            Rgb { r: 1.0, g: 1.0, b: 1.0 },
        ),
        "emerald" | "verde" | "green" => (
            Rgb { r: 0.19, g: 0.82, b: 0.35 },
            Rgb { r: 0.39, g: 0.82, b: 1.0 },
            Rgb { r: 0.05, g: 0.12, b: 0.09 },
            Rgb { r: 1.0, g: 1.0, b: 1.0 },
        ),
        "mono" | "monocromatico" | "gray" => (
            Rgb { r: 1.0, g: 1.0, b: 1.0 },
            Rgb { r: 0.78, g: 0.78, b: 0.80 },
            Rgb { r: 0.07, g: 0.07, b: 0.08 },
            Rgb { r: 1.0, g: 1.0, b: 1.0 },
        ),
        _ => (
            Rgb { r: 0.04, g: 0.52, b: 1.0 },
            Rgb { r: 0.39, g: 0.82, b: 1.0 },
            Rgb { r: 0.11, g: 0.11, b: 0.12 },
            Rgb { r: 1.0, g: 1.0, b: 1.0 },
        ),
    }
}

fn cfg_f32(k: &str, def: f32, min: f32, max: f32) -> f32 {
    crate::shell::setting(k, "").trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(min, max)).unwrap_or(def)
}

impl Estilo {
    fn de_settings() -> Self {
        let mut e = Estilo::default();
        e.tema = crate::shell::setting("anot_tema", "nova").trim().to_lowercase();
        if e.tema.is_empty() {
            e.tema = "nova".into();
        }
        let (c1, c2, bg, tx) = tema_cores(&e.tema);
        e.cor = c1;
        e.cor2 = c2;
        e.fundo = bg;
        e.texto_cor = tx;
        let cor = crate::shell::setting("anot_cor", "");
        if !cor.trim().is_empty() {
            e.cor = parse_cor(&cor, c1);
        }
        let cor2 = crate::shell::setting("anot_cor2", "");
        if !cor2.trim().is_empty() {
            e.cor2 = parse_cor(&cor2, c2);
        }
        let fundo = crate::shell::setting("anot_fundo", "");
        if !fundo.trim().is_empty() {
            e.fundo = parse_cor(&fundo, bg);
        }
        let tc = crate::shell::setting("anot_texto_cor", "");
        if !tc.trim().is_empty() {
            e.texto_cor = parse_cor(&tc, tx);
        }
        e.fonte = crate::shell::setting("anot_fonte", "").trim().to_string();
        e.fonte_tam = cfg_f32("anot_fonte_tamanho", 18.0, 9.0, 96.0);
        e.escala = (cfg_f32("anot_escala", 100.0, 40.0, 240.0) / 100.0).clamp(0.4, 2.4);
        e.espessura = cfg_f32("anot_espessura", 3.5, 1.0, 14.0);
        e.raio = cfg_f32("anot_raio", 14.0, 0.0, 48.0);
        e.preenchimento = (cfg_f32("anot_preenchimento", 22.0, 0.0, 100.0) / 100.0).clamp(0.0, 1.0);
        e.opacidade = (cfg_f32("anot_opacidade", 100.0, 20.0, 100.0) / 100.0).clamp(0.2, 1.0);
        e.fundo_opacidade = (cfg_f32("anot_fundo_opacidade", 88.0, 0.0, 100.0) / 100.0).clamp(0.0, 1.0);
        e.sombra = crate::shell::setting("anot_sombra", "1") != "0";
        e.forma = crate::shell::setting("anot_estilo_forma", "vidro").trim().to_lowercase();
        if e.forma.is_empty() {
            e.forma = "vidro".into();
        }
        e.posicao = crate::shell::setting("anot_posicao", "center").trim().to_lowercase();
        if e.posicao.is_empty() {
            e.posicao = "center".into();
        }
        let dur = cfg_f32("anot_duracao", 25.0, 0.0, 300.0);
        e.duracao_ms = if dur <= 0.0 { 0 } else { (dur as u64).saturating_mul(1000) };
        e.margem = cfg_f32("anot_margem", 10.0, 0.0, 80.0);
        let pc = crate::shell::setting("anot_ponteiro_cor", "");
        e.ponteiro_cor = if pc.trim().is_empty() { e.cor2 } else { parse_cor(&pc, e.cor2) };
        e.ponteiro_tam = cfg_f32("anot_ponteiro_tamanho", 18.0, 8.0, 40.0);
        let pd = cfg_f32("anot_ponteiro_duracao", 2.5, 0.5, 10.0);
        e.ponteiro_ms = (pd * 1000.0) as u64;
        e
    }

    fn aplicar(&mut self, v: &serde_json::Value) {
        if !v.is_object() {
            return;
        }
        if let Some(s) = v.get("tema").or_else(|| v.get("theme")).or_else(|| v.get("estilo")).and_then(|x| x.as_str()) {
            let s = s.trim().to_lowercase();
            if matches!(s.as_str(), "nova" | "siri" | "jarvis" | "sunset" | "emerald" | "mono") {
                self.tema = s.clone();
                let (c1, c2, bg, tx) = tema_cores(&s);
                self.cor = c1;
                self.cor2 = c2;
                self.fundo = bg;
                self.texto_cor = tx;
            }
        }
        if let Some(s) = v.get("cor").or_else(|| v.get("color")).or_else(|| v.get("accent")).or_else(|| v.get("stroke_color")).and_then(|x| x.as_str()) {
            self.cor = parse_cor(s, self.cor);
        }
        if let Some(s) = v.get("cor2").or_else(|| v.get("color2")).or_else(|| v.get("accent2")).and_then(|x| x.as_str()) {
            self.cor2 = parse_cor(s, self.cor2);
        }
        if let Some(s) = v
            .get("fundo")
            .or_else(|| v.get("background"))
            .or_else(|| v.get("bg"))
            .or_else(|| v.get("label_background"))
            .or_else(|| v.get("label_bg"))
            .and_then(|x| x.as_str())
        {
            self.fundo = parse_cor(s, self.fundo);
        }
        if let Some(s) = v
            .get("texto_cor")
            .or_else(|| v.get("text_color"))
            .or_else(|| v.get("font_color"))
            .or_else(|| v.get("cor_texto"))
            .or_else(|| v.get("foreground"))
            .and_then(|x| x.as_str())
        {
            self.texto_cor = parse_cor(s, self.texto_cor);
        }
        if let Some(s) = v.get("fonte").or_else(|| v.get("font")).or_else(|| v.get("font_family")).and_then(|x| x.as_str()) {
            let s = s.trim();
            if !s.is_empty() {
                self.fonte = s.to_string();
            }
        }
        if let Some(x) = num_campo(v, &["fonte_tamanho", "font_size", "fontSize", "tamanho_fonte", "font_pt"]) {
            self.fonte_tam = x.clamp(9.0, 96.0);
        }
        if let Some(x) = num_campo(v, &["escala", "scale", "tamanho", "size"]) {
            // <= 5 当作倍数（1.2），否则当作百分比（120）
            self.escala = if x <= 5.0 { x.clamp(0.4, 2.4) } else { (x / 100.0).clamp(0.4, 2.4) };
        }
        if let Some(x) = num_campo(v, &["espessura", "line_width", "stroke", "stroke_width", "thickness"]) {
            self.espessura = x.clamp(0.8, 16.0);
        }
        if let Some(x) = num_campo(v, &["raio", "corner_radius", "roundness", "border_radius"]) {
            self.raio = x.clamp(0.0, 60.0);
        }
        if let Some(x) = num_campo(v, &["preenchimento", "fill", "fill_opacity", "fill_alpha"]) {
            self.preenchimento = pct(x);
        }
        if let Some(x) = num_campo(v, &["opacidade", "opacity", "alpha"]) {
            self.opacidade = pct(x).clamp(0.2, 1.0);
        }
        if let Some(x) = num_campo(v, &["fundo_opacidade", "background_opacity", "bg_opacity"]) {
            self.fundo_opacidade = pct(x);
        }
        if let Some(x) = num_campo(v, &["margem", "padding", "target_padding", "margin"]) {
            self.margem = x.clamp(0.0, 120.0);
        }
        if let Some(x) = bool_campo(v, &["sombra", "shadow"]) {
            self.sombra = x;
        }
        if let Some(s) = v
            .get("forma")
            .or_else(|| v.get("shape_style"))
            .or_else(|| v.get("estilo_forma"))
            .or_else(|| v.get("visual_style"))
            .or_else(|| v.get("look"))
            .and_then(|x| x.as_str())
        {
            let s = s.trim().to_lowercase();
            if matches!(s.as_str(), "vidro" | "glass" | "neon" | "solido" | "solid" | "contorno" | "outline" | "minimal" | "minimo") {
                self.forma = match s.as_str() {
                    "glass" => "vidro".into(),
                    "solid" => "solido".into(),
                    "outline" => "contorno".into(),
                    "minimo" => "minimal".into(),
                    _ => s,
                };
            }
        }
        if let Some(s) = v.get("posicao").or_else(|| v.get("position")).or_else(|| v.get("anchor")).or_else(|| v.get("placement")).and_then(|x| x.as_str()) {
            self.posicao = s.trim().to_lowercase().replace('-', "_").replace(' ', "_");
        }
        if let Some(x) = num_campo(v, &["duracao", "duration", "display_time", "show_time", "segundos", "seconds", "timeout"]) {
            let x = x.max(0.0);
            // 数字很小按秒，特别大的按毫秒；duration_ms 单独处理
            let ms = if x > 600.0 { x as u64 } else { (x * 1000.0) as u64 };
            self.duracao_ms = if ms == 0 { 0 } else { ms.clamp(500, 300_000) };
        }
        if let Some(x) = num_campo(v, &["duration_ms", "duracao_ms", "timeout_ms"]) {
            self.duracao_ms = if x <= 0.0 { 0 } else { (x as u64).clamp(500, 300_000) };
        }
        if let Some(s) = v.get("ponteiro_cor").or_else(|| v.get("pointer_color")).and_then(|x| x.as_str()) {
            self.ponteiro_cor = parse_cor(s, self.ponteiro_cor);
        }
        if let Some(x) = num_campo(v, &["ponteiro_tamanho", "pointer_size"]) {
            self.ponteiro_tam = x.clamp(8.0, 40.0);
        }
        if let Some(inner) = v.get("style").or_else(|| v.get("estilo_visual")).or_else(|| v.get("options")).or_else(|| v.get("overrides")) {
            if inner.is_object() {
                self.aplicar(inner);
            }
        }
    }
}

fn pct(x: f32) -> f32 {
    if x <= 1.0 && x >= 0.0 {
        x
    } else {
        (x / 100.0).clamp(0.0, 1.0)
    }
}

fn num_campo(v: &serde_json::Value, chaves: &[&str]) -> Option<f32> {
    chaves.iter().find_map(|k| v.get(*k).and_then(|x| {
        x.as_f64()
            .map(|n| n as f32)
            .or_else(|| x.as_str().and_then(|s| s.trim().trim_end_matches('%').parse::<f32>().ok()))
            .filter(|n| n.is_finite())
    }))
}

fn bool_campo(v: &serde_json::Value, chaves: &[&str]) -> Option<bool> {
    chaves.iter().find_map(|k| v.get(*k).and_then(|x| {
        x.as_bool().or_else(|| {
            x.as_str().map(|s| matches!(s.trim().to_lowercase().as_str(), "1" | "true" | "sim" | "yes" | "on"))
        })
    }))
}

fn num_any(v: &serde_json::Value, chaves: &[&str]) -> Option<f32> {
    chaves.iter().find_map(|k| v.get(*k).and_then(|x| x.as_f64()).map(|x| x as f32).filter(|x| x.is_finite()))
}

fn texto_campo(v: &serde_json::Value, chaves: &[&str]) -> String {
    chaves
        .iter()
        .find_map(|k| v.get(*k).and_then(|x| x.as_str()))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[derive(Clone, Debug)]
struct Marca {
    tipo: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    to_x: f32,
    to_y: f32,
    texto: String,
    rotulo: String,
    ancora: String,
    centro: bool,
    estilo: Estilo,
    expira_em: u64,
    grade: Option<Grade>,
}

/// 坐标系/网格标注：原点在 (ox,oy)，向右为 +X、向下为 +Y，每隔 step 像素一条线，major 间隔显示坐标标签
#[derive(Clone, Debug)]
struct Grade {
    ox: f32,
    oy: f32,
    step: f32,
    major: f32,
    rotulos: bool,
    linhas: bool,
    pedido: f32,
}

#[derive(Clone, Copy, Debug)]
struct Ponteiro {
    x: i32,
    y: i32,
    de_x: i32,
    de_y: i32,
    inicio_em: u64,
    expira_em: u64,
    /// 点击类动作：显示更强的涟漪与十字刻度
    forte: bool,
}

fn ponteiro() -> &'static Mutex<Option<Ponteiro>> {
    static P: OnceLock<Mutex<Option<Ponteiro>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(None))
}

/// 自绘私有指针（SayHand pointer 思路）：不移动/不隐藏系统指针，只在目标位置画醒目的环（样式可设置）
pub(crate) fn mostrar_ponteiro(x: i32, y: i32) {
    mostrar_ponteiro_ex(x, y, false);
}
/// 点击类动作专用：更强的高亮与十字刻度，让“点哪儿”一目了然
pub(crate) fn mostrar_ponteiro_clique(x: i32, y: i32) {
    mostrar_ponteiro_ex(x, y, true);
}
fn mostrar_ponteiro_ex(x: i32, y: i32, forte: bool) {
    let e = Estilo::de_settings();
    let agora = agora_ms();
    {
        let mut g = trava_ponteiro();
        let antigo = g.filter(|p| p.expira_em > agora && (p.x - x).abs() + (p.y - y).abs() > 8).map(|p| (p.x, p.y));
        *g = Some(Ponteiro {
            x,
            y,
            de_x: antigo.map(|p| p.0).unwrap_or(x),
            de_y: antigo.map(|p| p.1).unwrap_or(y),
            inicio_em: agora,
            expira_em: agora.saturating_add(e.ponteiro_ms),
            forte,
        });
    }
    crate::shell::na_interface(Box::new(redesenha));
}

/// 20 秒逐区域回放（SayHand 演示张力）：把最近屏幕变化区域按时间顺序做成动画，区域逐个高亮 + 说明气泡 + 顶部进度条。
#[derive(Clone, Debug)]
struct QuadroReplay {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    texto: String,
    inicio: u64,
}
#[derive(Clone, Debug)]
struct Replay {
    quadros: Vec<QuadroReplay>,
    inicio_em: u64,
    duracao_ms: u64,
}

fn replay() -> &'static Mutex<Option<Replay>> {
    static R: OnceLock<Mutex<Option<Replay>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}
fn trava_replay() -> std::sync::MutexGuard<'static, Option<Replay>> {
    replay().lock().unwrap_or_else(|e| e.into_inner())
}

/// 计算每个回放区域在时间轴上的起点（毫秒）：均匀铺开、每段至少 380ms，整段不超过 max(dur, 总步长+尾段)
fn passos_replay(n: usize, duracao_ms: u64) -> (Vec<u64>, u64) {
    if n == 0 {
        return (Vec::new(), duracao_ms);
    }
    let base = duracao_ms.clamp(1500, 60_000);
    let passo = ((base as f64 * 0.78) / n as f64).max(380.0).min(8_000.0) as u64;
    let inicios: Vec<u64> = (0..n).map(|i| i as u64 * passo).collect();
    let dur_final = base.max(passo * n as u64 + passo.min(2_200));
    (inicios, dur_final)
}

/// 开始逐区域可视化回放：itens = [(x,y,w,h,说明)]，按顺序播放，时长默认 20 秒
pub(crate) fn iniciar_replay(itens: Vec<(i32, i32, i32, i32, String)>, duracao_ms: u64) -> bool {
    let validos: Vec<_> = itens.into_iter().filter(|(_, _, w, h, _)| *w > 0 && *h > 0).take(24).collect();
    if validos.is_empty() {
        return false;
    }
    let (inicios, dur_final) = passos_replay(validos.len(), duracao_ms);
    let quadros = validos
        .into_iter()
        .zip(inicios)
        .map(|((x, y, w, h, texto), inicio)| QuadroReplay { x, y, w, h, texto, inicio })
        .collect();
    *trava_replay() = Some(Replay { quadros, inicio_em: agora_ms(), duracao_ms: dur_final });
    crate::shell::na_interface(Box::new(redesenha));
    true
}
pub(crate) fn parar_replay() {
    *trava_replay() = None;
    crate::shell::na_interface(Box::new(redesenha));
}

/// 滚动页面时让已有标注跟着内容移动（近似 SayHand track）
pub(crate) fn rolar_marcas(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return;
    }
    let mut mudou = false;
    {
        let mut g = trava_marcas();
        if !g.is_empty() {
            for m in g.iter_mut() {
                m.x += dx;
                m.y += dy;
                m.to_x += dx;
                m.to_y += dy;
            }
            mudou = true;
        }
    }
    if mudou {
        crate::shell::na_interface(Box::new(redesenha));
    }
}

/// 屏幕上现在有没有还没过期的标注（滚轮跟随的鼠标钩子只在有标注时开着，平时零开销）
pub(crate) fn tem_marcas() -> bool {
    let agora = agora_ms();
    trava_marcas().iter().any(|m| m.expira_em == u64::MAX || m.expira_em > agora)
}

fn marcas() -> &'static Mutex<Vec<Marca>> {
    static M: OnceLock<Mutex<Vec<Marca>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(Vec::new()))
}

/// 锁只在绘制/添加时短暂持有；万一某次绘制 panic 毒化了锁，也必须继续工作（否则标注会永久消失）
fn trava_marcas() -> std::sync::MutexGuard<'static, Vec<Marca>> {
    marcas().lock().unwrap_or_else(|e| e.into_inner())
}
fn trava_ponteiro() -> std::sync::MutexGuard<'static, Option<Ponteiro>> {
    ponteiro().lock().unwrap_or_else(|e| e.into_inner())
}

fn janela() -> &'static AtomicIsize {
    static H: OnceLock<AtomicIsize> = OnceLock::new();
    H.get_or_init(|| AtomicIsize::new(0))
}
static SUSPENSO: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if m == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    DefWindowProcW(h, m, w_, l)
}

unsafe extern "system" fn expirou(_: HWND, _: u32, _: usize, _: u32) {
    redesenha();
}

fn curva_corner(v: &serde_json::Value) -> Option<(f32, f32)> {
    // 支持 x,y,w,h 或 cx,cy + w,h
    let cx = num_any(v, &["cx", "center_x", "centerX"]);
    let cy = num_any(v, &["cy", "center_y", "centerY"]);
    let w = num_any(v, &["w", "width"]);
    let h = num_any(v, &["h", "height"]);
    if let (Some(cx), Some(cy), Some(w), Some(h)) = (cx, cy, w, h) {
        Some((cx - w / 2.0, cy - h / 2.0))
    } else {
        let x = num_any(v, &["x"]);
        let y = num_any(v, &["y"]);
        if let (Some(x), Some(y)) = (x, y) {
            Some((x, y))
        } else {
            None
        }
    }
}

fn parse_marca(v: &serde_json::Value, base: &Estilo) -> std::result::Result<Marca, String> {
    let mut estilo = base.clone();
    estilo.aplicar(v);
    let tipo = {
        let t = texto_campo(v, &["type", "tipo", "shape"]).to_lowercase();
        if t.is_empty() { "circle".into() } else { t }
    };
    let mut texto = texto_campo(v, &["text", "texto", "content"]);
    if texto.is_empty() {
        texto = texto_campo(v, &["label", "rotulo"]);
    }
    texto = texto.chars().take(600).collect();
    let rotulo = texto_campo(v, &["label", "rotulo", "caption"]);
    let target_field = Some(texto_campo(v, &["target", "alvo", "query", "element", "section", "paragraph"]))
        .filter(|s| !s.is_empty());
    let to_x = num_any(v, &["to_x", "toX", "x2", "end_x", "endX"]);
    let to_y = num_any(v, &["to_y", "toY", "y2", "end_y", "endY"]);
    let x = num_any(v, &["x"]);
    let y = num_any(v, &["y"]);
    let mut w = num_any(v, &["w", "width"]);
    let mut h = num_any(v, &["h", "height"]);
    let mut mx: f32;
    let mut my: f32;
    if let Some(r) = num_any(v, &["r", "radius"]) {
        mx = x.unwrap_or(0.0) - r;
        my = y.unwrap_or(0.0) - r;
        w = Some(2.0 * r);
        h = Some(2.0 * r);
    } else if let Some((px, py)) = curva_corner(v) {
        mx = px;
        my = py;
    } else {
        mx = x.unwrap_or(0.0);
        my = y.unwrap_or(0.0);
    }
    let mut mw = w.unwrap_or(0.0).clamp(0.0, 20000.0);
    let mut mh = h.unwrap_or(0.0).clamp(0.0, 20000.0);
    let e_caixa = matches!(tipo.as_str(), "circle" | "ellipse" | "oval" | "rect" | "box" | "highlight" | "underline" | "spotlight" | "focus");
    let e_linha = matches!(tipo.as_str(), "arrow" | "line");
    let e_texto = matches!(tipo.as_str(), "text" | "label" | "badge" | "pill" | "bubble");
    let e_grade = matches!(tipo.as_str(), "grid" | "axes" | "eixos" | "coordinate_grid" | "coordinates" | "coordenadas" | "grade" | "坐标" | "坐标系");

    // 坐标系 / 网格：用户说“以左上角为原点，向右 X 轴、向下 Y 轴，按像素画网格”
    let mut grade: Option<Grade> = None;
    if e_grade {
        let (vx, vy, vw, vh) = tela_virtual();
        let reg = v.get("region").or_else(|| v.get("area")).and_then(|r| r.as_array()).filter(|a| a.len() == 4);
        let (rx, ry, rw, rh) = if let Some(a) = reg {
            (
                a[0].as_f64().unwrap_or(vx as f64) as f32,
                a[1].as_f64().unwrap_or(vy as f64) as f32,
                (a[2].as_f64().unwrap_or(vw as f64) as f32).max(1.0),
                (a[3].as_f64().unwrap_or(vh as f64) as f32).max(1.0),
            )
        } else if let (Some(xx), Some(yy), Some(ww), Some(hh)) = (x, y, w, h) {
            if ww > 1.0 && hh > 1.0 {
                (xx, yy, ww, hh)
            } else {
                (vx as f32, vy as f32, vw as f32, vh as f32)
            }
        } else {
            (vx as f32, vy as f32, vw as f32, vh as f32)
        };
        let pedido = num_campo(v, &["step", "passo", "spacing", "interval", "grid_size"]).unwrap_or(100.0).max(1.0);
        let mut step = pedido;
        // 整屏 1 像素网格会有数百万条线，任何 GPU/浮点绘制都画不出来；超过上限时自动放大步长并如实告知
        let max_linhas = 360.0f32;
        if (rw + rh) / step > max_linhas {
            step = ((rw + rh) / max_linhas).ceil().max(step);
        }
        let mut major = num_campo(v, &["major", "major_step", "label_every", "rotulo_cada"]).unwrap_or(step * 5.0).max(step);
        // 标签之间至少留约 64 像素（按标注缩放），避免数字糊成一片
        let min_label = (64.0 * estilo.escala).max(step);
        if major < min_label {
            major = ((min_label / step).ceil() * step).max(step);
        }
        let ox = num_any(v, &["origin_x", "ox", "x0"]).unwrap_or(rx);
        let oy = num_any(v, &["origin_y", "oy", "y0"]).unwrap_or(ry);
        let rotulos = bool_campo(v, &["labels", "rotulos", "label", "show_labels"]).unwrap_or(true);
        let linhas = !matches!(tipo.as_str(), "axes" | "eixos");
        grade = Some(Grade { ox, oy, step, major, rotulos, linhas, pedido });
        mx = rx;
        my = ry;
        mw = rw;
        mh = rh;
    }

    // Set-of-Mark：模型用 target_id=N 指向 see/zoom 图上编号框 #N，直接取整屏真实框（比估坐标准）
    let mut resolvido = false;
    if let Some(s) = crate::drive::som_de_args(v, &["target_id", "element_id", "som_id"]) {
        mx = s.x as f32;
        my = s.y as f32;
        mw = s.w as f32;
        mh = s.h as f32;
        resolvido = true;
    }

    // 语义定位：模型把目标名放在 target（或旧格式的 text）里时，在真实屏幕上找，绝不直接相信模型猜的坐标。
    let mut alvo: Option<String> = target_field.clone();
    if alvo.is_none() && !e_texto && !e_grade && !texto.is_empty() {
        let sem_coord = x.is_none() || y.is_none() || w.is_none() || h.is_none();
        let sem_to = to_x.is_none() && to_y.is_none();
        if (e_linha && sem_to) || sem_coord || (x.unwrap_or(0.0) == 0.0 && y.unwrap_or(0.0) == 0.0 && (mw <= 1.0 || mh <= 1.0)) {
            alvo = Some(texto.clone());
        }
    }
    if !resolvido {
        if let Some(a) = &alvo {
            match crate::drive::caixa_por_texto(a) {
                Some((bx, by, bw, bh, _src)) => {
                    mx = bx as f32;
                    my = by as f32;
                    mw = bw as f32;
                    mh = bh as f32;
                    resolvido = true;
                }
                None => {
                    if target_field.is_some() {
                        return Err(format!("target '{a}' not found on screen; call see/zoom/find first or pass exact coordinates from see"));
                    }
                    if e_linha && to_x.is_none() && to_y.is_none() && (mw <= 1.0 || mh <= 1.0) {
                        return Err(format!("could not locate '{a}' on screen; call see/zoom/find first or pass target='visible text'"));
                    }
                }
            }
        }
    }

    let mut ancora = texto_campo(v, &["posicao", "position", "anchor", "placement"]).to_lowercase().replace('-', "_").replace(' ', "_");
    if e_grade {
        ancora = "manual".into();
    }
    if ancora.is_empty() && x.is_none() && y.is_none() && !resolvido {
        ancora = estilo.posicao.clone();
    }
    if ancora.is_empty() {
        ancora = "manual".into();
    }
    let mut centro = false;
    let mut txt_final = to_x;
    let mut txt_final_y = to_y;
    if e_linha {
        if txt_final.is_none() || txt_final_y.is_none() {
            if mw <= 1.0 || mh <= 1.0 {
                if x.is_some() && y.is_some() {
                    mx = x.unwrap() - 22.0;
                    my = y.unwrap() - 14.0;
                    mw = 44.0;
                    mh = 28.0;
                } else if resolvido {
                    // 已解析出目标框
                } else {
                    return Err("arrow/line needs to_x/to_y or a target box (x,y,w,h) or target='visible text'".into());
                }
            }
            let cx = mx + mw / 2.0;
            let cy = my + mh / 2.0;
            txt_final = Some(cx);
            txt_final_y = Some(cy);
            let off = 100.0 * estilo.escala;
            let (vx, vy, vw, vh) = tela_virtual();
            mx = (cx - off * 0.9).clamp(vx as f32 + 8.0, (vx + vw) as f32 - off);
            my = (cy - off * 0.75).clamp(vy as f32 + 8.0, (vy + vh) as f32 - off);
            mw = 0.0;
            mh = 0.0;
            ancora = "manual".into();
        } else if x.is_none() || y.is_none() {
            // 给了终点和目标名：从左上外侧出发
            if resolvido {
                let tx = txt_final.unwrap_or(mx);
                let ty = txt_final_y.unwrap_or(my);
                let off = 100.0 * estilo.escala;
                let (vx, vy, vw, vh) = tela_virtual();
                mx = (tx - off * 0.9).clamp(vx as f32 + 8.0, (vx + vw) as f32 - off);
                my = (ty - off * 0.75).clamp(vy as f32 + 8.0, (vy + vh) as f32 - off);
            } else {
                return Err("arrow/line with to_x/to_y needs start x,y".into());
            }
        }
    } else if e_caixa {
        if mw <= 1.0 || mh <= 1.0 {
            if !resolvido {
                return Err(format!("{tipo} needs x,y,w,width,h,height or target='visible text'"));
            }
        }
        if resolvido {
            let pad = estilo.margem * estilo.escala;
            mx -= pad;
            my -= pad;
            mw += pad * 2.0;
            mh += pad * 2.0;
        }
    } else if e_texto {
        if texto.trim().is_empty() && rotulo.trim().is_empty() {
            return Err("text annotation needs text".into());
        }
        if texto.trim().is_empty() {
            texto = rotulo.clone();
        }
        if x.is_none() || y.is_none() {
            if resolvido {
                // 文字+target：写在目标框上方居中
                centro = true;
                mx = mx + mw / 2.0;
                my = (my - 12.0 - estilo.fonte_tam * estilo.escala * 1.9).max(8.0);
                ancora = "manual".into();
            } else if ancora == "manual" {
                return Err("text annotation needs x,y or position:'center|top|bottom|...' or target='visible text'".into());
            }
        } else if matches!(v.get("center").and_then(|c| c.as_bool()), Some(true)) {
            centro = true;
        }
    }

    // 过去硬性要求先 see 才能标注，导致用户直接说“在屏幕中间标注”时被拒；现在显式坐标直接允许（越界才报错）。
    if let Some(px) = Some(mx) {
        if !px.is_finite() || !my.is_finite() {
            return Err("invalid annotation coordinates".into());
        }
    }
    let (vx, vy, vw, vh) = tela_virtual();
    if mx < vx as f32 - 200.0 || my < vy as f32 - 200.0 || mx > (vx + vw) as f32 + 200.0 || my > (vy + vh) as f32 + 200.0 {
        return Err(format!("coordinates {mx:.0},{my:.0} are outside the screen ({}x{} at {},{})", vw, vh, vx, vy));
    }
    let base_ms = agora_ms();
    let expira_em = if estilo.duracao_ms == 0 { u64::MAX } else { base_ms.saturating_add(estilo.duracao_ms) };
    let eh_rotulo = texto.trim().is_empty() && !rotulo.trim().is_empty();
    let texto_final = if texto.is_empty() { rotulo.clone() } else { texto };
    let rotulo_final = if eh_rotulo { String::new() } else { rotulo };
    Ok(Marca {
        tipo,
        x: mx,
        y: my,
        w: mw.max(0.0),
        h: mh.max(0.0),
        to_x: txt_final.unwrap_or(0.0),
        to_y: txt_final_y.unwrap_or(0.0),
        texto: texto_final,
        rotulo: rotulo_final,
        ancora,
        centro,
        estilo,
        expira_em,
        grade,
    })
}

fn tela_virtual() -> (i32, i32, i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        (vx, vy, vw, vh)
    }
}

/// 给模型的标注/定位规则（实时与非实时共用）：直击历史错误（标到对话框文字、只标名字不标图标、坐标系只画十字）
pub(crate) fn regras_para_prompt() -> &'static str {
    "\nANNOTATION & LOCATING RULES (must follow — the user tests these closely):\n\
     - Desktop shortcuts (微信, QQ, Chrome, folders...): the target is the WHOLE shortcut = icon above + name below. Mark with target='<name>' — it resolves to the whole icon+label box automatically (also use the 'whole box' printed by find/see for desktop shortcuts). NEVER mark only the name text line, and NEVER mark a different icon below/above it. If you pass x,y,w,h for a desktop icon, the box must cover the icon AND its label.\n\
     - NEVER use words from Nova's own chat/panel/dialog as the annotation target or coordinates. Nova's Siri/Jarvis windows are excluded from see/find OCR on purpose; do not copy coordinates from your own conversation text.\n\
     - If you are not 100% sure where something is: call find(target) or see/zoom first, use the returned whole-screen pixel box, and check that the target name matches the user's intent (e.g. '微信' client on the desktop, not the word '微信' in a sentence). Do not guess coordinates from memory or from the downscaled image.\n\
     - Set-of-Mark: drive_see/drive_zoom draw numbered colored boxes (#N) on the picture and list them as \"#N [kind] \"text\" box x,y w×h\". Pass target_id=N to drive_act (click/double_click/right_click/move/hover/drag) or drive_mark to act on the EXACT whole-screen box of that element — this is the most reliable way to click/annotate icons, buttons and text; prefer target_id over estimated x,y.\n\
     - Coordinate system/grid request ('画坐标系/画网格/坐标轴/按像素画网格'): call mark with type='grid' (or type='axes' for axes only), e.g. {\"type\":\"grid\",\"step\":100,\"labels\":true}. The grid is anchored at the top-left (origin 0,0), +X to the right, +Y downward, with axes arrows and pixel coordinate labels. A 1-pixel grid over a 2880x1800 screen would be millions of lines and cannot be rendered; the tool automatically widens the step and reports the real step. For finer local grids pass region=[x,y,w,h] with a smaller step. Never answer a grid request with just two crossing lines.\n\
     - Cross-app file moving: drag the file with mouse (drive_act action=drag, with from/to or from_target/to_target, optional copy=true for Ctrl-copy or move=true for Shift-move). For example: open Explorer at the source, drag the file icon from its whole row/icon box to the target app window/chat area; wait/hover briefly before release. Do not use PowerShell to copy/move when the user asked to drag it between apps."
}

/// 解析并显示标注：items 里每项支持 x,y,w,h / target / to_x,to_y / text，以及任意临时样式覆盖（颜色、背景、时长、字体...）
pub(crate) fn ferramenta_mark(args: &str) -> String {
    crate::log!("live: mark args={}", args.chars().take(700).collect::<String>());
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    let call_style = {
        let mut e = Estilo::de_settings();
        e.aplicar(&v);
        e
    };
    let arr = v
        .get("items")
        .and_then(|x| x.as_array())
        .cloned()
        .or_else(|| v.as_array().cloned())
        .unwrap_or_default();
    let itens: Vec<serde_json::Value> = if arr.is_empty() {
        if v.get("type").is_some() || v.get("target").is_some() || v.get("text").is_some() {
            vec![v.clone()]
        } else {
            vec![]
        }
    } else {
        arr.into_iter().take(MAX_MARCAS).collect()
    };
    if itens.is_empty() {
        return "ERROR: mark needs items:[{type:'circle|box|arrow|line|underline|text|grid', target:'visible text' OR x,y,w,h from see/zoom, to_x,to_y, text, optional style overrides}]".into();
    }
    let mut novos = Vec::new();
    let mut erros = Vec::new();
    for it in &itens {
        match parse_marca(it, &call_style) {
            Ok(m) => {
                crate::log!(
                    "live: mark -> {} x={:.0} y={:.0} w={:.0} h={:.0} to=({:.0},{:.0}) dur={}ms tema={} text=\"{}\"",
                    m.tipo,
                    m.x,
                    m.y,
                    m.w,
                    m.h,
                    m.to_x,
                    m.to_y,
                    m.estilo.duracao_ms,
                    m.estilo.tema,
                    m.texto.chars().take(40).collect::<String>()
                );
                novos.push(m)
            }
            Err(e) => erros.push(e),
        }
    }
    if novos.is_empty() {
        return format!("ERROR: {}", erros.join("; "));
    }
    let n = novos.len();
    let grade_info = novos.iter().filter_map(|m| m.grade.as_ref().map(|g| (g.pedido, g.step, g.major, g.ox, g.oy, g.linhas))).next();
    // replace=true：先清掉旧标注再画（用于“把字调大一点/换个颜色/换个位置”等临时调整，避免新旧重叠）
    if v.get("replace").or_else(|| v.get("substituir")).and_then(|x| x.as_bool()).unwrap_or(false) {
        trava_marcas().clear();
    }
    {
        let mut g = trava_marcas();
        g.extend(novos);
        while g.len() > MAX_MARCAS {
            g.remove(0);
        }
    }
    crate::shell::na_interface(Box::new(redesenha));
    crate::mouse_atalhos::atualizar_gancho(); // 有标注了：打开滚轮跟随（用户自己滚轮时标注跟着内容走）
    crate::log!("live: 屏幕标注 {n} 项（Nova 风格）");
    let extra = match grade_info {
        Some((pedido, step, major, ox, oy, linhas)) => {
            let mut s = format!(
                "; coordinate grid drawn: origin=({ox:.0},{oy:.0}), +X right, +Y down, {}spacing={step:.0}px, labels every {major:.0}px",
                if linhas { "grid lines + " } else { "axes only, " }
            );
            if step > pedido * 1.01 {
                s.push_str(&format!(" (requested step {pedido:.0}px is too dense to draw: whole-screen 1-pixel grid would be millions of lines; step automatically widened to {step:.0}px. For finer detail pass region=[x,y,w,h])"));
            }
            s
        }
        None => String::new(),
    };
    if erros.is_empty() {
        format!("marked {n} item(s) on screen{extra} (style is customizable in Settings or per call); use clear_marks to remove")
    } else {
        format!("marked {n} item(s) on screen{extra}; skipped: {}", erros.join("; "))
    }
}

pub(crate) fn ferramenta_clear_marks() -> String {
    trava_marcas().clear();
    *trava_ponteiro() = None;
    crate::shell::na_interface(Box::new(esconde));
    crate::mouse_atalhos::atualizar_gancho(); // 标注清掉了：没有别的需要就关掉滚轮跟随的钩子
    "cleared screen marks".into()
}

/// 截图前临时隐藏标注，避免把上一轮的标注拍进截图
pub(crate) fn esconder_para_screenshot() {
    SUSPENSO.store(true, Ordering::SeqCst);
    unsafe {
        let _ = KillTimer(None, TIMER_EXPIRA);
        let h = janela().load(Ordering::SeqCst);
        if h != 0 {
            let _ = ShowWindow(HWND(h as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}
pub(crate) fn restaurar_apos_screenshot() {
    SUSPENSO.store(false, Ordering::SeqCst);
    redesenha();
}

fn esconde() {
    unsafe {
        let _ = KillTimer(None, TIMER_EXPIRA);
        let h = janela().load(Ordering::SeqCst);
        if h != 0 {
            let _ = ShowWindow(HWND(h as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}

fn redesenha() {
    if SUSPENSO.load(Ordering::SeqCst) {
        esconde();
        return;
    }
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(redesenha_impl)).is_err() {
        // 绘制失败绝不能让 Shell 跟着崩：记录日志并安全隐藏
        crate::log!("anotacao: redraw failed safely (panic caught)");
        esconde();
    }
}

fn format_texto(familia: &str, tam: f32, wrap: bool) -> Option<IDWriteTextFormat> {
    unsafe {
    let f = if familia.trim().is_empty() { ui::family() } else { familia.trim().to_string() };
    let tf = cjk::format(ui::dw(), &f, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, tam.clamp(8.0, 120.0), "")
        .or_else(|| cjk::format(ui::dw(), &ui::family(), DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, tam.clamp(8.0, 120.0), ""))?;
    let _ = comum::cjk::quebrar(&tf, if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
    let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    Some(tf)
    }
}

fn redesenha_impl() {
    let agora = agora_ms();
    let list: Vec<Marca> = {
        let mut g = trava_marcas();
        g.retain(|m| m.expira_em == u64::MAX || m.expira_em > agora);
        g.clone()
    };
    let pon = {
        let mut g = trava_ponteiro();
        if let Some(p) = *g {
            if p.expira_em <= agora {
                *g = None;
            }
        }
        *g
    };
    let replay_ativo = {
        let mut g = trava_replay();
        if let Some(r) = g.as_ref() {
            if agora >= r.inicio_em.saturating_add(r.duracao_ms) {
                *g = None;
            }
        }
        g.clone()
    };
    // 标注过期后收掉滚轮跟随的钩子（没有标注也没有其他鼠标功能时不再挂着全局钩子）
    crate::mouse_atalhos::atualizar_gancho();
    if list.is_empty() && pon.is_none() && replay_ativo.is_none() {
        esconde();
        return;
    }
    unsafe {
        let mut h = janela().load(Ordering::SeqCst);
        if h == 0 {
            let Ok(hi) = GetModuleHandleW(None) else { return };
            let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi.into(), lpszClassName: w!("NovaAnotar"), ..Default::default() });
            let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST;
            let wnd = CreateWindowExW(ex, w!("NovaAnotar"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
            if wnd.0.is_null() {
                return;
            }
            h = wnd.0 as isize;
            janela().store(h, Ordering::SeqCst);
        }
        let wnd = HWND(h as *mut core::ffi::c_void);
        let (vx, vy, vw, vh) = tela_virtual();
        if vw <= 0 || vh <= 0 || vw > 20000 || vh > 20000 {
            return;
        }
        let screen = GetDC(None);
        if screen.0.is_null() {
            return;
        }
        let mem = CreateCompatibleDC(screen);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: vw,
                biHeight: -vh,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return;
        };
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return;
        }
        let old = SelectObject(mem, bmp);
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        if let Ok(rt) = ui::d2d().CreateDCRenderTarget(&props) {
            let rb = RECT { left: 0, top: 0, right: vw, bottom: vh };
            if rt.BindDC(mem, &rb).is_ok() {
                rt.BeginDraw();
                rt.Clear(Some(&col(0.0, 0.0, 0.0, 0.0)));
                let brush: Option<ID2D1SolidColorBrush> = rt.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 1.0), None).ok();
                if let Some(br) = brush.as_ref() {
                    draw_all(&rt, br, &list, vx, vy, vw, vh);
                    if let Some(r) = replay_ativo.as_ref() {
                        desenhar_replay(&rt, br, r, vx, vy, vw, vh, agora);
                    }
                }
                let _ = rt.EndDraw(None, None);
            }
        }
        let (dst, src, sz) = (POINT { x: vx, y: vy }, POINT { x: 0, y: 0 }, SIZE { cx: vw, cy: vh });
        let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
        let _ = UpdateLayeredWindow(wnd, screen, Some(&dst), Some(&sz), mem, Some(&src), COLORREF(0), Some(&bf), ULW_ALPHA);
        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        let _ = SetWindowPos(wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        // 下一次过期时间（标注与指针取最早）
        let mut prox = u64::MAX;
        for m in &list {
            if m.expira_em != u64::MAX {
                prox = prox.min(m.expira_em);
            }
        }
        if let Some(p) = pon {
            prox = prox.min(p.expira_em);
            // 入场/退场阶段用较密的帧（90ms）做弹性与淡出，中段放慢到 350ms（保留延迟帧开销：每帧都是整屏合成）
            let passado = agora.saturating_sub(p.inicio_em);
            let resta = p.expira_em.saturating_sub(agora);
            let intervalo = if passado < 420 || resta < 300 { 90 } else { 350 };
            prox = prox.min(agora.saturating_add(intervalo));
        }
        if replay_ativo.is_some() {
            prox = prox.min(agora.saturating_add(50));
        }
        let _ = KillTimer(None, TIMER_EXPIRA);
        if prox != u64::MAX {
            let espera = prox.saturating_sub(agora_ms()).clamp(80, 30_000) as u32;
            let _ = SetTimer(None, TIMER_EXPIRA, espera, Some(expirou));
        }
    }
}

fn draw_all(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, list: &[Marca], vx: i32, vy: i32, vw: i32, vh: i32) {
    unsafe {
    for m in list {
        let e = &m.estilo;
        let op = e.opacidade.clamp(0.2, 1.0);
        let rx = m.x - vx as f32;
        let ry = m.y - vy as f32;
        let tx = m.to_x - vx as f32;
        let ty = m.to_y - vy as f32;
        let escala = e.escala.clamp(0.4, 2.4);
        let lw = (e.espessura * escala).clamp(1.0, 18.0);
        let raio = (e.raio * escala).clamp(0.0, 80.0);
        let cor = e.cor;
        let cor2 = e.cor2;
        let fill_a = e.preenchimento.clamp(0.0, 1.0) * op;
        let _ = br.SetColor(&cor.cor(op));

        match m.tipo.as_str() {
            "circle" | "ellipse" | "oval" => {
                let rad = ((m.w / 2.0).max(2.0), (m.h / 2.0).max(2.0));
                let el = D2D1_ELLIPSE { point: D2D_POINT_2F { x: rx + rad.0, y: ry + rad.1 }, radiusX: rad.0, radiusY: rad.1 };
                if fill_a > 0.005 {
                    let _ = br.SetColor(&cor.cor((fill_a * if e.forma == "solido" { 1.0 } else { 0.85 }).min(1.0)));
                    rt.FillEllipse(&el, br);
                }
                glow_ellipse(rt, br, &el, lw, cor, op);
            }
            "rect" | "box" | "highlight" | "spotlight" | "focus" => {
                let r = rf(rx, ry, rx + m.w, ry + m.h);
                let rrect = rr(r, raio, raio);
                if fill_a > 0.005 {
                    let _ = br.SetColor(&if e.forma == "solido" { cor.cor(op) } else { cor.cor(fill_a) });
                    rt.FillRoundedRectangle(&rrect, br);
                } else if e.forma == "vidro" {
                    let _ = br.SetColor(&e.fundo.cor(e.fundo_opacidade * 0.35 * op));
                    rt.FillRoundedRectangle(&rrect, br);
                }
                if e.forma != "solido" || m.tipo == "spotlight" || m.tipo == "focus" {
                    glow_rr(rt, br, &rrect, lw, raio, cor, op);
                }
            }
            "underline" => {
                let y = ry + m.h + 6.0 * escala;
                let r = rf(rx, y, rx + m.w, y + lw * 1.4);
                let rrect = rr(r, lw * 0.7, lw * 0.7);
                let _ = br.SetColor(&cor.cor(op * 0.24));
                rt.FillRoundedRectangle(&rr(rf(rx - 4.0, y - lw, rx + m.w + 4.0, y + lw * 2.4), lw, lw), br);
                let _ = br.SetColor(&cor.cor(op));
                rt.FillRoundedRectangle(&rrect, br);
            }
            "arrow" | "line" => {
                let (fx, fy) = (rx, ry);
                let (ex, ey) = (tx, ty);
                let ang = (ey - fy).atan2(ex - fx);
                if !ang.is_finite() && m.tipo == "line" {
                    // 无效角度仍画线
                }
                let _ = br.SetColor(&cor.cor(op * 0.16));
                rt.DrawLine(D2D_POINT_2F { x: fx, y: fy }, D2D_POINT_2F { x: ex, y: ey }, br, lw + 6.0 * escala, None);
                let _ = br.SetColor(&cor.cor(op * 0.32));
                rt.DrawLine(D2D_POINT_2F { x: fx, y: fy }, D2D_POINT_2F { x: ex, y: ey }, br, lw + 2.5 * escala, None);
                let _ = br.SetColor(&if e.forma == "neon" { cor2.cor(op) } else { cor.cor(op) });
                rt.DrawLine(D2D_POINT_2F { x: fx, y: fy }, D2D_POINT_2F { x: ex, y: ey }, br, lw, None);
                if m.tipo == "arrow" {
                    let len = (16.0 + lw * 2.4) * escala;
                    let spread = 0.48;
                    let _ = br.SetColor(&cor.cor(op));
                    for d in [ang + std::f32::consts::PI - spread, ang + std::f32::consts::PI + spread] {
                        let hx = ex + len * d.cos();
                        let hy = ey + len * d.sin();
                        rt.DrawLine(D2D_POINT_2F { x: ex, y: ey }, D2D_POINT_2F { x: hx, y: hy }, br, lw, None);
                        let hx2 = ex + (len * 0.94) * d.cos();
                        let hy2 = ey + (len * 0.94) * d.sin();
                        rt.DrawLine(D2D_POINT_2F { x: hx, y: hy }, D2D_POINT_2F { x: hx2, y: hy2 }, br, lw, None);
                    }
                }
                if !m.rotulo.trim().is_empty() {
                    let _ = desenha_bolha(rt, br, m, &m.rotulo, fx, fy, vx as f32, vy as f32, vw as f32, vh as f32, true);
                }
            }
            "grid" | "axes" | "eixos" | "coordinate_grid" | "coordinates" | "coordenadas" | "grade" | "坐标" | "坐标系" => {
                if let Some(g) = &m.grade {
                    desenha_grade(rt, br, m, g, vx as f32, vy as f32, vw as f32, vh as f32);
                }
            }
            _ => {
                // text/label/badge/pill/bubble 及未知类型都按文字气泡处理（未知但有框则按圆角框）
                if m.tipo == "text" || m.tipo == "label" || m.tipo == "badge" || m.tipo == "pill" || m.tipo == "bubble" {
                    desenha_texto(rt, br, m, rx, ry, vx as f32, vy as f32, vw as f32, vh as f32);
                } else {
                    let r = rf(rx, ry, rx + m.w, ry + m.h);
                    let rrect = rr(r, raio, raio);
                    if fill_a > 0.005 {
                        let _ = br.SetColor(&cor.cor(fill_a));
                        rt.FillRoundedRectangle(&rrect, br);
                    }
                    glow_rr(rt, br, &rrect, lw, raio, cor, op);
                }
            }
        }
    }
    if let Some(p) = *trava_ponteiro() {
        let e = list.first().map(|m| m.estilo.clone()).unwrap_or_default();
        desenha_ponteiro(rt, br, &p, &e, vx, vy, agora_ms());
    }
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}
fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// 自绘指针环动画：从上个位置滑入 + 弹性入场 + 双重涟漪 + 旋转强调弧 + 点击十字刻度 + 末尾淡出
fn desenha_ponteiro(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, p: &Ponteiro, e: &Estilo, vx: i32, vy: i32, agora: u64) {
    unsafe {
        let px = (p.x - vx) as f32;
        let py = (p.y - vy) as f32;
        let tam = (e.ponteiro_tam * e.escala).clamp(8.0, 48.0);
        let passado = agora.saturating_sub(p.inicio_em) as f32;
        let resta = p.expira_em.saturating_sub(agora) as f32;
        let fade = (resta / 380.0).clamp(0.0, 1.0);
        let intro = ease_out_back((passado / 300.0).clamp(0.0, 1.0));
        let escala = (0.60 + 0.40 * intro).max(0.1);
        let op = e.opacidade.clamp(0.2, 1.0) * fade;
        if op <= 0.01 {
            return;
        }
        let pc = e.ponteiro_cor;
        // 从上个指针位置滑入（多步动作时看得到“从哪儿来”）
        let dx = (p.de_x - vx) as f32;
        let dy = (p.de_y - vy) as f32;
        let tg = ease_out_cubic((passado / 220.0).clamp(0.0, 1.0));
        let cx = dx + (px - dx) * tg;
        let cy = dy + (py - dy) * tg;
        if (dx - px).abs() + (dy - py).abs() > 1.0 {
            let _ = br.SetColor(&pc.cor(op * 0.26 * (1.0 - 0.5 * tg)));
            rt.DrawLine(D2D_POINT_2F { x: dx, y: dy }, D2D_POINT_2F { x: cx, y: cy }, br, 2.0, None);
            for k in [0.25f32, 0.55, 0.85] {
                let t = tg * k;
                let qx = dx + (px - dx) * t;
                let qy = dy + (py - dy) * t;
                let _ = br.SetColor(&pc.cor(op * 0.20 * (1.0 - k * 0.6)));
                rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: qx, y: qy }, radiusX: 2.2, radiusY: 2.2 }, br);
            }
        }
        // 双重涟漪：生命周期内持续扩散、淡出
        for defasagem in [0.0f32, 0.5] {
            let ciclo = if p.forte { 900.0 } else { 1150.0 };
            let u = ((passado + defasagem * ciclo) % ciclo) / ciclo;
            let r = tam * escala * (1.05 + 1.15 * u);
            let a = op * 0.40 * (1.0 - u).powi(2) * if passado < 90.0 { passado / 90.0 } else { 1.0 };
            let _ = br.SetColor(&pc.cor(a));
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r }, br, 1.8, None);
        }
        // 外发光 + 主环
        let _ = br.SetColor(&pc.cor(op * 0.16));
        rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: tam * escala * 1.32, radiusY: tam * escala * 1.32 }, br, 6.0, None);
        let _ = br.SetColor(&pc.cor(op * 0.96));
        rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: tam * escala, radiusY: tam * escala }, br, 2.8, None);
        // 旋转强调弧（用短线段拼出平滑弧）
        let r_arco = tam * escala * 0.84;
        let base = (passado / 1000.0) * 2.4 - std::f32::consts::FRAC_PI_2;
        let span = if p.forte { 2.0 } else { 1.15 };
        let segs = 14;
        for k in 0..segs {
            let t0 = k as f32 / segs as f32;
            let t1 = (k + 1) as f32 / segs as f32;
            let a0 = base + span * t0;
            let a1 = base + span * t1;
            let _ = br.SetColor(&e.cor.cor(op * (0.22 + 0.74 * t0)));
            rt.DrawLine(
                D2D_POINT_2F { x: cx + r_arco * a0.cos(), y: cy + r_arco * a0.sin() },
                D2D_POINT_2F { x: cx + r_arco * a1.cos(), y: cy + r_arco * a1.sin() },
                br,
                3.0,
                None,
            );
        }
        // 内环 + 中心脉动圆点
        let _ = br.SetColor(&e.cor.cor(op * 0.58));
        rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: (tam * escala * 0.52).max(3.0), radiusY: (tam * escala * 0.52).max(3.0) }, br, 1.8, None);
        let pulso = 3.0 + 0.9 * ((passado / 140.0).sin() * 0.5 + 0.5);
        let _ = br.SetColor(&col(1.0, 1.0, 1.0, op));
        rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: pulso, radiusY: pulso }, br);
        // 点击类动作：四向十字刻度，强调精确落点
        if p.forte {
            let gap = tam * escala + 5.0;
            let comp = if passado < 260.0 { 10.0 * ((passado / 260.0).sin().abs()) } else { 5.0 };
            let _ = br.SetColor(&col(1.0, 1.0, 1.0, op * 0.92));
            for (ux, uy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                rt.DrawLine(
                    D2D_POINT_2F { x: cx + ux * gap, y: cy + uy * gap },
                    D2D_POINT_2F { x: cx + ux * (gap + comp), y: cy + uy * (gap + comp) },
                    br,
                    2.2,
                    None,
                );
            }
        }
    }
}

/// 逐区域回放画面：顶部进度胶囊 + 当前区域高亮（角标 + 脉冲光晕）+ 说明气泡
fn desenhar_replay(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, r: &Replay, vx: i32, vy: i32, vw: i32, vh: i32, agora: u64) {
    unsafe {
        let decorrido = agora.saturating_sub(r.inicio_em).min(r.duracao_ms) as f32;
        let dur = r.duracao_ms.max(1) as f32;
        let prog = (decorrido / dur).clamp(0.0, 1.0);
        let mut idx = 0usize;
        for (i, q) in r.quadros.iter().enumerate() {
            if decorrido >= q.inicio as f32 {
                idx = i;
            } else {
                break;
            }
        }
        let Some(q) = r.quadros.get(idx) else { return };
        let accent = Rgb { r: 0.39, g: 0.82, b: 1.0 };
        let azul = Rgb { r: 0.04, g: 0.52, b: 1.0 };
        // 顶部进度条
        let bw = (vw as f32 * 0.42).clamp(320.0, 560.0);
        let bh = 42.0;
        let bx = vx as f32 + (vw as f32 - bw) / 2.0;
        let by = vy as f32 + 24.0;
        let bg = rr(rf(bx, by, bx + bw, by + bh), 21.0, 21.0);
        let _ = br.SetColor(&col(0.06, 0.07, 0.09, 0.82));
        rt.FillRoundedRectangle(&bg, br);
        let _ = br.SetColor(&col(1.0, 1.0, 1.0, 0.16));
        rt.DrawRoundedRectangle(&bg, br, 1.0, None);
        let pw = (bw - 16.0) * prog;
        if pw > 1.0 {
            let _ = br.SetColor(&accent.cor(0.62));
            rt.FillRoundedRectangle(&rr(rf(bx + 8.0, by + bh - 9.0, bx + 8.0 + pw, by + bh - 5.0), 2.0, 2.0), br);
        }
        if let Some(tf) = format_texto("", 14.0, false) {
            let _ = br.SetColor(&col(1.0, 1.0, 1.0, 0.95));
            let rotulo = format!("演示回放  {:.1}s / {:.0}s  ·  区域 {}/{}", decorrido / 1000.0, dur / 1000.0, idx + 1, r.quadros.len());
            rt.DrawText(&w(&rotulo), &tf, &rf(bx + 18.0, by + 8.0, bx + bw - 16.0, by + 32.0), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
        // 当前区域高亮
        let pad = 8.0;
        let rx = (q.x - vx) as f32 - pad;
        let ry = (q.y - vy) as f32 - pad;
        let rw = (q.w as f32 + pad * 2.0).max(8.0);
        let rh = (q.h as f32 + pad * 2.0).max(8.0);
        let local = (decorrido - q.inicio as f32).max(0.0);
        let a_in = (local / 220.0).clamp(0.0, 1.0);
        let pulso = ((decorrido / 300.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        let rect = rr(rf(rx, ry, rx + rw, ry + rh), 10.0, 10.0);
        let _ = br.SetColor(&accent.cor(0.09 * a_in + 0.04 * pulso));
        rt.FillRoundedRectangle(&rect, br);
        glow_rr(rt, br, &rect, 2.4, 10.0, accent, a_in * (0.72 + 0.28 * pulso));
        // 四角角标
        let c = 14.0;
        let _ = br.SetColor(&col(1.0, 1.0, 1.0, 0.85 * a_in));
        let corners = [
            (rx, ry, 1.0, 1.0),
            (rx + rw, ry, -1.0, 1.0),
            (rx, ry + rh, 1.0, -1.0),
            (rx + rw, ry + rh, -1.0, -1.0),
        ];
        for (px, py, sx, sy) in corners {
            rt.DrawLine(D2D_POINT_2F { x: px, y: py }, D2D_POINT_2F { x: px + sx * c, y: py }, br, 2.4, None);
            rt.DrawLine(D2D_POINT_2F { x: px, y: py }, D2D_POINT_2F { x: px, y: py + sy * c }, br, 2.4, None);
        }
        // 左上角序号胶囊
        let badge = format!("{}/{}", idx + 1, r.quadros.len());
        if let Some(tf) = format_texto("", 13.0, false) {
            let bwid = 34.0;
            let bht = 22.0;
            let bxx = rx;
            let byy = (ry - bht - 4.0).max(vy as f32 + 8.0);
            let brc = rr(rf(bxx, byy, bxx + bwid, byy + bht), 11.0, 11.0);
            let _ = br.SetColor(&col(0.06, 0.07, 0.09, 0.88 * a_in));
            rt.FillRoundedRectangle(&brc, br);
            let _ = br.SetColor(&azul.cor(0.85 * a_in));
            rt.DrawRoundedRectangle(&brc, br, 1.2, None);
            let _ = br.SetColor(&col(1.0, 1.0, 1.0, 0.95 * a_in));
            rt.DrawText(&w(&badge), &tf, &rf(bxx + 6.0, byy + 3.0, bxx + bwid - 2.0, byy + bht - 2.0), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
        // 说明气泡（区域下方，放不下就放到上方）
        let texto = q.texto.trim();
        if !texto.is_empty() {
            let curto: String = texto.chars().take(90).collect();
            let marca = Marca {
                tipo: "text".into(),
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                to_x: 0.0,
                to_y: 0.0,
                texto: curto,
                rotulo: String::new(),
                ancora: "manual".into(),
                centro: false,
                estilo: {
                    let mut e = Estilo::default();
                    e.cor = azul;
                    e.cor2 = accent;
                    e.opacidade = a_in;
                    e
                },
                expira_em: u64::MAX,
                grade: None,
            };
            let acima = ry + rh + 44.0 > vy as f32 + vh as f32;
            desenha_bolha(rt, br, &marca, &marca.texto, rx, if acima { ry - 4.0 } else { ry + rh }, vx as f32, vy as f32, vw as f32, vh as f32, acima);
        }
    }
}

/// 坐标系网格：左上角为原点，向右 +X，向下 +Y；每隔 step 像素一条线，每隔 major 像素写坐标数字。
/// 步长过小（例如整屏 1 像素 = 数百万条线）时解析阶段已自动放大到可绘制范围。
fn desenha_grade(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, m: &Marca, g: &Grade, vx: f32, vy: f32, vw: f32, vh: f32) {
    unsafe {
        let e = &m.estilo;
        let op = e.opacidade.clamp(0.2, 1.0);
        let escala = e.escala.clamp(0.4, 2.4);
        let cor = e.cor;
        let cor2 = e.cor2;
        let rx = (m.x - vx).max(0.0);
        let ry = (m.y - vy).max(0.0);
        let rw = m.w.min(vw);
        let rh = m.h.min(vh);
        if rw <= 2.0 || rh <= 2.0 {
            return;
        }
        let ox = g.ox - vx;
        let oy = g.oy - vy;
        let step = g.step.max(1.0);
        let major = g.major.max(step);
        let x1 = rx + rw;
        let y1 = ry + rh;
        let lw_minor = (1.0 * escala).clamp(0.8, 2.0);
        // 细网格线：用低透明度，避免盖住桌面内容
        if g.linhas {
            let _ = br.SetColor(&cor2.cor(op * 0.22));
            let k0 = ((rx - ox) / step).ceil() as i64;
            let k1 = ((x1 - ox) / step).floor() as i64;
            for k in k0..=k1 {
                if k == 0 {
                    continue;
                }
                let x = ox + k as f32 * step;
                if x >= rx && x <= x1 {
                    rt.DrawLine(D2D_POINT_2F { x, y: ry }, D2D_POINT_2F { x, y: y1 }, br, lw_minor, None);
                }
            }
            let k0 = ((ry - oy) / step).ceil() as i64;
            let k1 = ((y1 - oy) / step).floor() as i64;
            for k in k0..=k1 {
                if k == 0 {
                    continue;
                }
                let y = oy + k as f32 * step;
                if y >= ry && y <= y1 {
                    rt.DrawLine(D2D_POINT_2F { x: rx, y }, D2D_POINT_2F { x: x1, y }, br, lw_minor, None);
                }
            }
        }
        // 主刻度线（每 major 像素稍亮）
        let _ = br.SetColor(&cor.cor(op * 0.42));
        let mut k = ((rx - ox) / major).ceil() as i64;
        while ox + k as f32 * major <= x1 {
            let x = ox + k as f32 * major;
            if x >= rx && x <= x1 && x != ox {
                rt.DrawLine(D2D_POINT_2F { x, y: ry }, D2D_POINT_2F { x, y: y1 }, br, lw_minor * 1.4, None);
            }
            k += 1;
        }
        let mut k = ((ry - oy) / major).ceil() as i64;
        while oy + k as f32 * major <= y1 {
            let y = oy + k as f32 * major;
            if y >= ry && y <= y1 && y != oy {
                rt.DrawLine(D2D_POINT_2F { x: rx, y }, D2D_POINT_2F { x: x1, y }, br, lw_minor * 1.4, None);
            }
            k += 1;
        }
        let lw_eixo = (2.2 * escala).clamp(1.5, 5.0);
        // X 轴：从原点向右
        let _ = br.SetColor(&cor.cor(op * 0.30));
        rt.DrawLine(D2D_POINT_2F { x: ox, y: oy }, D2D_POINT_2F { x: x1, y: oy }, br, lw_eixo + 3.0, None);
        let _ = br.SetColor(&cor.cor(op));
        rt.DrawLine(D2D_POINT_2F { x: ox, y: oy }, D2D_POINT_2F { x: x1, y: oy }, br, lw_eixo, None);
        let ponta = (12.0 + lw_eixo * 2.5) * escala;
        for s in [-0.42f32, 0.42] {
            rt.DrawLine(D2D_POINT_2F { x: x1, y: oy }, D2D_POINT_2F { x: x1 - ponta * s.cos(), y: oy + ponta * s.sin() }, br, lw_eixo, None);
        }
        // Y 轴：从原点向下
        let _ = br.SetColor(&cor.cor(op * 0.30));
        rt.DrawLine(D2D_POINT_2F { x: ox, y: oy }, D2D_POINT_2F { x: ox, y: y1 }, br, lw_eixo + 3.0, None);
        let _ = br.SetColor(&cor.cor(op));
        rt.DrawLine(D2D_POINT_2F { x: ox, y: oy }, D2D_POINT_2F { x: ox, y: y1 }, br, lw_eixo, None);
        for s in [-0.42f32, 0.42] {
            rt.DrawLine(D2D_POINT_2F { x: ox, y: y1 }, D2D_POINT_2F { x: ox + ponta * s.sin(), y: y1 - ponta * s.cos() }, br, lw_eixo, None);
        }
        // 原点标记
        let _ = br.SetColor(&cor.cor(op));
        rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: ox, y: oy }, radiusX: (4.0 * escala).max(3.0), radiusY: (4.0 * escala).max(3.0) }, br);
        if let Some(tf) = format_texto(&e.fonte, (11.0 * escala).clamp(9.0, 26.0), false) {
            let mut rot = |txt: &str, x: f32, y: f32, c: Rgb| {
                let tx = x.clamp(vx + 2.0, vx + vw - 90.0);
                let ty = y.clamp(vy + 2.0, vy + vh - 20.0);
                let r = rf(tx, ty, tx + 90.0, ty + 20.0);
                let _ = br.SetColor(&col(0.0, 0.0, 0.0, op * 0.72));
                rt.DrawText(&w(txt), &tf, &rf(tx + 1.0, ty + 1.0, tx + 91.0, ty + 21.0), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                let _ = br.SetColor(&c.cor(op));
                rt.DrawText(&w(txt), &tf, &r, br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            };
            rot("(0,0)", ox + 6.0 * escala, oy + 4.0 * escala, cor);
            rot("X", x1 - 16.0 * escala, oy - 20.0 * escala, cor);
            rot("Y", ox + 8.0 * escala, y1 - 20.0 * escala, cor);
            if g.rotulos {
                let mut k = ((rx - ox) / major).ceil() as i64;
                while ox + k as f32 * major <= x1 {
                    let x = ox + k as f32 * major;
                    if x >= rx && x <= x1 && k != 0 {
                        rot(&format!("{:.0}", k as f32 * major), x + 3.0, ry + 2.0, cor2);
                    }
                    k += 1;
                }
                let mut k = ((ry - oy) / major).ceil() as i64;
                while oy + k as f32 * major <= y1 {
                    let y = oy + k as f32 * major;
                    if y >= ry && y <= y1 && k != 0 {
                        rot(&format!("{:.0}", k as f32 * major), rx + 2.0, y + 2.0, cor2);
                    }
                    k += 1;
                }
            }
        }
    }
}

fn glow_ellipse(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, el: &D2D1_ELLIPSE, lw: f32, cor: Rgb, op: f32) {
    unsafe {
    let _ = br.SetColor(&cor.cor(op * 0.16));
    rt.DrawEllipse(el, br, lw + 7.0, None);
    let _ = br.SetColor(&cor.cor(op * 0.32));
    rt.DrawEllipse(el, br, lw + 2.6, None);
    let _ = br.SetColor(&cor.cor(op));
    rt.DrawEllipse(el, br, lw, None);
    }
}

fn glow_rr(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, r: &D2D1_ROUNDED_RECT, lw: f32, raio: f32, cor: Rgb, op: f32) {
    unsafe {
    let _ = br.SetColor(&cor.cor(op * 0.16));
    rt.DrawRoundedRectangle(&rr(rf(r.rect.left, r.rect.top, r.rect.right, r.rect.bottom), raio, raio), br, lw + 7.0, None);
    let _ = br.SetColor(&cor.cor(op * 0.32));
    rt.DrawRoundedRectangle(r, br, lw + 2.6, None);
    let _ = br.SetColor(&cor.cor(op));
    rt.DrawRoundedRectangle(r, br, lw, None);
    }
}

fn posicao_livre(ancora: &str, vx: f32, vy: f32, vw: f32, vh: f32, w: f32, h: f32) -> (f32, f32, bool) {
    let m = 22.0;
    match ancora {
        "top_left" | "topleft" | "canto_superior_esquerdo" | "左上" | "左上角" => (vx + m, vy + m, false),
        "top_right" | "topright" | "canto_superior_direito" | "右上" | "右上角" => (vx + vw - w - m, vy + m, false),
        "bottom_left" | "bottomleft" | "canto_inferior_esquerdo" | "左下" | "左下角" => (vx + m, vy + vh - h - m, false),
        "bottom_right" | "bottomright" | "canto_inferior_direito" | "右下" | "右下角" => (vx + vw - w - m, vy + vh - h - m, false),
        "top" | "topo" | "superior" | "顶部" | "顶部居中" => (vx + (vw - w) / 2.0, vy + m, false),
        "bottom" | "base" | "inferior" | "底部" | "底部居中" => (vx + (vw - w) / 2.0, vy + vh - h - m, false),
        "left" | "esquerda" | "左侧" => (vx + m, vy + (vh - h) / 2.0, false),
        "right" | "direita" | "右侧" => (vx + vw - w - m, vy + (vh - h) / 2.0, false),
        "auto" | "center" | "centro" | "meio" | "居中" | "中间" | "正中间" | "" => (vx + (vw - w) / 2.0, vy + (vh - h) / 2.0, false),
        _ => (vx + (vw - w) / 2.0, vy + (vh - h) / 2.0, false),
    }
}

fn desenha_texto(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, m: &Marca, rx: f32, ry: f32, vx: f32, vy: f32, vw: f32, vh: f32) {
    unsafe {
    let e = &m.estilo;
    let escala = e.escala.clamp(0.4, 2.4);
    let tam = (e.fonte_tam * escala).clamp(9.0, 120.0);
    let texto = if m.texto.trim().is_empty() { &m.rotulo } else { &m.texto };
    let Some(tf) = format_texto(&e.fonte, tam, true) else { return };
    let pad_x = (14.0 * escala).max(8.0);
    let pad_y = (8.0 * escala).max(5.0);
    let pedido_w = if m.w > 20.0 { m.w } else { 460.0 * escala };
    let max_w = (pedido_w - pad_x * 2.0).clamp(40.0, (vw - 32.0).max(80.0));
    let (cw, ch) = unsafe {
        let wtxt = w(texto);
        if let Ok(lay) = ui::dw().CreateTextLayout(&wtxt, &tf, max_w, 10000.0) {
            let mut tm = DWRITE_TEXT_METRICS::default();
            let _ = lay.GetMetrics(&mut tm);
            (tm.widthIncludingTrailingWhitespace.max(tam), tm.height.max(tam))
        } else {
            (texto.chars().count() as f32 * tam * 0.95, tam * 1.3)
        }
    };
    let tw = if m.w > 20.0 { m.w } else { (cw + pad_x * 2.0).clamp(tam * 2.0 + pad_x * 2.0, (vw - 24.0).max(80.0)) };
    let th = if m.h > 16.0 { m.h } else { ch + pad_y * 2.0 };
    let (bx, by, _) = if m.ancora != "manual" {
        posicao_livre(&m.ancora, vx, vy, vw, vh, tw, th)
    } else if m.centro {
        (rx - tw / 2.0, ry, false)
    } else {
        (rx, ry, false)
    };
    let bx = bx.clamp(vx - 80.0, vx + vw - 40.0);
    let by = by.clamp(vy - 80.0, vy + vh - 30.0);
    let op = e.opacidade.clamp(0.2, 1.0);
    let raio = (e.raio * escala).clamp(0.0, th / 2.0).min(28.0 * escala);
    let forma = e.forma.as_str();
    let r = rf(bx, by, bx + tw, by + th);
    // 阴影
    if e.sombra && forma != "minimal" && forma != "contorno" {
        let _ = br.SetColor(&col(0.0, 0.0, 0.0, 0.28 * op));
        let sr = rf(bx, by + 4.0 * escala, bx + tw, by + th + 4.0 * escala);
        rt.FillRoundedRectangle(&rr(sr, raio, raio), br);
    }
    match forma {
        "solido" | "solid" => {
            let _ = br.SetColor(&e.cor.cor(op));
            rt.FillRoundedRectangle(&rr(r, raio, raio), br);
        }
        "contorno" | "outline" => {
            let _ = br.SetColor(&e.cor.cor(op));
            rt.DrawRoundedRectangle(&rr(r, raio, raio), br, (1.6 * escala).max(1.0), None);
        }
        "minimal" | "minimo" => {
            // 仅文字，加一点暗色描边以保证可读
            let _ = br.SetColor(&col(0.0, 0.0, 0.0, 0.55 * op));
            rt.DrawText(&w(texto), &tf, &rf(bx + 1.0, by + 1.0, bx + tw, by + th), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
        "neon" => {
            let fa = e.fundo_opacidade * 0.72 * op;
            let _ = br.SetColor(&e.fundo.cor(fa));
            rt.FillRoundedRectangle(&rr(r, raio, raio), br);
            glow_rr(rt, br, &rr(r, raio, raio), (1.6 * escala).max(1.0), raio, e.cor2, op);
        }
        _ => {
            // Nova 玻璃胶囊：深色半透明底 + 细亮边 + 左侧强调色小竖条
            let fa = e.fundo_opacidade * op;
            let _ = br.SetColor(&e.fundo.cor(fa));
            rt.FillRoundedRectangle(&rr(r, raio, raio), br);
            let _ = br.SetColor(&col(1.0, 1.0, 1.0, 0.18 * op));
            rt.DrawRoundedRectangle(&rr(rf(bx + 0.5, by + 0.5, bx + tw - 0.5, by + th - 0.5), raio, raio), br, (1.0 * escala).max(1.0), None);
            let bar_w = (3.0 * escala).max(2.0);
            let bar = rf(bx + 1.5 * escala, by + th * 0.24, bx + 1.5 * escala + bar_w, by + th * 0.76);
            let _ = br.SetColor(&e.cor.cor(op));
            rt.FillRoundedRectangle(&rr(bar, bar_w, bar_w), br);
        }
    }
    let pad_l = pad_x + if matches!(forma, "vidro" | "glass" | "neon") { 5.0 * escala } else { 0.0 };
    let _ = br.SetColor(&e.texto_cor.cor(op));
    rt.DrawText(&w(texto), &tf, &rf(bx + pad_l, by + pad_y, bx + tw - pad_x, by + th - pad_y), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}

#[allow(clippy::too_many_arguments)]
fn desenha_bolha(
    rt: &ID2D1RenderTarget,
    br: &ID2D1SolidColorBrush,
    m: &Marca,
    texto: &str,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    vw: f32,
    vh: f32,
    acima: bool,
) -> f32 {
    unsafe {
    let e = &m.estilo;
    let escala = e.escala.clamp(0.4, 2.4);
    let tam = ((e.fonte_tam - 2.0).max(10.0) * escala).clamp(9.0, 120.0);
    let Some(tf) = format_texto(&e.fonte, tam, false) else { return 0.0 };
    let pad_x = 12.0 * escala;
    let pad_y = 6.0 * escala;
    let (cw, ch) = unsafe {
        if let Ok(lay) = ui::dw().CreateTextLayout(&w(texto), &tf, 520.0 * escala, 10000.0) {
            let mut tm = DWRITE_TEXT_METRICS::default();
            let _ = lay.GetMetrics(&mut tm);
            (tm.widthIncludingTrailingWhitespace.max(tam), tm.height.max(tam))
        } else {
            (texto.chars().count() as f32 * tam * 0.9, tam * 1.3)
        }
    };
    let tw = (cw + pad_x * 2.0 + 6.0 * escala).min(vw - 24.0);
    let th = ch + pad_y * 2.0;
    let mut bx = x - tw * 0.15;
    let mut by = if acima { y - th - 10.0 * escala } else { y + 10.0 * escala };
    if bx < vx + 8.0 {
        bx = vx + 8.0;
    }
    if bx + tw > vx + vw - 8.0 {
        bx = (vx + vw - tw - 8.0).max(vx + 8.0);
    }
    if by < vy + 8.0 {
        by = y + 10.0 * escala;
    }
    if by + th > vy + vh - 8.0 {
        by = (vy + vh - th - 8.0).max(vy + 8.0);
    }
    let op = e.opacidade.clamp(0.2, 1.0);
    let raio = (th / 2.0).min((e.raio + 6.0) * escala);
    let r = rf(bx, by, bx + tw, by + th);
    if e.sombra {
        let _ = br.SetColor(&col(0.0, 0.0, 0.0, 0.28 * op));
        rt.FillRoundedRectangle(&rr(rf(bx, by + 3.5 * escala, bx + tw, by + th + 3.5 * escala), raio, raio), br);
    }
    let _ = br.SetColor(&e.fundo.cor(e.fundo_opacidade * op));
    rt.FillRoundedRectangle(&rr(r, raio, raio), br);
    let _ = br.SetColor(&col(1.0, 1.0, 1.0, 0.18 * op));
    rt.DrawRoundedRectangle(&rr(rf(bx + 0.5, by + 0.5, bx + tw - 0.5, by + th - 0.5), raio, raio), br, (1.0 * escala).max(1.0), None);
    let _ = br.SetColor(&e.texto_cor.cor(op));
    rt.DrawText(&w(texto), &tf, &rf(bx + pad_x, by + pad_y, bx + tw - pad_x, by + th - pad_y), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    th
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cor_hex_e_nomes() {
        let c = parse_cor("#00FF00", Rgb { r: 0.0, g: 0.0, b: 0.0 });
        assert!((c.g - 1.0).abs() < 0.001);
        let c = parse_cor("roxo", Rgb { r: 0.0, g: 0.0, b: 0.0 });
        assert!(c.r > 0.5 && c.b > 0.5);
    }

    #[test]
    fn marca_texto_aceita_posicao_sem_coordenadas() {
        let e = Estilo::default();
        let v: serde_json::Value = serde_json::from_str(r##"{"type":"text","text":"你好","position":"center","font_size":30,"replace":true}"##).unwrap();
        let m = parse_marca(&v, &e).unwrap();
        assert_eq!(m.ancora, "center");
        assert_eq!(m.estilo.fonte_tam, 30.0);
        assert_eq!(m.tipo, "text");
    }

    #[test]
    fn grade_limita_linhas_e_mantem_origem() {
        let e = Estilo::default();
        let v: serde_json::Value = serde_json::from_str(r##"{"type":"grid","step":1,"region":[0,0,2880,1800],"labels":true}"##).unwrap();
        let m = parse_marca(&v, &e).unwrap();
        let g = m.grade.expect("grade");
        // 整屏 1 像素网格不能真的画 4680 条以上：步长自动放大，线数在可绘制范围内
        assert!(g.step > 1.0);
        assert!((m.w as f32 + m.h as f32) / g.step <= 361.0);
        assert_eq!((g.ox, g.oy), (0.0, 0.0));
        assert!(g.linhas);
        let m2 = parse_marca(&serde_json::from_str::<serde_json::Value>(r##"{"type":"axes","region":[10,20,800,600]}"##).unwrap(), &e).unwrap();
        let g2 = m2.grade.unwrap();
        assert_eq!((g2.ox, g2.oy), (10.0, 20.0));
        assert!(!g2.linhas);
    }

    #[test]
    fn passos_replay_distribuem_sem_sobrepor_e_respeitam_duracao() {
        let (inicios, dur) = passos_replay(5, 20_000);
        assert_eq!(inicios.len(), 5);
        assert_eq!(inicios[0], 0);
        for w in inicios.windows(2) {
            assert!(w[1] - w[0] >= 380, "cada região precisa de tempo mínimo de leitura");
        }
        assert!(dur >= 20_000);
        assert!(*inicios.last().unwrap() < dur);
        // 很多区域时自动拉长总时长，避免一闪而过
        let (ini24, dur24) = passos_replay(24, 4_000);
        assert_eq!(ini24.len(), 24);
        assert!(dur24 > 4_000);
        assert!(ini24[23] + 380 <= dur24);
        // 0 项：返回空且不改时长
        let (vazio, d) = passos_replay(0, 5_000);
        assert!(vazio.is_empty());
        assert_eq!(d, 5_000);
    }

    #[test]
    fn estilo_aceita_override_temporario() {
        let mut e = Estilo::default();
        let v: serde_json::Value = serde_json::from_str(r##"{"tema":"jarvis","cor":"#ff0000","font_size":32,"duration":8,"position":"top_right","opacity":80,"shape_style":"neon"}"##).unwrap();
        e.aplicar(&v);
        assert_eq!(e.tema, "jarvis");
        assert!((e.cor.r - 1.0).abs() < 0.01);
        assert_eq!(e.fonte_tam, 32.0);
        assert_eq!(e.duracao_ms, 8000);
        assert_eq!(e.posicao, "top_right");
        assert!((e.opacidade - 0.8).abs() < 0.01);
        assert_eq!(e.forma, "neon");
    }
}
