//! Esc duas vezes = parar tudo; encostar no mouse ou no teclado = o Jarvis espera.
//! Os eventos que o proprio Jarvis injeta levam a marca de `input::MARCA` e nunca contam como a pessoa.
//! Desenho baseado no Freefall (MIT): hooks.rs.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use comum::windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use comum::windows::Win32::System::SystemInformation::GetTickCount64;
use comum::windows::Win32::UI::WindowsAndMessaging::*;

use crate::input::{soltar_tudo, MARCA};

static PARADO: AtomicBool = AtomicBool::new(false);
static LIGADO: AtomicBool = AtomicBool::new(false);
static ULTIMO_ESC: AtomicU64 = AtomicU64::new(0);
static ULTIMO_TOQUE: AtomicU64 = AtomicU64::new(0);
static PRESO_MOUSE: AtomicBool = AtomicBool::new(false);
static PRESO_TECLA: AtomicBool = AtomicBool::new(false);

fn agora() -> u64 {
    unsafe { GetTickCount64() }
}

/// o Jarvis foi parado pela pessoa (Esc duas vezes)
pub fn parado() -> bool {
    PARADO.load(Ordering::SeqCst)
}

/// a pessoa encostou no mouse/teclado ha menos de 1,2 s
pub fn pausado() -> bool {
    let t = ULTIMO_TOQUE.load(Ordering::SeqCst);
    t != 0 && agora().saturating_sub(t) < 1200
}

/// volta ao normal entre duas perguntas (o stop continua valendo ate `religar`)
pub fn religar() {
    ULTIMO_TOQUE.store(0, Ordering::SeqCst);
    ULTIMO_ESC.store(0, Ordering::SeqCst);
}

/// a pessoa retomou (novo pedido de voz ou "continue"): limpa tambem o estado de parada do Esc duplo.
/// Antes `PARADO` nunca era limpo e, depois de duas vezes Esc, o Jarvis ficava sem poder agir ate reiniciar o Shell.
pub fn retomar() {
    PARADO.store(false, Ordering::SeqCst);
    religar();
}

/// testa o caminho de parada sem depender do teclado de verdade (probe)
pub fn marcar_parado() {
    PARADO.store(true, Ordering::SeqCst);
    soltar_tudo();
}

unsafe extern "system" fn gancho_tecla(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == 0 {
        let kb = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let nosso = kb.dwExtraInfo == MARCA || kb.flags.contains(LLKHF_INJECTED);
        if !nosso {
            let down = (w.0 as u32) == WM_KEYDOWN || (w.0 as u32) == WM_SYSKEYDOWN;
            if down {
                PRESO_TECLA.store(true, Ordering::SeqCst);
                ULTIMO_TOQUE.store(agora(), Ordering::SeqCst);
                if kb.vkCode == 0x1B {
                    // Esc: duas em menos de 1 s param tudo
                    let antes = ULTIMO_ESC.swap(agora(), Ordering::SeqCst);
                    if antes != 0 && agora().saturating_sub(antes) < 1000 {
                        PARADO.store(true, Ordering::SeqCst);
                        soltar_tudo();
                    }
                }
            } else if (w.0 as u32) == WM_KEYUP || (w.0 as u32) == WM_SYSKEYUP {
                PRESO_TECLA.store(false, Ordering::SeqCst);
                ULTIMO_TOQUE.store(agora(), Ordering::SeqCst);
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn gancho_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == 0 {
        let ms = &*(l.0 as *const MSLLHOOKSTRUCT);
        let nosso = ms.dwExtraInfo == MARCA || (ms.flags & 0x1) != 0; // LLMHF_INJECTED
        if !nosso {
            // clique, roda e movimento contam como "a pessoa esta usando"; movimento so nao pausa
            // para nao atrapalhar quem so passou o mouse por cima
            let msg = w.0 as u32;
            if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN || msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL {
                ULTIMO_TOQUE.store(agora(), Ordering::SeqCst);
                PRESO_MOUSE.store(true, Ordering::SeqCst);
            } else if msg == WM_LBUTTONUP || msg == WM_RBUTTONUP || msg == WM_MBUTTONUP {
                PRESO_MOUSE.store(false, Ordering::SeqCst);
                ULTIMO_TOQUE.store(agora(), Ordering::SeqCst);
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

/// instala os ganchos num fio proprio (com o laco de mensagens que eles exigem)
pub fn ligar() -> Result<(), String> {
    if LIGADO.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::spawn(move || unsafe {
        let teclado = SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho_tecla), None, 0);
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(gancho_mouse), None, 0);
        match (teclado, mouse) {
            (Ok(t), Ok(m)) => {
                let _ = tx.send(Ok(()));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWindowsHookEx(t);
                let _ = UnhookWindowsHookEx(m);
            }
            (t, m) => {
                if let Ok(t) = t {
                    let _ = UnhookWindowsHookEx(t);
                }
                if let Ok(m) = m {
                    let _ = UnhookWindowsHookEx(m);
                }
                let _ = tx.send(Err("could not install the keyboard/mouse hooks".into()));
            }
        }
        LIGADO.store(false, Ordering::SeqCst);
    });
    rx.recv_timeout(std::time::Duration::from_secs(5)).map_err(|_| "the hook thread did not start".to_string())?
}

/// a pessoa esta segurando algo agora (usado para esperar antes de injetar)
pub fn pessoa_segurando() -> bool {
    PRESO_MOUSE.load(Ordering::SeqCst) || PRESO_TECLA.load(Ordering::SeqCst)
}
