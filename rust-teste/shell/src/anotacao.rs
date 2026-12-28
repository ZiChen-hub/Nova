//! 屏幕标注/教学浮层（SayHand annotate 思路）：在屏幕上画圈、框、箭头、线、文字，跟随点击穿透不抢焦点。
//! 工具调用：mark(annotate/draw) 添加标注并显示；clear_marks 清空。标注 25 秒后自动消失。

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
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::ui;

const TIMER_EXPIRA: usize = 0x5A17;
const TIMER_PONTEIRO: usize = 0x5A18;
const EXPIRE_MS: u32 = 25_000;
const PONTEIRO_MS: u32 = 2500;
const MAX_MARCAS: usize = 60;

fn ponteiro() -> &'static Mutex<Option<(i32, i32)>> {
    static P: OnceLock<Mutex<Option<(i32, i32)>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(None))
}

/// 自绘私有指针（SayHand pointer 思路）：不移动/不隐藏系统指针，只在目标位置画一个醒目的环，2.5 秒后淡出
pub(crate) fn mostrar_ponteiro(x: i32, y: i32) {
    if let Ok(mut p) = ponteiro().lock() {
        *p = Some((x, y));
    }
    crate::shell::na_interface(Box::new(redesenha));
}

/// 滚动页面时让已有标注跟着内容移动（近似 SayHand track）
pub(crate) fn rolar_marcas(dx: f32, dy: f32) {
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    let mut mudou = false;
    if let Ok(mut g) = marcas().lock() {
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

unsafe extern "system" fn expirou_ponteiro(_: HWND, _: u32, _: usize, _: u32) {
    if let Ok(mut p) = ponteiro().lock() {
        *p = None;
    }
    redesenha();
}

#[derive(Clone, Debug, Default)]
struct Marca {
    tipo: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    to_x: f32,
    to_y: f32,
    texto: String,
}

fn marcas() -> &'static Mutex<Vec<Marca>> {
    static M: OnceLock<Mutex<Vec<Marca>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(Vec::new()))
}

fn janela() -> &'static AtomicIsize {
    static H: OnceLock<AtomicIsize> = OnceLock::new();
    H.get_or_init(|| AtomicIsize::new(0))
}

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
    if let Ok(mut g) = marcas().lock() {
        g.clear();
    }
    let h = janela().load(Ordering::SeqCst);
    if h != 0 {
        let _ = ShowWindow(HWND(h as *mut core::ffi::c_void), SW_HIDE);
    }
    let _ = KillTimer(None, TIMER_PONTEIRO);
}

fn num(v: &serde_json::Value, k: &str) -> f32 {
    v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32
}

/// 解析并显示标注：items 里每项 {type:"circle|rect|arrow|line|text|box", x,y,w,h, to_x,to_y, text}
pub(crate) fn ferramenta_mark(args: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    let arr = v
        .get("items")
        .and_then(|x| x.as_array())
        .cloned()
        .or_else(|| v.as_array().cloned())
        .unwrap_or_default();
    if arr.is_empty() {
        // 单个对象也接受
        if v.get("type").is_some() {
            let mut m = Marca { tipo: v.get("type").and_then(|x| x.as_str()).unwrap_or("circle").to_lowercase(), ..Default::default() };
            m.x = num(&v, "x");
            m.y = num(&v, "y");
            m.w = num(&v, "w").max(1.0);
            m.h = num(&v, "h").max(1.0);
            m.to_x = num(&v, "to_x").max(num(&v, "toX"));
            m.to_y = num(&v, "to_y").max(num(&v, "toY"));
            m.texto = v.get("text").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if let Ok(mut g) = marcas().lock() {
                if g.len() >= MAX_MARCAS {
                    g.remove(0);
                }
                g.push(m);
            }
            crate::shell::na_interface(Box::new(redesenha));
            return "marked 1 item on screen".into();
        }
        return "ERROR: mark needs items:[{type,x,y,w,h,to_x,to_y,text}]".into();
    }
    let mut novos = Vec::new();
    for it in arr.iter().take(MAX_MARCAS) {
        let mut m = Marca { tipo: it.get("type").and_then(|x| x.as_str()).unwrap_or("circle").to_lowercase(), ..Default::default() };
        m.x = num(it, "x");
        m.y = num(it, "y");
        m.w = num(it, "w").max(1.0);
        m.h = num(it, "h").max(1.0);
        m.to_x = it.get("to_x").and_then(|x| x.as_f64()).map(|x| x as f32).unwrap_or_else(|| num(it, "toX"));
        m.to_y = it.get("to_y").and_then(|x| x.as_f64()).map(|x| x as f32).unwrap_or_else(|| num(it, "toY"));
        m.texto = it.get("text").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if m.tipo == "text" && m.texto.trim().is_empty() {
            continue;
        }
        novos.push(m);
    }
    let n = novos.len();
    if n == 0 {
        return "ERROR: no valid marks".into();
    }
    if let Ok(mut g) = marcas().lock() {
        g.extend(novos);
        while g.len() > MAX_MARCAS {
            g.remove(0);
        }
    }
    crate::shell::na_interface(Box::new(redesenha));
    crate::log!("live: 屏幕标注 {n} 项（SayHand annotate）");
    format!("marked {n} item(s) on screen; use clear_marks to remove")
}

pub(crate) fn ferramenta_clear_marks() -> String {
    if let Ok(mut g) = marcas().lock() {
        g.clear();
    }
    if let Ok(mut p) = ponteiro().lock() {
        *p = None;
    }
    crate::shell::na_interface(Box::new(esconde));
    "cleared screen marks".into()
}

fn esconde() {
    unsafe {
        let _ = KillTimer(None, TIMER_EXPIRA);
        let _ = KillTimer(None, TIMER_PONTEIRO);
        let h = janela().load(Ordering::SeqCst);
        if h != 0 {
            let _ = ShowWindow(HWND(h as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}

/// 在 UI 线程重画标注层（含自绘指针）
fn redesenha() {
    let list: Vec<Marca> = marcas().lock().map(|g| g.clone()).unwrap_or_default();
    let pon = ponteiro().lock().map(|g| *g).unwrap_or(None);
    if list.is_empty() && pon.is_none() {
        esconde();
        return;
    }
    unsafe {
        let mut h = janela().load(Ordering::SeqCst);
        if h == 0 {
            let Ok(hi) = GetModuleHandleW(None) else { return };
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi.into(), lpszClassName: w!("NovaAnotar"), ..Default::default() });
            let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST;
            let wnd = CreateWindowExW(ex, w!("NovaAnotar"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
            if wnd.0.is_null() {
                return;
            }
            h = wnd.0 as isize;
            janela().store(h, Ordering::SeqCst);
        }
        let wnd = HWND(h as *mut core::ffi::c_void);
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let screen = GetDC(None);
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
                let tf = cjk::format(ui::dw(), &ui::family(), DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, 20.0, "").map(|t| {
                    let _ = comum::cjk::quebrar(&t, DWRITE_WORD_WRAPPING_NO_WRAP);
                    let _ = t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    t
                });
                for m in &list {
                    let x = m.x - vx as f32;
                    let y = m.y - vy as f32;
                    let tx = m.to_x - vx as f32;
                    let ty = m.to_y - vy as f32;
                    let cor = col(1.0, 0.22, 0.15, 0.96);
                    let cor2 = col(1.0, 0.86, 0.2, 0.96);
                    let Ok(brush) = rt.CreateSolidColorBrush(&cor, None) else { continue };
                    let _ = brush.SetColor(&cor);
                    match m.tipo.as_str() {
                        "circle" | "ellipse" | "oval" => {
                            let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: x + m.w / 2.0, y: y + m.h / 2.0 }, radiusX: (m.w / 2.0).max(1.0), radiusY: (m.h / 2.0).max(1.0) };
                            let _ = brush.SetColor(&col(1.0, 0.3, 0.2, 0.18));
                            rt.FillEllipse(&e, &brush);
                            let _ = brush.SetColor(&cor);
                            rt.DrawEllipse(&e, &brush, 3.5, None);
                        }
                        "rect" | "box" | "highlight" => {
                            let r = rf(x, y, x + m.w, y + m.h);
                            let rr = rr(r, 8.0, 8.0);
                            let _ = brush.SetColor(&col(1.0, 0.86, 0.2, 0.20));
                            rt.FillRoundedRectangle(&rr, &brush);
                            let _ = brush.SetColor(&cor2);
                            rt.DrawRoundedRectangle(&rr, &brush, 3.0, None);
                        }
                        "arrow" | "line" => {
                            let _ = brush.SetColor(&cor);
                            rt.DrawLine(D2D_POINT_2F { x, y }, D2D_POINT_2F { x: tx, y: ty }, &brush, 3.5, None);
                            if m.tipo == "arrow" {
                                let ang = (ty - y).atan2(tx - x);
                                let len = 16.0;
                                for d in [ang + 2.6, ang - 2.6] {
                                    rt.DrawLine(D2D_POINT_2F { x: tx, y: ty }, D2D_POINT_2F { x: tx + len * d.cos(), y: ty + len * d.sin() }, &brush, 3.5, None);
                                }
                            }
                        }
                        "text" | "label" => {
                            if let Some(tf) = &tf {
                                let texto = w(&m.texto);
                                let mut lay = None;
                                // 估算气泡宽度
                                let mut tw = (m.texto.chars().count() as f32 * 21.0 + 18.0).clamp(40.0, 460.0);
                                if let Ok(l) = ui::dw().CreateTextLayout(&texto, tf, 440.0, 40.0) {
                                    let mut tm = DWRITE_TEXT_METRICS::default();
                                    let _ = l.GetMetrics(&mut tm);
                                    tw = tm.widthIncludingTrailingWhitespace + 18.0;
                                    lay = Some(l);
                                }
                                let bx = x;
                                let by = y - 30.0;
                                let r = rf(bx, by, bx + tw, by + 34.0);
                                let _ = brush.SetColor(&col(0.08, 0.08, 0.10, 0.92));
                                rt.FillRoundedRectangle(&rr(r, 8.0, 8.0), &brush);
                                let _ = brush.SetColor(&col(1.0, 0.88, 0.25, 1.0));
                                rt.DrawRoundedRectangle(&rr(r, 8.0, 8.0), &brush, 2.0, None);
                                let _ = brush.SetColor(&col(1.0, 0.97, 0.85, 1.0));
                                rt.DrawText(&texto, tf, &rf(bx + 9.0, by + 4.0, bx + tw - 6.0, by + 32.0), &brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                                let _ = lay;
                            }
                        }
                        _ => {
                            // 默认按圈处理
                            let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: x + m.w / 2.0, y: y + m.h / 2.0 }, radiusX: (m.w / 2.0).max(1.0), radiusY: (m.h / 2.0).max(1.0) };
                            rt.DrawEllipse(&e, &brush, 3.5, None);
                        }
                    }
                }
                // 自绘私有指针环（不隐藏系统光标）：外圈红/黄双环 + 中心点
                if let Some((px, py)) = pon {
                    if let Ok(brush) = rt.CreateSolidColorBrush(&col(1.0, 0.92, 0.25, 0.95), None) {
                        let p = D2D_POINT_2F { x: (px - vx) as f32, y: (py - vy) as f32 };
                        let e_out = D2D1_ELLIPSE { point: p, radiusX: 18.0, radiusY: 18.0 };
                        rt.DrawEllipse(&e_out, &brush, 3.0, None);
                        let _ = brush.SetColor(&col(1.0, 0.15, 0.1, 0.95));
                        let e_mid = D2D1_ELLIPSE { point: p, radiusX: 10.0, radiusY: 10.0 };
                        rt.DrawEllipse(&e_mid, &brush, 2.5, None);
                        let _ = brush.SetColor(&col(1.0, 1.0, 1.0, 0.98));
                        let e_dot = D2D1_ELLIPSE { point: p, radiusX: 3.2, radiusY: 3.2 };
                        rt.FillEllipse(&e_dot, &brush);
                    }
                }
                let _ = rt.EndDraw(None, None);
            }
        }
        let (dst, src, sz) = (POINT { x: vx, y: vy }, POINT { x: 0, y: 0 }, SIZE { cx: vw, cy: vh });
        let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
        let _ = UpdateLayeredWindow(wnd, screen, Some(&dst), Some(&sz), mem, Some(&src), COLORREF(0), Some(&bf), ULW_ALPHA);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        let _ = SetWindowPos(wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = KillTimer(None, TIMER_EXPIRA);
        if !list.is_empty() {
            let _ = SetTimer(None, TIMER_EXPIRA, EXPIRE_MS, Some(expirou));
        }
        let _ = KillTimer(None, TIMER_PONTEIRO);
        if pon.is_some() {
            let _ = SetTimer(None, TIMER_PONTEIRO, PONTEIRO_MS, Some(expirou_ponteiro));
        }
    }
}
