//! Mouse e teclado de verdade, com a marca dos eventos que sao nossos (para o gancho nao confundir
//! o Jarvis com a pessoa) e com a digitacao devagar que o Windows 11 exige para nao perder letras.
//! Desenho baseado no Freefall (MIT): keys.rs (pace_typing, modifier_guard, release_all, EVENT_TAG).

use std::sync::Mutex;
use std::time::Duration;

use comum::windows::Win32::Foundation::{POINT, HWND, HGLOBAL, HANDLE};
use comum::windows::Win32::System::DataExchange::*;
use comum::windows::Win32::System::Memory::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;

/// marca em dwExtraInfo: tudo que o Jarvis injeta leva este valor
pub const MARCA: usize = 0x4E_4F_56_41; // "NOVA"

static PRESAS: Mutex<Vec<u16>> = Mutex::new(Vec::new());
static BOTOES: Mutex<Vec<Botao>> = Mutex::new(Vec::new());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Botao {
    Esquerdo,
    Direito,
    Meio,
}

impl Botao {
    fn flags(self) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
        match self {
            Botao::Esquerdo => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            Botao::Direito => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            Botao::Meio => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        }
    }
}

/// a pessoa esta segurando Shift/Ctrl/Alt/Win agora?
pub fn pessoa_presiona() -> bool {
    [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|v| unsafe { GetAsyncKeyState(v.0 as i32) } < 0)
}

fn tecla(vk: VIRTUAL_KEY, cima: bool, marca: usize) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if cima { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: marca,
            },
        },
    }
}

fn unicode(ch: u16, cima: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: ch,
                dwFlags: if cima { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE },
                time: 0,
                dwExtraInfo: MARCA,
            },
        },
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, dados: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: dados as u32, dwFlags: flags, time: 0, dwExtraInfo: MARCA },
        },
    }
}

fn envia(entradas: &[INPUT]) -> Result<(), String> {
    let n = unsafe { SendInput(entradas, std::mem::size_of::<INPUT>() as i32) };
    if n as usize != entradas.len() {
        return Err("SendInput was blocked (another window is elevated or the input desktop changed)".into());
    }
    Ok(())
}

pub fn mover(x: i32, y: i32) -> Result<(), String> {
    if unsafe { SetCursorPos(x, y) }.is_err() {
        return Err(format!("could not move the pointer to {x},{y}"));
    }
    Ok(())
}

pub fn posicao() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// clica (vezes = 1 ou 2) com o ponteiro indo primeiro para x,y; depois devolve o ponteiro para onde a pessoa
/// estava (se ela não tiver mexido no meio tempo), para não “roubar” o mouse
pub fn click(x: i32, y: i32, botao: Botao, vezes: u32) -> Result<String, String> {
    if pessoa_presiona() {
        return Err("REFUSED: the user is holding Shift, Ctrl, Alt or Win. Wait until they let go.".into());
    }
    let casa = posicao();
    mover(x, y)?;
    std::thread::sleep(Duration::from_millis(40));
    let (baixo, cima) = botao.flags();
    for i in 0..vezes.max(1) {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(60));
        }
        envia(&[mouse(baixo, 0, 0, 0)])?;
        std::thread::sleep(Duration::from_millis(25));
        envia(&[mouse(cima, 0, 0, 0)])?;
    }
    // 点击后把系统指针轻轻放回原处（所有按键都归还；若用户期间自己移动了鼠标则不动，避免抢鼠标）
    if casa != (x, y) {
        std::thread::sleep(Duration::from_millis(if botao == Botao::Esquerdo { 28 } else { 80 }));
        if posicao() == (x, y) {
            let _ = mover(casa.0, casa.1);
        }
    }
    Ok(format!("clicked {x},{y}"))
}

/// digita texto (inclusive chines) uma tecla por vez, 15 ms de intervalo
pub fn digitar(texto: &str) -> Result<String, String> {
    let n = texto.chars().count();
    if n > 1000 {
        return Err(format!("REFUSED: {n} characters is too long for one typing step (max 1000). Split it."));
    }
    if pessoa_presiona() {
        return Err("REFUSED: the user is holding Shift, Ctrl, Alt or Win. Wait until they let go.".into());
    }
    for u in texto.encode_utf16() {
        envia(&[unicode(u, false)])?;
        envia(&[unicode(u, true)])?;
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(format!("typed {n} characters"))
}

/// pressiona uma combinacao, ex.: "ctrl+s", "alt+f4", "enter"
pub fn teclas(combo: &str) -> Result<String, String> {
    if pessoa_presiona() {
        return Err("REFUSED: the user is holding Shift, Ctrl, Alt or Win. Wait until they let go.".into());
    }
    let partes: Vec<String> = combo.split('+').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect();
    if partes.is_empty() {
        return Err("empty key combination".into());
    }
    let (mods, alvo) = partes.split_at(partes.len() - 1);
    let mut vks: Vec<VIRTUAL_KEY> = Vec::new();
    for m in mods {
        let vk = match m.as_str() {
            "ctrl" | "control" => VK_CONTROL,
            "shift" => VK_SHIFT,
            "alt" | "menu" => VK_MENU,
            "win" | "meta" | "cmd" => VK_LWIN,
            outro => return Err(format!("unknown modifier {outro}")),
        };
        vks.push(vk);
    }
    let alvo_vk = vk_de(&alvo[0])?;
    // desce os modificadores, a tecla, e sobe tudo ao contrario
    let mut baixo: Vec<INPUT> = vks.iter().map(|v| tecla(*v, false, MARCA)).collect();
    baixo.push(tecla(alvo_vk, false, MARCA));
    envia(&baixo)?;
    if let Ok(mut p) = PRESAS.lock() {
        p.extend(vks.iter().map(|v| v.0));
    }
    std::thread::sleep(Duration::from_millis(35));
    let mut cima: Vec<INPUT> = vec![tecla(alvo_vk, true, MARCA)];
    cima.extend(vks.iter().rev().map(|v| tecla(*v, true, MARCA)));
    envia(&cima)?;
    if let Ok(mut p) = PRESAS.lock() {
        for v in vks.iter() {
            if let Some(i) = p.iter().position(|x| *x == v.0) {
                p.remove(i);
            }
        }
    }
    Ok(format!("pressed {combo}"))
}

/// 把 "ctrl+shift+a" 或 "ctrl" 解析成虚拟键列表（用于 hold/release）
fn vks_de_combo(combo: &str) -> Result<Vec<VIRTUAL_KEY>, String> {
    let partes: Vec<String> = combo.split('+').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect();
    if partes.is_empty() {
        return Err("empty key combination".into());
    }
    let mut out = Vec::new();
    for p in &partes {
        let vk = match p.as_str() {
            "ctrl" | "control" => VK_CONTROL,
            "shift" => VK_SHIFT,
            "alt" | "menu" => VK_MENU,
            "win" | "meta" | "cmd" => VK_LWIN,
            outro => vk_de(outro)?,
        };
        out.push(vk);
    }
    Ok(out)
}

/// 按住组合键不放（直到 soltar），例如按住 Ctrl 再逐个点击多选
pub fn segurar(combo: &str) -> Result<String, String> {
    if pessoa_presiona() {
        return Err("REFUSED: the user is holding Shift, Ctrl, Alt or Win. Wait until they let go.".into());
    }
    let vks = vks_de_combo(combo)?;
    let entradas: Vec<INPUT> = vks.iter().map(|v| tecla(*v, false, MARCA)).collect();
    envia(&entradas)?;
    if let Ok(mut p) = PRESAS.lock() {
        for v in &vks {
            if !p.contains(&v.0) {
                p.push(v.0);
            }
        }
    }
    Ok(format!("holding {combo}"))
}

/// 松开 hold 按住的键
pub fn soltar(combo: &str) -> Result<String, String> {
    let vks = vks_de_combo(combo)?;
    let entradas: Vec<INPUT> = vks.iter().rev().map(|v| tecla(*v, true, MARCA)).collect();
    envia(&entradas)?;
    if let Ok(mut p) = PRESAS.lock() {
        for v in &vks {
            if let Some(i) = p.iter().position(|x| *x == v.0) {
                p.remove(i);
            }
        }
    }
    Ok(format!("released {combo}"))
}

fn vk_de(nome: &str) -> Result<VIRTUAL_KEY, String> {
    let n = nome.trim();
    if n.chars().count() == 1 {
        let c = n.chars().next().unwrap();
        if c.is_ascii_alphanumeric() {
            return Ok(VIRTUAL_KEY(c.to_ascii_uppercase() as u16));
        }
        let (scan, shift) = unsafe {
            let v = VkKeyScanW(c as u16);
            ((v & 0xFF) as u8, (v >> 8) & 1 == 1)
        };
        let _ = shift;
        if scan != 0 {
            return Ok(VIRTUAL_KEY(scan as u16));
        }
    }
    let vk = match n {
        "enter" | "return" => VK_RETURN,
        "esc" | "escape" => VK_ESCAPE,
        "tab" => VK_TAB,
        "space" => VK_SPACE,
        "backspace" => VK_BACK,
        "delete" | "del" => VK_DELETE,
        "insert" | "ins" => VK_INSERT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" | "pgup" => VK_PRIOR,
        "pagedown" | "pgdn" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "f1" => VK_F1,
        "f2" => VK_F2,
        "f3" => VK_F3,
        "f4" => VK_F4,
        "f5" => VK_F5,
        "f6" => VK_F6,
        "f7" => VK_F7,
        "f8" => VK_F8,
        "f9" => VK_F9,
        "f10" => VK_F10,
        "f11" => VK_F11,
        "f12" => VK_F12,
        outro => return Err(format!("unknown key {outro}")),
    };
    Ok(vk)
}

pub fn rolar(para_cima: bool, passos: u32) -> Result<String, String> {
    let delta = 120 * passos.max(1) as i32;
    let dados = if para_cima { delta } else { -delta };
    envia(&[mouse(MOUSEEVENTF_WHEEL, 0, 0, dados)])?;
    Ok(format!("scrolled {} {passos}", if para_cima { "up" } else { "down" }))
}

/// rola na horizontal (planilhas, linhas de tempo, barras de rolagem horizontais)
pub fn rolar_h(para_direita: bool, passos: u32) -> Result<String, String> {
    let delta = 120 * passos.max(1) as i32;
    let dados = if para_direita { -delta } else { delta };
    envia(&[mouse(MOUSEEVENTF_HWHEEL, 0, 0, dados)])?;
    Ok(format!("scrolled {} {passos}", if para_direita { "right" } else { "left" }))
}

/// passa o ponteiro para x,y e para ali (menus que abrem ao passar, dicas, previas do Dock)
pub fn hover(x: i32, y: i32) -> Result<String, String> {
    mover(x, y)?;
    std::thread::sleep(Duration::from_millis(320));
    Ok(format!("hovered {x},{y}"))
}

/// rola com o ponteiro em x,y: listas, paineis e paginas so rolam sob o cursor
pub fn rolar_em(x: i32, y: i32, para_cima: bool, passos: u32) -> Result<String, String> {
    let casa = posicao();
    mover(x, y)?;
    std::thread::sleep(Duration::from_millis(60));
    let r = rolar(para_cima, passos);
    if casa != (x, y) {
        std::thread::sleep(Duration::from_millis(30));
        if posicao() == (x, y) {
            let _ = mover(casa.0, casa.1);
        }
    }
    r?;
    Ok(format!("scrolled {} {passos} at {x},{y}", if para_cima { "up" } else { "down" }))
}

fn ler_clipboard() -> Option<String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let mut s = None;
        if let Ok(h) = GetClipboardData(13) {
            let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 && n < 2_000_000 {
                    n += 1;
                }
                s = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                let _ = GlobalUnlock(HGLOBAL(h.0));
            }
        }
        let _ = CloseClipboard();
        s
    }
}

fn escrever_clipboard(texto: &str) -> Result<(), String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return Err("could not open the clipboard (another app is using it)".into());
        }
        let _ = EmptyClipboard();
        let unidades: Vec<u16> = texto.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = unidades.len() * 2;
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
            let _ = CloseClipboard();
            return Err("could not allocate the clipboard block".into());
        };
        let p = GlobalLock(mem) as *mut u16;
        if p.is_null() {
            let _ = CloseClipboard();
            return Err("could not lock the clipboard block".into());
        }
        std::ptr::copy_nonoverlapping(unidades.as_ptr(), p, unidades.len());
        let _ = GlobalUnlock(mem);
        if SetClipboardData(13, HANDLE(mem.0)).is_err() {
            let _ = CloseClipboard();
            return Err("could not put the text in the clipboard".into());
        }
        let _ = CloseClipboard();
        Ok(())
    }
}

/// cola texto pela area de transferencia (Ctrl+V) e devolve o que estava la. Para textos longos e
/// para apps que perdem letras na digitacao assistida.
pub fn colar(texto: &str) -> Result<String, String> {
    if pessoa_presiona() {
        return Err("REFUSED: the user is holding Shift, Ctrl, Alt or Win. Wait until they let go.".into());
    }
    let n = texto.chars().count();
    if n > 100_000 {
        return Err(format!("REFUSED: {n} characters is too much for one paste (max 100000)"));
    }
    let antes = ler_clipboard();
    escrever_clipboard(texto)?;
    std::thread::sleep(Duration::from_millis(60));
    let r = teclas("ctrl+v");
    std::thread::sleep(Duration::from_millis(200));
    // devolve o que estava antes: o Jarvis nao rouba a area de transferencia da pessoa
    match antes {
        Some(a) if !a.is_empty() => {
            let _ = escrever_clipboard(&a);
        }
        _ => unsafe {
            if OpenClipboard(None).is_ok() {
                let _ = EmptyClipboard();
                let _ = CloseClipboard();
            }
        },
    }
    r?;
    Ok(format!("pasted {n} characters"))
}

/// abre app, arquivo, pasta ou URL pelo shell do Windows
pub fn abrir(alvo: &str) -> Result<String, String> {
    let a = comum::wz(alvo);
    let op = comum::wz("open");
    let r = unsafe {
        ShellExecuteW(
            None,
            comum::windows::core::PCWSTR(op.as_ptr()),
            comum::windows::core::PCWSTR(a.as_ptr()),
            comum::windows::core::PCWSTR::null(),
            comum::windows::core::PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = r.0 as isize;
    if code <= 32 {
        return Err(format!("could not open \"{alvo}\" (ShellExecute returned {code})"));
    }
    Ok(format!("opened {alvo}"))
}

pub fn arrastar(de: (i32, i32), ate: (i32, i32)) -> Result<String, String> {
    arrastar_ex(de, ate, None, 320)
}

/// 跨应用文件搬运/拖拽（SayHand executor 的节奏）：先按下并越过拖动阈值，再按约 2200 像素/秒平滑移动，
/// 到目标上方停留 `espera_ms` 让目标应用接收拖放（Explorer/微信/聊天窗口需要时间高亮），再松鼠标，最后松修饰键。
/// `modo`: None = 移动/默认；Some("ctrl") = 复制（Ctrl 按住放下）；Some("shift") = 强制移动/快捷方式。
pub fn arrastar_ex(de: (i32, i32), ate: (i32, i32), modo: Option<&str>, espera_ms: u64) -> Result<String, String> {
    if pessoa_presiona() {
        return Err("REFUSED: the user is holding Shift, Ctrl, Alt or Win. Wait until they let go.".into());
    }
    let tecla_modo = match modo.unwrap_or("").trim().to_lowercase().as_str() {
        "ctrl" | "control" | "copy" | "copiar" | "复制" => Some("ctrl"),
        "shift" | "move" | "mover" | "移动" => Some("shift"),
        _ => None,
    };
    let casa = posicao();
    let mut segurou: Option<&str> = None;
    let mut pressionou = false;
    let res = (|| -> Result<(), String> {
        mover(de.0, de.1)?;
        std::thread::sleep(Duration::from_millis(80));
        if let Some(m) = tecla_modo {
            segurar(m)?;
            segurou = Some(m);
            std::thread::sleep(Duration::from_millis(40));
        }
        envia(&[mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0)])?;
        pressionou = true;
        if let Ok(mut b) = BOTOES.lock() {
            b.push(Botao::Esquerdo);
        }
        std::thread::sleep(Duration::from_millis(70));
        // 越过系统拖动阈值（SM_CXDRAG，默认 4px）：文件/OLE 拖放必须真正开始拖动才会触发
        let (dx, dy) = (ate.0 - de.0, ate.1 - de.1);
        let dist = ((dx * dx + dy * dy) as f64).sqrt();
        let (sx, sy) = if dist > 1.0 { (de.0 + (dx as f64 * 6.0 / dist) as i32, de.1 + (dy as f64 * 6.0 / dist) as i32) } else { (de.0 + 6, de.1) };
        let _ = mover(sx, sy);
        std::thread::sleep(Duration::from_millis(70));
        // 约 2200 px/s，至少 0.12s、最多 3.0s，和 SayHand 一样用多段小步移动
        let dur = (dist / 2200.0).clamp(0.12, 3.0);
        let passos = ((dur / 0.02).ceil() as u32).clamp(8, 80);
        let pausa = Duration::from_secs_f64(dur / passos as f64);
        for i in 1..=passos {
            let t = i as f64 / passos as f64;
            let x = de.0 + (dx as f64 * t).round() as i32;
            let y = de.1 + (dy as f64 * t).round() as i32;
            let _ = mover(x, y);
            std::thread::sleep(pausa);
        }
        // 到达后在目标上方停留，让资源管理器/微信等应用进入拖放高亮并接收文件
        let espera = espera_ms.clamp(120, 3000);
        std::thread::sleep(Duration::from_millis(espera));
        // 松鼠标必须在松修饰键之前：Ctrl 是否复制由放下瞬间决定
        envia(&[mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0)])?;
        pressionou = false;
        if let Ok(mut b) = BOTOES.lock() {
            b.retain(|x| *x != Botao::Esquerdo);
        }
        std::thread::sleep(Duration::from_millis(50));
        if let Some(m) = segurou.take() {
            let _ = soltar(m);
        }
        Ok(())
    })();
    // 任何一步失败都保证不把鼠标键或 Ctrl/Shift 卡在按下状态
    if pressionou {
        let _ = envia(&[mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0)]);
        if let Ok(mut b) = BOTOES.lock() {
            b.retain(|x| *x != Botao::Esquerdo);
        }
    }
    if let Some(m) = segurou.take() {
        let _ = soltar(m);
    }
    res?;
    if casa != ate {
        std::thread::sleep(Duration::from_millis(60));
        if posicao() == ate {
            let _ = mover(casa.0, casa.1);
        }
    }
    Ok(format!(
        "dragged {},{ } to {},{} ({})",
        de.0,
        de.1,
        ate.0,
        ate.1,
        match tecla_modo {
            Some("ctrl") => "Ctrl held: copy",
            Some("shift") => "Shift held: move",
            _ => "default drop",
        }
    ))
}

/// 按下鼠标键并保持（供 mouse_down 分段拖拽/框选使用）
pub fn botao_abaixo(botao: Botao) -> Result<String, String> {
    if pessoa_presiona() {
        return Err("REFUSED: the user is holding Shift, Ctrl, Alt or Win. Wait until they let go.".into());
    }
    let (baixo, _) = botao.flags();
    envia(&[mouse(baixo, 0, 0, 0)])?;
    if let Ok(mut b) = BOTOES.lock() {
        if !b.contains(&botao) {
            b.push(botao);
        }
    }
    Ok(format!("mouse down {botao:?}"))
}

/// 松开 mouse_down 按住的鼠标键
pub fn botao_acima(botao: Botao) -> Result<String, String> {
    let (_, cima) = botao.flags();
    envia(&[mouse(cima, 0, 0, 0)])?;
    if let Ok(mut b) = BOTOES.lock() {
        b.retain(|x| *x != botao);
    }
    Ok(format!("mouse up {botao:?}"))
}

/// solta tudo o que o Jarvis ainda esteja segurando (Esc duas vezes, tomada de controle, saida)
pub fn soltar_tudo() {
    let presas: Vec<u16> = PRESAS.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
    for vk in presas {
        let _ = envia(&[tecla(VIRTUAL_KEY(vk), true, MARCA)]);
    }
    let botoes: Vec<Botao> = BOTOES.lock().map(|mut b| std::mem::take(&mut *b)).unwrap_or_default();
    for b in botoes {
        let (_, cima) = b.flags();
        let _ = envia(&[mouse(cima, 0, 0, 0)]);
    }
}

/// manda o ponteiro para o centro de um retangulo e clica
pub fn click_no_retangulo(r: (i32, i32, i32, i32), vezes: u32) -> Result<String, String> {
    click(r.0 + r.2 / 2, r.1 + r.3 / 2, Botao::Esquerdo, vezes)
}

/// foca uma janela (sem clicar, sem mover o ponteiro)
pub fn focar(h: HWND) -> Result<(), String> {
    unsafe {
        if SetForegroundWindow(h).as_bool() {
            return Ok(());
        }
        // o Windows recusa o SetForegroundWindow de um processo em segundo plano: a thread de entrada
        // do primeiro plano precisa permitir (o mesmo truque do Freefall e do nosso menu)
        let alvo = GetWindowThreadProcessId(h, None);
        let eu = comum::windows::Win32::System::Threading::GetCurrentThreadId();
        let _ = comum::windows::Win32::System::Threading::AttachThreadInput(eu, alvo, true);
        let _ = SetForegroundWindow(h);
        let _ = comum::windows::Win32::System::Threading::AttachThreadInput(eu, alvo, false);
        if GetForegroundWindow() != h {
            return Err("could not bring that window to the front".into());
        }
    }
    Ok(())
}
