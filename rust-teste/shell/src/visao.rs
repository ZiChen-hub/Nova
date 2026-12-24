//! Visão e percepção contínua (inspirado no MiniSkydive: System 1 observando a tela em segundo plano, System 2 agindo
//! com contexto rolante e recordação sob demanda):
//! - captura de tela nativa (GDI BitBlt no desktop virtual inteiro ou numa região), reduzida para JPEG (WIC);
//! - OCR do Windows (Windows.Media.Ocr) com as caixas de cada linha em pixels da tela — funciona como "visão" mesmo
//!   quando o modelo escolhido não aceita imagens;
//! - um observador ambiente de baixa frequência (só roda enquanto há atividade recente do assistente) que guarda as
//!   últimas observações (janela em primeiro plano, cursor, texto OCR, JPEG em disco) e o histórico das ações executadas;
//! - as ferramentas drive_see (olhar agora) e drive_recall (recordar o que passou).

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, COINIT_MULTITHREADED, CLSCTX_INPROC_SERVER};
use comum::windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use comum::windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};

#[derive(Clone)]
pub(crate) struct OcrLinha {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub texto: String,
}

pub(crate) struct Ver {
    pub texto: String,
    /// JPEG em base64, largura e altura (para modelos com visão)
    pub imagem: Option<(String, u32, u32)>,
}

struct Bruta {
    px: Vec<u8>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    vx: i32,
    vy: i32,
    sw: u32,
    sh: u32,
}

fn agora_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn garante_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
}

// ---- captura nativa
fn captura_bruta(regiao: Option<(i32, i32, i32, i32)>) -> Result<Bruta, String> {
    unsafe {
        let tela = GetDC(None);
        if tela.0.is_null() {
            return Err("no screen".into());
        }
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (vx, vy, vw, vh) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let (rx, ry, rw, rh) = match regiao {
            Some((x, y, w, h)) => {
                let x0 = x.max(vx);
                let y0 = y.max(vy);
                let x1 = (x + w).min(vx + vw);
                let y1 = (y + h).min(vy + vh);
                (x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
            }
            None => (vx, vy, vw, vh),
        };
        if rw <= 0 || rh <= 0 {
            ReleaseDC(None, tela);
            return Err("empty capture region".into());
        }
        let memoria = CreateCompatibleDC(tela);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = rw;
        info.bmiHeader.biHeight = -rh; // de cima para baixo
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = match CreateDIBSection(memoria, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) if !bits.is_null() => b,
            _ => {
                DeleteDC(memoria);
                ReleaseDC(None, tela);
                return Err("could not create the screen buffer".into());
            }
        };
        let antes = SelectObject(memoria, HGDIOBJ(bmp.0));
        let ok = BitBlt(memoria, 0, 0, rw, rh, tela, rx, ry, SRCCOPY | CAPTUREBLT).is_ok();
        let total = rw as usize * rh as usize * 4;
        let mut px = vec![0u8; total];
        if ok {
            px.copy_from_slice(std::slice::from_raw_parts(bits as *const u8, total));
        }
        SelectObject(memoria, antes);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(memoria);
        ReleaseDC(None, tela);
        if !ok {
            return Err("BitBlt failed".into());
        }
        Ok(Bruta { px, x: rx, y: ry, w: rw as u32, h: rh as u32, vx, vy, sw: sw as u32, sh: sh as u32 })
    }
}

fn reduzir(px: &[u8], w: u32, h: u32, max_w: u32) -> (Vec<u8>, u32, u32) {
    if w <= max_w || w == 0 || h == 0 {
        return (px.to_vec(), w, h);
    }
    let lw = max_w.max(1);
    let lh = ((h as f64) * (lw as f64 / w as f64)).round().max(1.0) as u32;
    let mut out = vec![0u8; lw as usize * lh as usize * 4];
    for y in 0..lh {
        let sy = ((y as u64 * h as u64) / lh as u64) as usize;
        for x in 0..lw {
            let sx = ((x as u64 * w as u64) / lw as u64) as usize;
            let i = (sy * w as usize + sx as usize) * 4;
            let o = (y as usize * lw as usize + x as usize) * 4;
            out[o..o + 4].copy_from_slice(&px[i..i + 4]);
        }
    }
    (out, lw, lh)
}

fn para_bgr24(px: &[u8], w: u32, h: u32) -> Vec<u8> {
    let n = (w as usize) * (h as usize);
    let mut out = vec![0u8; n * 3];
    for i in 0..n {
        out[i * 3] = px[i * 4];
        out[i * 3 + 1] = px[i * 4 + 1];
        out[i * 3 + 2] = px[i * 4 + 2];
    }
    out
}

fn jpeg_wic(pixels: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    use comum::windows::Win32::Graphics::Imaging::*;
    unsafe {
        let fabrica: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER)
            .or_else(|_| CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER))
            .map_err(|e| format!("WIC is not available ({e})"))?;
        let bmp = fabrica.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat24bppBGR, w * 3, pixels).map_err(|e| format!("WIC bitmap ({e})"))?;
        let caminho = std::env::temp_dir().join(format!("nova-visao-{}-{}.jpg", std::process::id(), agora_ms()));
        let p = comum::wz(&caminho.to_string_lossy());
        let fluxo = fabrica.CreateStream().map_err(|e| format!("WIC stream ({e})"))?;
        fluxo.InitializeFromFilename(comum::windows::core::PCWSTR(p.as_ptr()), 0x4000_0000).map_err(|e| format!("WIC file ({e})"))?;
        let enc = fabrica.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()).map_err(|e| format!("encoder ({e})"))?;
        enc.Initialize(&fluxo, WICBitmapEncoderNoCache).map_err(|e| format!("encoder init ({e})"))?;
        let mut quadro: Option<IWICBitmapFrameEncode> = None;
        enc.CreateNewFrame(&mut quadro, std::ptr::null_mut()).map_err(|e| format!("frame ({e})"))?;
        let quadro = quadro.ok_or("no frame")?;
        quadro.Initialize(None).map_err(|e| format!("frame init ({e})"))?;
        quadro.SetSize(w, h).map_err(|e| format!("size ({e})"))?;
        let mut formato = GUID_WICPixelFormat24bppBGR;
        quadro.SetPixelFormat(&mut formato).map_err(|e| format!("pixel format ({e})"))?;
        quadro.WriteSource(&bmp, std::ptr::null()).map_err(|e| format!("write ({e})"))?;
        quadro.Commit().map_err(|e| format!("commit ({e})"))?;
        enc.Commit().map_err(|e| format!("commit ({e})"))?;
        drop(fluxo);
        let dados = std::fs::read(&caminho).map_err(|e| format!("read jpeg ({e})"))?;
        let _ = std::fs::remove_file(&caminho);
        Ok(dados)
    }
}

// ---- OCR com caixas (Windows.Media.Ocr: o mesmo motor do Snipping Tool / Visualizador)
fn ocr_bgra(px: &[u8], w: u32, h: u32, ox: i32, oy: i32) -> Vec<OcrLinha> {
    use comum::windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use comum::windows::Media::Ocr::OcrEngine;
    use comum::windows::Storage::Streams::DataWriter;
    let n = (w as usize) * (h as usize);
    if n == 0 || px.len() < n * 4 {
        return Vec::new();
    }
    let mut op = vec![0u8; n * 4];
    for i in 0..n {
        op[i * 4] = px[i * 4];
        op[i * 4 + 1] = px[i * 4 + 1];
        op[i * 4 + 2] = px[i * 4 + 2];
        op[i * 4 + 3] = 255; // o BitBlt não preenche alfa: fundo opaco para o OCR ler direito
    }
    let es = match DataWriter::new() {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    if es.WriteBytes(&op).is_err() {
        return Vec::new();
    }
    let buf = match es.DetachBuffer() {
        Ok(b) => b,
        Err(_) => return Vec::new(),
    };
    let sb = match SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let eng = match OcrEngine::TryCreateFromUserProfileLanguages() {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    let res = match eng.RecognizeAsync(&sb).ok().and_then(|a| a.get().ok()) {
        Some(r) => r,
        None => return Vec::new(),
    };
    let linhas = match res.Lines() {
        Ok(l) => l,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for i in 0..linhas.Size().unwrap_or(0) {
        let Ok(l) = linhas.GetAt(i) else { continue };
        let texto = l.Text().map(|t| t.to_string()).unwrap_or_default();
        if texto.trim().is_empty() {
            continue;
        }
        let mut cx = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        if let Ok(ws) = l.Words() {
            for j in 0..ws.Size().unwrap_or(0) {
                if let Ok(wd) = ws.GetAt(j) {
                    if let Ok(r) = wd.BoundingRect() {
                        cx.0 = cx.0.min(r.X);
                        cx.1 = cx.1.min(r.Y);
                        cx.2 = cx.2.max(r.X + r.Width);
                        cx.3 = cx.3.max(r.Y + r.Height);
                    }
                }
            }
        }
        let (x, y, ww, hh) = if cx.2 > cx.0 {
            (ox + cx.0.round() as i32, oy + cx.1.round() as i32, (cx.2 - cx.0).round() as i32, (cx.3 - cx.1).round() as i32)
        } else {
            (ox, oy, 0, 0)
        };
        out.push(OcrLinha { x, y, w: ww, h: hh, texto: texto.trim().to_string() });
    }
    out
}

/// a captura é de uma tela apagada ou bloqueada (o BitBlt do desktop seguro volta preto)? Serve para a saída não
/// dizer "a tela não tem texto" quando na verdade a sessão está bloqueada
fn quase_preta(px: &[u8], w: u32, h: u32) -> bool {
    let n = (w as usize) * (h as usize);
    if n == 0 || px.len() < n * 4 {
        return false;
    }
    let passo = (n / 4096).max(1);
    let mut soma = 0u64;
    let mut cont = 0u64;
    let mut i = 0usize;
    while i < n {
        let o = i * 4;
        soma += (px[o] as u64 + px[o + 1] as u64 + px[o + 2] as u64) / 3;
        cont += 1;
        i += passo;
    }
    cont > 0 && soma / cont < 6
}

fn sem_foco() -> bool {
    use comum::windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe { GetForegroundWindow().0.is_null() }
}

fn frente() -> (String, String, i32, i32) {
    let (mut titulo, mut proc_) = ("(none)".to_string(), String::new());
    if let Some(j) = nova_drive::uia::janelas().into_iter().find(|j| j.primeiro_plano) {
        titulo = j.titulo;
        proc_ = j.processo;
    }
    let (mx, my) = nova_drive::input::posicao();
    (titulo, proc_, mx, my)
}

fn espera(t: &str) -> String {
    t.replace(['\r', '\n', '\t'], " ").chars().take(120).collect::<String>()
}

/// uma captura completa: pixels, OCR com caixas, JPEG reduzido
struct Olhada {
    bruta: Bruta,
    linhas: Vec<OcrLinha>,
    jpeg: Vec<u8>,
    lw: u32,
    lh: u32,
}

fn olhar(regiao: Option<(i32, i32, i32, i32)>, max_w: u32, com_ocr: bool) -> Result<Olhada, String> {
    garante_com();
    let bruta = captura_bruta(regiao)?;
    let linhas = if com_ocr { ocr_bgra(&bruta.px, bruta.w, bruta.h, bruta.x, bruta.y) } else { Vec::new() };
    let (red, lw, lh) = reduzir(&bruta.px, bruta.w, bruta.h, max_w.clamp(320, 1920));
    let bgr = para_bgr24(&red, lw, lh);
    let jpeg = jpeg_wic(&bgr, lw, lh)?;
    Ok(Olhada { bruta, linhas, jpeg, lw, lh })
}

// ---- System 1: o mapa de texto da tela (OCR) para achar/clicar por texto e ver o resultado de uma ação
// A UI Automation não vê canvas, jogos, imagens nem UI customizada: quando ela não acha o texto, o mapa do OCR acha
// (e devolve a caixa, cujo centro é o ponto do clique). O mapa fica em cache por ~1,5 s: clicar e conferir usa a
// mesma leitura, sem OCR repetido.
#[derive(Clone)]
pub(crate) struct Mapa {
    pub ts: u64,
    pub fg: String,
    pub linhas: Vec<OcrLinha>,
    pub tela: (i32, i32, i32, i32),
}

fn mapa_slot() -> &'static Mutex<Option<Mapa>> {
    static M: OnceLock<Mutex<Option<Mapa>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(None))
}

/// o texto normalizado para casar com o OCR: sem acento, sem pontuação e SEM espaços (o OCR separa letras chinesas:
/// "文 件 编 辑" precisa casar com "文件编辑")
pub(crate) fn normal(t: &str) -> String {
    const DE: &str = "áàâãäéèêëíìîïóòôõöúùûüçñ";
    const PARA: &str = "aaaaaeeeeiiiiooooouuuucn";
    t.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match DE.chars().position(|x| x == c) {
            Some(i) => PARA.chars().nth(i).unwrap_or(c),
            None => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn rect_janela(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    use comum::windows::Win32::Foundation::{HWND, RECT};
    use comum::windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic};
    let h = HWND(hwnd as *mut std::ffi::c_void);
    let mut r = RECT::default();
    unsafe {
        if IsIconic(h).as_bool() || GetWindowRect(h, &mut r).is_err() {
            return None;
        }
    }
    let (w, hh) = (r.right - r.left, r.bottom - r.top);
    (w > 80 && hh > 60).then_some((r.left, r.top, w, hh))
}

/// o retângulo de uma janela (título parcial) ou da janela em primeiro plano
pub(crate) fn rect_da_janela(titulo: Option<&str>) -> Option<(i32, i32, i32, i32)> {
    let hwnd = match titulo {
        Some(t) => nova_drive::uia::achar_janela(t).map(|h| h.0 as isize)?,
        None => {
            use comum::windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
            let h = unsafe { GetForegroundWindow() };
            if h.0.is_null() {
                return None;
            }
            h.0 as isize
        }
    };
    rect_janela(hwnd)
}

fn tela_virtual() -> (i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

fn recorta(r: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (vx, vy, vw, vh) = tela_virtual();
    let x0 = r.0.max(vx);
    let y0 = r.1.max(vy);
    let x1 = (r.0 + r.2).min(vx + vw);
    let y1 = (r.1 + r.3).min(vy + vh);
    (x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

/// guarda uma leitura já feita (o drive_see aproveita a dele: achar por texto logo depois não repete o OCR)
pub(crate) fn guardar_mapa(linhas: &[OcrLinha], fg: &str, tela: (i32, i32, i32, i32)) {
    let ts = agora_ms();
    *mapa_slot().lock().unwrap() = Some(Mapa { ts, fg: fg.to_string(), linhas: linhas.to_vec(), tela });
}

/// o mapa da tela inteira (o desktop virtual), do cache se for recente
fn mapa_atual(forcar: bool) -> Option<Mapa> {
    let agora = agora_ms();
    if !forcar {
        if let Some(m) = mapa_slot().lock().unwrap().as_ref() {
            if agora.saturating_sub(m.ts) < 1500 {
                return Some(m.clone());
            }
        }
    }
    garante_com();
    let b = captura_bruta(None).ok()?;
    let linhas = ocr_bgra(&b.px, b.w, b.h, b.x, b.y);
    let (fg, _, _, _) = frente();
    let m = Mapa { ts: agora_ms(), fg, linhas, tela: (b.x, b.y, b.w as i32, b.h as i32) };
    *mapa_slot().lock().unwrap() = Some(m.clone());
    Some(m)
}

/// as linhas da tela que casam com o texto, na ordem em que aparecem (o OCR pode quebrar uma frase em duas linhas:
/// casar também a linha e a vizinha de baixo)
pub(crate) fn achar_ocr(alvo: &str) -> (Vec<OcrLinha>, String) {
    let a = normal(alvo);
    if a.is_empty() {
        return (Vec::new(), "cache".into());
    }
    let mut achadas: Vec<OcrLinha> = Vec::new();
    let mut fonte = "cache";
    if let Some(m) = mapa_atual(false) {
        achadas = casar(&m, &a);
    }
    if achadas.is_empty() {
        // o cache pode ser de uma região (drive_see com region) ou já antigo: uma leitura nova da tela inteira
        if let Some(m) = mapa_atual(true) {
            achadas = casar(&m, &a);
            fonte = "tela";
        }
    }
    (achadas, fonte.to_string())
}

fn casar(m: &Mapa, a: &str) -> Vec<OcrLinha> {
    let norm: Vec<String> = m.linhas.iter().map(|l| normal(&l.texto)).collect();
    let mut out: Vec<OcrLinha> = Vec::new();
    for (i, l) in m.linhas.iter().enumerate() {
        let n = &norm[i];
        if n.is_empty() {
            continue;
        }
        if n.contains(a) {
            out.push(l.clone());
            continue;
        }
        // a frase partida em duas linhas ("Enviar" + "mensagem")
        if let Some(prox) = norm.get(i + 1) {
            if format!("{n}{prox}").contains(a) {
                out.push(l.clone());
            }
        }
    }
    out
}

/// espera o texto aparecer (ou sumir) da tela, pelo OCR: para "depois de clicar, a página carregou?"
pub(crate) fn esperar_ocr(alvo: &str, aparecer: bool, segundos: u64) -> String {
    let fim = agora_ms() + segundos.clamp(1, 60) * 1000;
    let mut ultimo = String::new();
    let mut tentativas = 0u32;
    loop {
        if sem_foco() {
            return "the screen is locked or has no foreground window: OCR cannot see anything right now".into();
        }
        let (achadas, _) = achar_ocr(alvo);
        let tem = !achadas.is_empty();
        tentativas += 1;
        if tem == aparecer {
            return if aparecer {
                let l = &achadas[0];
                format!("'{alvo}' is on screen at {},{} (center {},{}), after {}s", l.x, l.y, l.x + l.w / 2, l.y + l.h / 2, tentativas)
            } else {
                format!("'{alvo}' is gone from the screen, after {}s", tentativas)
            };
        }
        if agora_ms() >= fim {
            let (fg, _, _, _) = frente();
            let texto: String = mapa_atual(false).map(|m| m.linhas.iter().take(6).map(|l| l.texto.clone()).collect::<Vec<_>>().join(" | ")).unwrap_or_default();
            ultimo = format!(
                "'{alvo}' did not {} in {segundos}s (foreground=\"{fg}\"; screen text now: {})",
                if aparecer { "appear" } else { "disappear" },
                if texto.is_empty() { "(none)" } else { &texto }
            );
            return ultimo;
        }
        std::thread::sleep(Duration::from_millis(700));
    }
}

fn assinatura(px: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (gw, gh) = (24u32, 14u32);
    let mut sig = vec![0u8; (gw * gh) as usize];
    if w == 0 || h == 0 {
        return sig;
    }
    for gy in 0..gh {
        let sy = ((gy as u64 * h as u64) / gh as u64) as usize;
        for gx in 0..gw {
            let sx = ((gx as u64 * w as u64) / gw as u64) as usize;
            let i = (sy * w as usize + sx) * 4;
            if i + 2 < px.len() {
                sig[(gy * gw + gx) as usize] = ((px[i] as u32 * 3 + px[i + 1] as u32 * 6 + px[i + 2] as u32) / 10) as u8;
            }
        }
    }
    sig
}

fn sig_mudou(antes: &[u8], depois: &[u8]) -> bool {
    if antes.len() != depois.len() {
        return true;
    }
    let dif: u32 = antes.iter().zip(depois.iter()).map(|(a, c)| (*a as i32 - *c as i32).unsigned_abs()).sum();
    dif / depois.len().max(1) as u32 >= 4 || dif > 600
}

static ULTIMA_SIG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// a observação que fecha o ciclo (System 1 conferindo o System 2): o que está na tela agora, se mudou desde a última
/// ação, o texto visível e onde foi o ponteiro. Vai junto da saída de cada drive_act, sem o modelo pedir.
pub(crate) fn observacao(linhas_max: usize) -> String {
    garante_com();
    // a janela da frente é o que importa: recortada, o OCR é rápido e o texto é o do app em uso
    let regiao = rect_da_janela(None).map(recorta).filter(|r| r.2 > 120 && r.3 > 100);
    let Some(b) = captura_bruta(regiao).ok() else { return String::new() };
    let sig = assinatura(&b.px, b.w, b.h);
    let mudou = {
        let mut antes = ULTIMA_SIG.lock().unwrap();
        let m = antes.is_empty() || sig_mudou(&antes, &sig);
        *antes = sig;
        m
    };
    let linhas = ocr_bgra(&b.px, b.w, b.h, b.x, b.y);
    let (fg, proc_, mx, my) = frente();
    let mut s = format!(
        "screen now: foreground=\"{fg}\" ({proc_}) cursor={mx},{my} changed={}",
        if mudou { "yes" } else { "no" }
    );
    if linhas.is_empty() {
        if quase_preta(&b.px, b.w, b.h) {
            s.push_str("; the screen is black (session locked or display off)");
        } else {
            s.push_str("; no text recognized (use drive_see for the image)");
        }
    } else {
        s.push_str("; visible text:");
        let mut vistos: Vec<String> = Vec::new();
        for l in linhas.iter().take(linhas_max.max(1) * 3) {
            let t = espera(&l.texto);
            if t.is_empty() || vistos.last() == Some(&t) {
                continue;
            }
            s.push_str(&format!("\n- {} [{}]", t, if l.h > 0 { format!("{},{}", l.x + l.w / 2, l.y + l.h / 2) } else { format!("{},{}", l.x, l.y) }));
            vistos.push(t);
            if vistos.len() >= linhas_max.max(1) {
                break;
            }
        }
        if linhas.len() > vistos.len() {
            s.push_str(&format!("\n(+{} more lines)", linhas.len() - vistos.len()));
        }
    }
    s
}

// ---- observador ambiente (System 1) + histórico de ações
#[derive(Clone)]
struct Obs {
    ts: u64,
    fg: String,
    proc_: String,
    cursor: (i32, i32),
    w: u32,
    h: u32,
    mudou: bool,
    ocr: String,
    jpg: String,
}

fn obs_q() -> &'static Mutex<VecDeque<Obs>> {
    static Q: OnceLock<Mutex<VecDeque<Obs>>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(VecDeque::new()))
}
fn acoes_q() -> &'static Mutex<VecDeque<(u64, String)>> {
    static Q: OnceLock<Mutex<VecDeque<(u64, String)>>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(VecDeque::new()))
}
/// até quando o observador continua amostrando a tela (ms epoch); 0 = parado
static ATIVO_ATE: AtomicU64 = AtomicU64::new(0);
static VIGIA: OnceLock<()> = OnceLock::new();

/// marca que o assistente está ativo (pergunta, passo de agente, ação): o observador ambiente passa a amostrar a tela
pub(crate) fn tocar_atividade() {
    ATIVO_ATE.store(agora_ms() + 180_000, Ordering::Relaxed);
    VIGIA.get_or_init(|| {
        std::thread::spawn(|| {
            garante_com();
            let mut anterior: Vec<u8> = Vec::new();
            let mut ultimo_ocr = 0u64;
            let mut ultimo_heartbeat = 0u64;
            loop {
                std::thread::sleep(Duration::from_millis(1400));
                let agora = agora_ms();
                if agora > ATIVO_ATE.load(Ordering::Relaxed) {
                    anterior.clear();
                    continue;
                }
                if sem_foco() {
                    continue; // tela bloqueada/desktop seguro: não há o que observar (e o BitBlt volta preto)
                }
                let Ok(b) = captura_bruta(None) else { continue };
                // assinatura de brilho 24x14 para detectar mudança sem OCR/JPEG a todo instante
                let (gw, gh) = (24u32, 14u32);
                let mut sig = vec![0u8; (gw * gh) as usize];
                for gy in 0..gh {
                    let sy = ((gy as u64 * b.h as u64) / gh as u64) as usize;
                    for gx in 0..gw {
                        let sx = ((gx as u64 * b.w as u64) / gw as u64) as usize;
                        let i = (sy * b.w as usize + sx) * 4;
                        sig[(gy * gw + gx) as usize] = ((b.px[i] as u32 * 3 + b.px[i + 1] as u32 * 6 + b.px[i + 2] as u32) / 10) as u8;
                    }
                }
                let mudou = if anterior.len() != sig.len() {
                    true
                } else {
                    let dif: u32 = sig.iter().zip(anterior.iter()).map(|(a, c)| (*a as i32 - *c as i32).unsigned_abs()).sum();
                    dif / sig.len().max(1) as u32 >= 4 || dif > 600
                };
                if !mudou && agora.saturating_sub(ultimo_heartbeat) < 15_000 {
                    continue;
                }
                anterior = sig;
                ultimo_heartbeat = agora;
                let com_ocr = mudou && agora.saturating_sub(ultimo_ocr) >= 2800;
                if com_ocr {
                    ultimo_ocr = agora;
                }
                let (fg, proc_, mx, my) = frente();
                let linhas = if com_ocr { ocr_bgra(&b.px, b.w, b.h, b.x, b.y) } else { Vec::new() };
                let ocr: String = linhas.iter().map(|l| format!("{} {}", l.texto, "")).collect::<Vec<_>>().join(" ").chars().take(2500).collect();
                let jpg = if com_ocr {
                    let (red, lw, lh) = reduzir(&b.px, b.w, b.h, 960);
                    let bgr = para_bgr24(&red, lw, lh);
                    let pasta = pasta_visao();
                    let caminho = pasta.join(format!("obs-{}.jpg", agora));
                    if let Ok(j) = jpeg_wic(&bgr, lw, lh) {
                        let _ = std::fs::write(&caminho, &j);
                        caminho.to_string_lossy().into_owned()
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };
                let mut q = obs_q().lock().unwrap();
                q.push_back(Obs { ts: agora, fg, proc_, cursor: (mx, my), w: b.w, h: b.h, mudou, ocr, jpg });
                while q.len() > 12 {
                    if let Some(old) = q.pop_front() {
                        // limpa os JPEGs antigos do disco
                        if !old.jpg.is_empty() {
                            let _ = std::fs::remove_file(&old.jpg);
                        }
                    }
                }
            }
        });
    });
}

/// registra uma ação executada (para o drive_recall)
pub(crate) fn registra_acao(descricao: &str) {
    let agora = agora_ms();
    let mut q = acoes_q().lock().unwrap();
    q.push_back((agora, descricao.chars().take(260).collect()));
    while q.len() > 24 {
        q.pop_front();
    }
    ATIVO_ATE.store(agora + 180_000, Ordering::Relaxed);
}

// ---- base64 (para o data URL do modelo com visão)
pub(crate) fn base64(dados: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(dados.len().div_ceil(3) * 4);
    for c in dados.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if c.len() > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}

fn pasta_visao() -> std::path::PathBuf {
    let p = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("visao");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// ferramenta drive_see: olha a tela agora (OCR com caixas + JPEG; a imagem vai junto quando o modelo aceita visão)
pub(crate) fn ferramenta_see(args: &str) -> Ver {
    tocar_atividade();
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    // region=[x,y,w,h] ou window=<título>: a janela do app em uso (menos ruído, OCR mais rápido)
    let regiao = match v.get("region").and_then(|r| r.as_array()).filter(|a| a.len() == 4) {
        Some(a) => Some((a[0].as_i64().unwrap_or(0) as i32, a[1].as_i64().unwrap_or(0) as i32, a[2].as_i64().unwrap_or(0) as i32, a[3].as_i64().unwrap_or(0) as i32)),
        None => v
            .get("window")
            .and_then(|x| x.as_str())
            .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("foreground"))
            .and_then(|t| rect_da_janela(Some(t)))
            .or_else(|| v.get("window").and_then(|x| x.as_str()).filter(|t| t.eq_ignore_ascii_case("foreground")).and_then(|_| rect_da_janela(None))),
    };
    let max_w = v.get("max_width").and_then(|x| x.as_i64()).unwrap_or(1280).clamp(320, 1920) as u32;
    let com_ocr = v.get("ocr").and_then(|x| x.as_bool()).unwrap_or(true);
    let o = match olhar(regiao, max_w, com_ocr) {
        Ok(o) => o,
        Err(e) => return Ver { texto: format!("ERROR: could not capture the screen: {e}"), imagem: None },
    };
    let (fg, proc_, mx, my) = frente();
    let caminho = pasta_visao().join("ultima.jpg");
    let _ = std::fs::write(&caminho, &o.jpeg);
    let mut t = format!(
        "screenshot={} image={}x{} region={},{},{}x{} screen={}x{} virtual_origin={},{} cursor={},{} foreground=\"{}\" ({}).\n",
        caminho.to_string_lossy(),
        o.lw,
        o.lh,
        o.bruta.x,
        o.bruta.y,
        o.bruta.w,
        o.bruta.h,
        o.bruta.sw,
        o.bruta.sh,
        o.bruta.vx,
        o.bruta.vy,
        mx,
        my,
        fg,
        proc_
    );
    // registra a observação no histórico ambiente (datado de agora, texto completo)
    {
        let mut q = obs_q().lock().unwrap();
        q.push_back(Obs {
            ts: agora_ms(),
            fg: fg.clone(),
            proc_: proc_.clone(),
            cursor: (mx, my),
            w: o.bruta.w,
            h: o.bruta.h,
            mudou: true,
            ocr: o.linhas.iter().map(|l| l.texto.clone()).collect::<Vec<_>>().join(" "),
            jpg: caminho.to_string_lossy().into_owned(),
        });
        while q.len() > 12 {
            q.pop_front();
        }
    }
    registra_acao(&format!("drive_see {}x{} foreground=\"{}\" ocr_lines={}", o.lw, o.lh, fg, o.linhas.len()));
    if com_ocr {
        // a leitura fica guardada: drive_find/drive_act por texto usam estas caixas sem repetir o OCR
        guardar_mapa(&o.linhas, &fg, (o.bruta.x, o.bruta.y, o.bruta.w as i32, o.bruta.h as i32));
        if o.linhas.is_empty() {
            if quase_preta(&o.bruta.px, o.bruta.w, o.bruta.h) {
                t.push_str("OCR: the screen is black (session locked or display off) — nothing can be read or clicked right now\n");
            } else {
                t.push_str("OCR: (no text recognized; use the screenshot image or drive_tree)\n");
            }
        } else {
            t.push_str("OCR lines (screen pixels x,y,w,h; click center = x+w/2, y+h/2; drive_act target=... can click any of them):\n");
            let mut n = 0;
            for l in &o.linhas {
                if n >= 180 || t.chars().count() > 9000 {
                    t.push_str("... (more lines omitted; pass region=[x,y,w,h] to zoom in)\n");
                    break;
                }
                t.push_str(&format!("[{},{}, {},{}] {}\n", l.x, l.y, l.w, l.h, espera(&l.texto)));
                n += 1;
            }
        }
    }
    let imagem = Some((base64(&o.jpeg), o.lw, o.lh));
    Ver { texto: t, imagem }
}

/// ferramenta drive_recall: o que passou na tela e o que o assistente fez (com index, devolve o OCR inteiro de uma observação)
pub(crate) fn ferramenta_recall(args: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    let limit = v.get("limit").and_then(|x| x.as_i64()).unwrap_or(8).clamp(1, 12) as usize;
    let index = v.get("index").and_then(|x| x.as_i64());
    let mostrar_acoes = v.get("actions").and_then(|x| x.as_bool()).unwrap_or(true);
    let agora = agora_ms();
    let q = obs_q().lock().unwrap();
    let mut s = String::new();
    if let Some(i) = index {
        let n = q.len();
        let pos = if i < 0 { n as i64 + i } else { i };
        if pos < 0 || pos as usize >= n {
            s.push_str(&format!("no observation at index {i} (have {n})\n"));
        } else {
            let o = &q[pos as usize];
            s.push_str(&format!(
                "observation #{pos} ({}s ago) foreground=\"{}\" ({}) cursor={},{} size={}x{} image={}\nOCR:\n{}\n",
                (agora.saturating_sub(o.ts)) / 1000,
                o.fg,
                o.proc_,
                o.cursor.0,
                o.cursor.1,
                o.w,
                o.h,
                o.jpg,
                o.ocr
            ));
        }
    } else {
        if q.is_empty() {
            s.push_str("no ambient observations yet (they start once the assistant is active)\n");
        } else {
            s.push_str(&format!("ambient observations (oldest first, {} total):\n", q.len()));
            let start = q.len().saturating_sub(limit);
            for (i, o) in q.iter().enumerate().skip(start) {
                let resumo: String = o.ocr.chars().take(220).collect();
                s.push_str(&format!(
                    "- #{i} [{}s ago] foreground=\"{}\" ({}) cursor={},{} changed={} image={}{}\n",
                    (agora.saturating_sub(o.ts)) / 1000,
                    o.fg,
                    o.proc_,
                    o.cursor.0,
                    o.cursor.1,
                    if o.mudou { "yes" } else { "no" },
                    if o.jpg.is_empty() { "(none)" } else { &o.jpg },
                    if resumo.is_empty() { String::new() } else { format!(" ocr=\"{resumo}\"") }
                ));
            }
            s.push_str("(pass index=N for the full OCR of an observation)\n");
        }
    }
    drop(q);
    if mostrar_acoes {
        let a = acoes_q().lock().unwrap();
        if !a.is_empty() {
            s.push_str("\nrecent actions (oldest first):\n");
            for (ts, d) in a.iter().rev().take(12).rev() {
                s.push_str(&format!("- [{}s ago] {}\n", agora.saturating_sub(*ts) / 1000, d));
            }
        }
    }
    s
}

/// --teste-visao=<arquivo>[|palavra]: tira uma captura real, grava o texto (OCR com caixas) no arquivo e, com a
/// palavra, confere se o mapa do OCR a acha (e em que ponto da tela)
pub(crate) fn teste(saida: &str) -> i32 {
    let (arquivo, palavra) = saida.split_once('|').unwrap_or((saida, ""));
    let v = ferramenta_see("{\"max_width\":960}");
    let ok = v.texto.starts_with("screenshot=");
    let mut out = v.texto;
    if !palavra.is_empty() {
        let (achadas, fonte) = achar_ocr(palavra);
        out.push_str(&format!("\nFIND \"{palavra}\" ({fonte}): {} match(es)\n", achadas.len()));
        for l in achadas.iter().take(6) {
            out.push_str(&format!("center {},{}  \"{}\"\n", l.x + l.w / 2, l.y + l.h / 2, espera(&l.texto)));
        }
        out.push_str(&format!("\nOBSERVATION:\n{}\n", observacao(6)));
    }
    let _ = std::fs::write(arquivo, &out);
    if ok { 0 } else { 1 }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn base64_confere() {
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"abc"), "YWJj");
    }
    #[test]
    fn normal_casa_texto_chines_do_ocr() {
        assert_eq!(normal("文 件 编 辑"), "文件编辑");
        assert_eq!(normal("Send"), "send");
        assert_eq!(normal("Ação Rápida!"), "acaorapida");
    }
    #[test]
    fn casar_acha_texto_no_mapa_e_frase_partida_em_duas_linhas() {
        let m = Mapa {
            ts: 0,
            fg: String::new(),
            tela: (0, 0, 100, 100),
            linhas: vec![
                OcrLinha { x: 10, y: 20, w: 30, h: 12, texto: "文 件 编 辑".into() },
                OcrLinha { x: 50, y: 60, w: 40, h: 12, texto: "Enviar".into() },
                OcrLinha { x: 50, y: 74, w: 40, h: 12, texto: "mensagem".into() },
            ],
        };
        let r = casar(&m, &normal("文件"));
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].x, r[0].y), (10, 20));
        let r2 = casar(&m, &normal("enviar mensagem"));
        assert_eq!(r2.len(), 1);
        assert_eq!(r2[0].y, 60);
        assert!(casar(&m, &normal("nada disso")).is_empty());
    }
}
