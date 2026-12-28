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

fn num_any(v: &serde_json::Value, chaves: &[&str]) -> Option<f32> {
    chaves.iter().find_map(|k| v.get(*k).and_then(|x| x.as_f64()).map(|x| x as f32))
}

fn parse_marca(v: &serde_json::Value) -> std::result::Result<Marca, String> {
    let tipo = v.get("type").and_then(|x| x.as_str()).unwrap_or("circle").to_lowercase();
    let mut texto = v.get("text").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    if texto.is_empty() {
        texto = v.get("label").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    }
    let target_field = v.get("target").and_then(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let to_x = num_any(v, &["to_x", "toX", "x2"]);
    let to_y = num_any(v, &["to_y", "toY", "y2"]);
    let x = num_any(v, &["x"]);
    let y = num_any(v, &["y"]);
    let mut w = num_any(v, &["w", "width"]);
    let mut h = num_any(v, &["h", "height"]);
    let (mut mx, mut my);
    if let Some(r) = num_any(v, &["r", "radius"]) {
        mx = x.unwrap_or(0.0) - r;
        my = y.unwrap_or(0.0) - r;
        w = Some(2.0 * r);
        h = Some(2.0 * r);
    } else {
        mx = x.unwrap_or(0.0);
        my = y.unwrap_or(0.0);
    }
    let mut mw = w.unwrap_or(0.0);
    let mut mh = h.unwrap_or(0.0);
    let e_caixa = matches!(tipo.as_str(), "circle" | "ellipse" | "oval" | "rect" | "box" | "highlight");
    let e_linha = matches!(tipo.as_str(), "arrow" | "line");
    let e_texto = matches!(tipo.as_str(), "text" | "label");

    // 语义定位：模型常把目标名放在 text 里（尤其是指向图标的箭头），我门直接在真实屏幕上找，
    // 绝不直接相信模型猜的坐标（之前“指一下网易云音乐”画错位置就是猜坐标）。
    let mut alvo: Option<String> = target_field.clone();
    if alvo.is_none() && !e_texto && !texto.is_empty() {
        let sem_coord = x.is_none() || y.is_none() || w.is_none() || h.is_none();
        let sem_to = to_x.is_none() && to_y.is_none();
        if (e_linha && sem_to) || sem_coord || (x.unwrap_or(0.0) == 0.0 && y.unwrap_or(0.0) == 0.0 && (mw <= 1.0 || mh <= 1.0)) {
            alvo = Some(texto.clone());
        }
    }
    let mut resolvido = false;
    let mut fonte = String::new();
    if let Some(a) = &alvo {
        match crate::drive::caixa_por_texto(a) {
            Some((bx, by, bw, bh, src)) => {
                mx = bx as f32;
                my = by as f32;
                mw = bw as f32;
                mh = bh as f32;
                resolvido = true;
                fonte = src;
            }
            None => {
                if target_field.is_some() {
                    return Err(format!("target '{a}' not found on screen; call see or zoom first, or pass exact coordinates from see"));
                }
                // 模型给的是 text 标签且自带坐标：可能只是想在文字旁写标签；如果坐标离谱则报错
                if e_linha && to_x.is_none() && to_y.is_none() && (mw <= 1.0 || mh <= 1.0) {
                    return Err(format!("could not locate '{a}' on screen; call see/zoom first or pass target='visible text'"));
                }
            }
        }
    }

    let mut txt_final = to_x;
    let mut txt_final_y = to_y;
    if e_linha {
        if txt_final.is_none() || txt_final_y.is_none() {
            // 没有给终点：把 x,y,w,h 当作目标框，从左上外侧画箭头指向中心
            if mw <= 1.0 || mh <= 1.0 {
                if x.is_some() && y.is_some() {
                    // 只给了一个点：围绕它做一个小目标框
                    mx = x.unwrap() - 22.0;
                    my = y.unwrap() - 14.0;
                    mw = 44.0;
                    mh = 28.0;
                } else {
                    return Err("arrow/line needs to_x/to_y or a target box (x,y,w,h) or target='visible text'".into());
                }
            }
            let cx = mx + mw / 2.0;
            let cy = my + mh / 2.0;
            txt_final = Some(cx);
            txt_final_y = Some(cy);
            mx = (cx - mw / 2.0 - 90.0).max(2.0);
            my = (cy - mh / 2.0 - 70.0).max(2.0);
            mw = 0.0;
            mh = 0.0;
        } else if x.is_none() || y.is_none() {
            return Err("arrow/line with to_x/to_y needs start x,y".into());
        }
    } else if e_caixa {
        if mw <= 1.0 || mh <= 1.0 {
            return Err(format!("{tipo} needs x,y,w,width,h,height or target='visible text'"));
        }
        if resolvido {
            // 给命中框留一点边距，圈起来更明显
            mx -= 8.0;
            my -= 8.0;
            mw += 16.0;
            mh += 16.0;
        }
    } else if e_texto {
        if texto.trim().is_empty() {
            return Err("text annotation needs text".into());
        }
        if x.is_none() || y.is_none() {
            if let Some(a) = &alvo {
                // text + target：写在目标框上方
                // 这里已在前面解析出框（target_field 或 text）
                mx = mx;
                my = my;
            } else {
                return Err("text annotation needs x,y".into());
            }
        }
    }

    // 没经过语义定位的坐标标注：必须先调用过 see/zoom/find（防止模型凭空猜位置）
    if !resolvido && !e_texto && !crate::visao::olhou_recente(120_000) {
        return Err("you have not looked at the screen recently. Call see or zoom first and use the returned coordinates, or pass target='visible text' so I can locate it precisely.".into());
    }
    // 屏幕范围检查
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN) as f32;
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN) as f32;
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32;
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32;
        if mx < vx - 120.0 || my < vy - 120.0 || mx > vx + vw + 120.0 || my > vy + vh + 120.0 {
            return Err(format!("coordinates {mx:.0},{my:.0} are outside the screen ({}x{} at {:.0},{:.0})", vw, vh, vx, vy));
        }
    }
    let _ = fonte;
    Ok(Marca {
        tipo: tipo.clone(),
        x: mx,
        y: my,
        w: mw.max(0.0),
        h: mh.max(0.0),
        to_x: txt_final.unwrap_or(0.0),
        to_y: txt_final_y.unwrap_or(0.0),
        texto: if resolvido && matches!(tipo.as_str(), "arrow" | "line") && texto.trim().is_empty() { alvo.clone().unwrap_or_default() } else { texto },
    })
}

/// 解析并显示标注：items 里每项 {type:"circle|rect|arrow|line|text|box", x,y,w|width,h|height, to_x,to_y, target|text}
pub(crate) fn ferramenta_mark(args: &str) -> String {
    crate::log!("live: mark args={}", args.chars().take(500).collect::<String>());
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    let arr = v
        .get("items")
        .and_then(|x| x.as_array())
        .cloned()
        .or_else(|| v.as_array().cloned())
        .unwrap_or_default();
    let itens: Vec<serde_json::Value> = if arr.is_empty() {
        if v.get("type").is_some() || v.get("target").is_some() {
            vec![v.clone()]
        } else {
            vec![]
        }
    } else {
        arr.into_iter().take(MAX_MARCAS).collect()
    };
    if itens.is_empty() {
        return "ERROR: mark needs items:[{type:'circle|box|arrow|line|text', target:'visible text' OR x,y,w,h from see/zoom, to_x,to_y, text}]".into();
    }
    let mut novos = Vec::new();
    let mut erros = Vec::new();
    for it in &itens {
        match parse_marca(it) {
            Ok(m) => {
                crate::log!(
                    "live: mark -> {} x={:.0} y={:.0} w={:.0} h={:.0} to=({:.0},{:.0}) text=\"{}\"",
                    m.tipo,
                    m.x,
                    m.y,
                    m.w,
                    m.h,
                    m.to_x,
                    m.to_y,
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
    if let Ok(mut g) = marcas().lock() {
        g.extend(novos);
        while g.len() > MAX_MARCAS {
            g.remove(0);
        }
    }
    crate::shell::na_interface(Box::new(redesenha));
    crate::log!("live: 屏幕标注 {n} 项（SayHand annotate）");
    if erros.is_empty() {
        format!("marked {n} item(s) on screen; use clear_marks to remove")
    } else {
        format!("marked {n} item(s) on screen; skipped: {}", erros.join("; "))
    }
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
