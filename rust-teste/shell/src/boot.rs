//! boot.cpp: a tela de inicialização do Mac (preto, maçã branca, barrinha de progresso), logo depois do login, cobrindo
//! todos os monitores por cima de tudo; some num esmaecimento revelando a mesa. Progresso real: partes do Shell →
//! Explorador pronto → apps de inicialização (CPU sossega). Mínimo 3 s, máximo 25 s. Ajuste boot (0 padrão, 1 logo depois
//! do login, sempre). Desenho em D2D próprio (fábrica multithread, numa thread só dela).
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::Dwm::DwmFlush;
use comum::windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::System::Diagnostics::ToolHelp::*;
use comum::windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use comum::windows::Win32::System::SystemInformation::GetTickCount64;
use comum::windows::Win32::System::Threading::*;
use comum::windows::Win32::UI::HiDpi::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::{anim, log, shell, ui};

static ON: AtomicBool = AtomicBool::new(false);
static SHELL_P: AtomicU32 = AtomicU32::new(0); // f32 em bits, 0..1 informado pelo principal
static SHELL_DONE: AtomicBool = AtomicBool::new(false);
static SKIP: AtomicBool = AtomicBool::new(false);
static PREVIEW: AtomicBool = AtomicBool::new(false);
static FRESH: AtomicBool = AtomicBool::new(false);

fn shell_p() -> f32 {
    f32::from_bits(SHELL_P.load(Ordering::Relaxed))
}
fn ft64(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}
/// quando o usuário entrou: criação do sihost.exe desta sessão; sem ele, desde o boot
fn seconds_since_logon() -> f64 {
    unsafe {
        let mut sess = 0;
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut sess);
        let mut best = 0u64;
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut pe).is_ok();
            while ok {
                if from_w(&pe.szExeFile).eq_ignore_ascii_case("sihost.exe") {
                    let mut s = 0;
                    let _ = ProcessIdToSessionId(pe.th32ProcessID, &mut s);
                    if s == sess {
                        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pe.th32ProcessID) {
                            let (mut c, mut e, mut k, mut u) = Default::default();
                            if GetProcessTimes(p, &mut c, &mut e, &mut k, &mut u).is_ok() {
                                best = ft64(c);
                            }
                            let _ = CloseHandle(p);
                        }
                    }
                }
                ok = Process32NextW(snap, &mut pe).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        if best == 0 {
            return GetTickCount64() as f64 / 1000.0;
        }
        let n = ft64(comum::windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime());
        if n > best {
            (n - best) as f64 / 1e7
        } else {
            0.0
        }
    }
}
/// uso total da CPU (0..1) desde a última chamada
fn cpu_busy(last: &mut (u64, u64, u64)) -> f32 {
    unsafe {
        let (mut i, mut k, mut u) = Default::default();
        if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_err() {
            return 0.0;
        }
        let (i, k, u) = (ft64(i), ft64(k), ft64(u));
        let (di, total) = (i - last.0, (k - last.1) + (u - last.2)); // o tempo do kernel já inclui o ocioso
        *last = (i, k, u);
        if total > 0 {
            1.0 - di as f32 / total as f32
        } else {
            0.0
        }
    }
}
unsafe extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_SETCURSOR => {
            SetCursor(None); // sem ponteiro, como no Mac
            LRESULT(1)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            SKIP.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            FillRect(HDC(w_.0 as *mut _), &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            LRESULT(1)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w_, l),
    }
}
/// a maçã e a barra em `rt` (tela w × h, escala k): maçã ~96 um pouco acima do centro, barra 220 × 6 ~145 abaixo dela
unsafe fn draw_on(rt: &ID2D1RenderTarget, ww: f32, hh: f32, k: f32, shown: f32, bar_a: f32, content: bool) {
    rt.Clear(Some(&col(0.0, 0.0, 0.0, 1.0)));
    if !content {
        return;
    }
    let Ok(br) = rt.CreateSolidColorBrush(&col(0.96, 0.96, 0.96, 1.0), None) else { return };
    let cy = hh / 2.0 - 40.0 * k;
    let lh = 96.0 * k;
    // Nova: a estrela própria no lugar da maçã
    let _ = comum::simbolo::draw_nova(rt, rf(ww / 2.0 - lh * 0.45, cy - lh / 2.0, ww / 2.0 + lh * 0.45, cy + lh / 2.0), &br.cast().unwrap());
    if bar_a > 0.0 {
        let (bw, bh) = (220.0 * k, (6.0 * k).round().max(5.0));
        let (bx, by) = ((ww / 2.0 - bw / 2.0).round(), (cy + 145.0 * k).round());
        let r = bh / 2.0;
        br.SetColor(&col(0.24, 0.24, 0.25, bar_a)); // trilho
        rt.FillRoundedRectangle(&comum::rr(rf(bx, by, bx + bw, by + bh), r, r), &br);
        br.SetColor(&col(0.96, 0.96, 0.96, bar_a));
        rt.FillRoundedRectangle(&comum::rr(rf(bx, by, bx + bh.max(bw * shown), by + bh), r, r), &br);
    }
}
struct Win {
    h: HWND,
    primary: bool,
    rt: Option<ID2D1HwndRenderTarget>,
}
fn draw(fac: &ID2D1Factory, w: &mut Win, shown: f32, bar_a: f32, content: bool) {
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(w.h, &mut rc);
        if w.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT, pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: w.h, pixelSize: D2D_SIZE_U { width: rc.right as u32, height: rc.bottom as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
            w.rt = fac.CreateHwndRenderTarget(&props, &hp).ok();
        }
        let Some(rt) = w.rt.clone() else { return };
        let k = GetDpiForWindow(w.h) as f32 / 96.0;
        rt.BeginDraw();
        draw_on(&rt.cast().unwrap(), rc.right as f32, rc.bottom as f32, k, shown, bar_a, content);
        if rt.EndDraw(None, None).is_err() {
            w.rt = None;
        }
    }
}
/// alvo da barra (0..1) a partir do que já aconteceu de verdade
struct Alvo {
    explorer_at: f64,
    idle_since: f64,
    last_cpu: f64,
    cpu: (u64, u64, u64),
    prev_at: f64,
}
fn target(a: &mut Alvo, t: f64) -> (f32, bool) {
    let p = 0.45 * shell_p().clamp(0.0, 1.0);
    if !SHELL_DONE.load(Ordering::Relaxed) {
        return (p, false);
    }
    if PREVIEW.load(Ordering::Relaxed) {
        // prévia: Explorador e apps "prontos" com o ritmo do vídeo (empaca e salta)
        if a.prev_at < 0.0 {
            a.prev_at = t;
        }
        let e = t - a.prev_at;
        let p = if e < 0.4 {
            0.5
        } else if e < 1.6 {
            0.62
        } else if e < 2.2 {
            0.66
        } else {
            1.0
        };
        return (p, e >= 2.2);
    }
    unsafe {
        if a.explorer_at < 0.0 {
            let tray = FindWindowW(w!("Shell_TrayWnd"), None).is_ok();
            let desk = FindWindowW(w!("Progman"), None).is_ok() || FindWindowW(w!("SequoiaMesa"), None).is_ok();
            if !tray || !desk {
                return (0.5, false);
            }
            a.explorer_at = t;
            cpu_busy(&mut a.cpu);
            log!("boot: Explorador pronto ({t:.1} s)");
        }
    }
    if !FRESH.load(Ordering::Relaxed) {
        return (1.0, true);
    }
    // apps de inicialização: espera a CPU sossegar (<35% por 1,5 s), no máximo 12 s
    let e = t - a.explorer_at;
    if t - a.last_cpu >= 0.5 {
        a.last_cpu = t;
        if cpu_busy(&mut a.cpu) < 0.35 {
            if a.idle_since < 0.0 {
                a.idle_since = t;
            }
        } else {
            a.idle_since = -1.0;
        }
    }
    if (a.idle_since >= 0.0 && t - a.idle_since >= 1.5 && e > 1.0) || e > 12.0 {
        return (1.0, true);
    }
    (0.6 + 0.33 * (e / 8.0).min(1.0) as f32, false)
}
fn thread() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(fac) = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_MULTI_THREADED, None) else {
            ON.store(false, Ordering::Relaxed);
            return;
        };
        let hi = shell::inst();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi, lpszClassName: w!("ShellBoot"), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() });
        let mut wins: Vec<Win> = Vec::new();
        unsafe extern "system" fn cb(mon: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
            let wins = &mut *(l.0 as *mut Vec<Win>);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            let r = mi.rcMonitor;
            if let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, w!("ShellBoot"), w!(""), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, shell::inst(), None) {
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                wins.push(Win { h, primary: mi.dwFlags & MONITORINFOF_PRIMARY != 0, rt: None });
            }
            TRUE
        }
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut wins as *mut _ as isize));
        for w in wins.iter_mut() {
            let p = w.primary;
            draw(&fac, w, 0.0, 0.0, p);
            let _ = ShowWindow(w.h, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(w.h);
        }
        let t0 = anim::now();
        let (mut last, mut last_top, mut end_at) = (t0, 0.0, -1.0);
        let mut shown = 0.0f32;
        let mut phase = 0; // 0 carregando, 1 cheia (segura), 2 preto, 3 esmaecendo
        let mut a = Alvo { explorer_at: -1.0, idle_since: -1.0, last_cpu: 0.0, cpu: (0, 0, 0), prev_at: -1.0 };
        loop {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let now = anim::now();
            let (t, dt) = ((now - t0) / 1000.0, ((now - last) / 1000.0).min(0.1));
            last = now;
            let skip = SKIP.load(Ordering::Relaxed);
            let (mut tgt, mut finished) = target(&mut a, t);
            if t > 25.0 || skip {
                tgt = 1.0;
                finished = true;
            }
            // anda devagar sozinha, corre atrás de saltos e para onde o progresso real parou
            shown = tgt.min(shown + dt as f32 * (0.06 + (tgt - shown) * 2.2));
            if skip {
                shown = 1.0;
            }
            if phase == 0 && finished && shown >= 0.999 && (t >= 3.0 || skip) {
                phase = 1;
                end_at = t;
            }
            if phase == 1 && t - end_at >= if skip { 0.0 } else { 0.25 } {
                phase = 2;
                end_at = t;
            }
            if phase == 2 && t - end_at >= if skip { 0.0 } else { 0.35 } {
                phase = 3;
                end_at = t;
                log!("boot: esmaecendo ({t:.1} s)");
            }
            if phase == 3 {
                let x = ((t - end_at) as f32 / 0.7).clamp(0.0, 1.0);
                for w in &wins {
                    let _ = SetLayeredWindowAttributes(w.h, COLORREF(0), (255.0 * (1.0 - anim::ease_in_out(x))).round() as u8, LWA_ALPHA);
                }
                if x >= 1.0 {
                    break;
                }
            } else {
                let bar_a = if phase >= 2 { 0.0 } else { ((t - 0.5) as f32 / 0.05).clamp(0.0, 1.0) }; // a barra surge depois da maçã
                for w in wins.iter_mut().filter(|w| w.primary) {
                    draw(&fac, w, shown, bar_a, phase < 2);
                }
            }
            if now - last_top > 250.0 {
                // Dock e barra de menus também são "topmost": fica por cima deles
                last_top = now;
                for w in &wins {
                    let _ = SetWindowPos(w.h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                }
            }
            let _ = DwmFlush();
        }
        for w in wins {
            let _ = DestroyWindow(w.h);
        }
    }
    ON.store(false, Ordering::Relaxed);
    log!("boot: fim");
}
pub fn show(_hi: HINSTANCE) {
    if shell::foto() {
        return;
    }
    let mode = shell::setting("boot", "0");
    if !PREVIEW.load(Ordering::Relaxed) {
        if mode == "0" {
            return;
        }
        let since = seconds_since_logon();
        FRESH.store(since < 120.0, Ordering::Relaxed);
        if since >= 120.0 && mode != "sempre" {
            log!("boot: não mostra (login há {since:.0} s)");
            return;
        }
    }
    ON.store(true, Ordering::Relaxed);
    std::thread::spawn(thread);
    log!("boot: tela de inicialização");
}
pub fn progress(p: f32) {
    if ON.load(Ordering::Relaxed) && p > shell_p() {
        SHELL_P.store(p.to_bits(), Ordering::Relaxed);
    }
}
pub fn done() {
    if ON.load(Ordering::Relaxed) {
        SHELL_P.store(1f32.to_bits(), Ordering::Relaxed);
        SHELL_DONE.store(true, Ordering::Relaxed);
    }
}
/// modo foto: a tela de inicialização com a barra em `p` (0..1), em cima de tudo
pub fn foto(tela_w: f32, tela_h: f32, p: f32) {
    let k = ui::foto_scale();
    let mut s = ui::GpuSurface::default();
    let Some(dc) = ui::gpu_begin(&mut s, (tela_w * k) as i32, (tela_h * k) as i32, k) else { return };
    unsafe {
        let mut old = Default::default();
        dc.GetTransform(&mut old);
        // em px: a escala entra nas medidas (como na janela de verdade)
        dc.SetTransform(&mat::mul(&mat::scale(1.0 / k, 1.0 / k, 0.0, 0.0), &old));
        draw_on(&dc.cast().unwrap(), tela_w * k, tela_h * k, k, p, 1.0, true);
        dc.SetTransform(&old);
    }
    ui::gpu_end(&mut s);
}
