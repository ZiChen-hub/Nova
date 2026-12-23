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
    let regiao = v.get("region").and_then(|r| r.as_array()).filter(|a| a.len() == 4).map(|a| {
        (a[0].as_i64().unwrap_or(0) as i32, a[1].as_i64().unwrap_or(0) as i32, a[2].as_i64().unwrap_or(0) as i32, a[3].as_i64().unwrap_or(0) as i32)
    });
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
        if o.linhas.is_empty() {
            t.push_str("OCR: (no text recognized; use the screenshot image or drive_tree)\n");
        } else {
            t.push_str("OCR lines (screen pixels x,y,w,h; click center = x+w/2, y+h/2):\n");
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

/// --teste-visao=<arquivo>: tira uma captura real e grava o texto (OCR com caixas) no arquivo; 0 se deu certo
pub(crate) fn teste(saida: &str) -> i32 {
    let v = ferramenta_see("{\"max_width\":960}");
    let ok = v.texto.starts_with("screenshot=");
    let _ = std::fs::write(saida, &v.texto);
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
}
