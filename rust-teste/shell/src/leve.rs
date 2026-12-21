//! leve.cpp: modo leve para PC fraco (até 10 GB ou 4 núcleos) ou notebook na bateria (issues #10 e #33). Ajuste
//! `modo_leve`: auto (padrão), 1 sempre, 0 nunca. Ligado: sem o vidro real, o fosco sem o desfoque extra e as animações
//! a ~60 quadros por segundo mesmo numa tela rápida.
//! Economia (issue #490, na bateria ou com a Economia de Energia do Windows, qualquer modo_leve): o que anima ou lê a
//! tela sozinho por muito tempo vai mais devagar (relógios de quadros, visualizador da Ilha, vidro real, a cor das
//! barras nos apps); com a tela apagada, o visualizador para.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::System::Power::*;
use comum::windows::Win32::System::SystemInformation::*;
use comum::windows::Win32::System::SystemServices::{GUID_CONSOLE_DISPLAY_STATE, GUID_POWER_SAVING_STATUS};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::Global;

use crate::{log, shell};

static ATIVO: AtomicBool = AtomicBool::new(false);
struct Est {
    lido: bool,
    fraco: bool,
    bateria: bool,
    modo: String,
}
static EST: Global<Est> = Global::new(Est { lido: false, fraco: false, bateria: false, modo: String::new() });

fn pc_fraco() -> (bool, f64, u32) {
    unsafe {
        let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = GlobalMemoryStatusEx(&mut ms);
        let mut si = SYSTEM_INFO::default();
        GetNativeSystemInfo(&mut si);
        let gb = ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
        // 8 GB aparece como ~7,8 (memória do vídeo integrado); 10 dá folga sem pegar os de 12/16
        (gb <= 10.0 || si.dwNumberOfProcessors <= 4, gb, si.dwNumberOfProcessors)
    }
}
fn na_bateria() -> bool {
    unsafe {
        let mut ps = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut ps).is_ok() && ps.ACLineStatus == 0
    }
}
/// a Economia de Energia do Windows ligada (SystemStatusFlag)
fn poupanca_windows() -> bool {
    unsafe {
        let mut ps = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut ps).is_ok() && ps.SystemStatusFlag == 1
    }
}
unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // tomada/bateria (só chega a janelas de nível superior)
    if m == WM_POWERBROADCAST && w.0 == PBT_APMPOWERSTATUSCHANGE as usize {
        if atualizar() {
            crate::backdrop::reload();
        }
        crate::ilha::energia_mudou();
        return LRESULT(1);
    }
    // tela apagada/acesa e a Economia de Energia (issue #490): o que anima sozinho para com a tela apagada
    if m == WM_POWERBROADCAST && w.0 == PBT_POWERSETTINGCHANGE as usize && l.0 != 0 {
        let ps = &*(l.0 as *const POWERBROADCAST_SETTING);
        let v = if ps.DataLength >= 4 { *(ps.Data.as_ptr() as *const u32) } else { 1 };
        if ps.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
            let apagada = v == 0;
            if apagada != TELA_APAGADA.swap(apagada, Ordering::Relaxed) {
                log!("energia: tela {}", if apagada { "apagada" } else { "acesa" });
                crate::ilha::energia_mudou();
            }
        } else if ps.PowerSetting == GUID_POWER_SAVING_STATUS {
            atualizar();
            crate::ilha::energia_mudou();
        }
        return LRESULT(1);
    }
    DefWindowProcW(h, m, w, l)
}
/// pode ser lido de qualquer thread
pub fn ativo() -> bool {
    ATIVO.load(Ordering::Relaxed)
}
static ECONOMIA: AtomicBool = AtomicBool::new(false);
static TELA_APAGADA: AtomicBool = AtomicBool::new(false);
/// na bateria ou com a Economia de Energia do Windows (issue #490: o notebook gastava quase o dobro): o que anima ou
/// captura sozinho vai mais devagar. Vale com qualquer modo_leve (o vidro real com modo_leve=0 também desacelera).
pub fn economia() -> bool {
    ECONOMIA.load(Ordering::Relaxed)
}
/// o monitor está apagado (descanso de tela do Windows): nada a animar
pub fn tela_apagada() -> bool {
    TELA_APAGADA.load(Ordering::Relaxed)
}
/// relê modo_leve, a bateria e o PC; true = mudou (quem chama recarrega o vidro)
pub fn atualizar() -> bool {
    let e = EST.get();
    if !e.lido {
        e.lido = true;
        let (fraco, gb, n) = pc_fraco();
        e.fraco = fraco;
        log!("modo leve: PC com {gb:.1} GB e {n} núcleos lógicos ({})", if fraco { "fraco: o automático liga" } else { "o automático só liga na bateria" });
    }
    let modo = shell::setting("modo_leve", "auto");
    let bat = na_bateria();
    let on = modo == "1" || (modo != "0" && (e.fraco || bat));
    let mudou = on != ativo();
    if mudou || modo != e.modo || bat != e.bateria {
        log!("modo leve: {} (ajuste {modo}, {})", if on { "ligado" } else { "desligado" }, if bat { "na bateria" } else { "na tomada" });
    }
    e.modo = modo;
    e.bateria = bat;
    ATIVO.store(on, Ordering::Relaxed);
    let eco = bat || poupanca_windows();
    if eco != ECONOMIA.swap(eco, Ordering::Relaxed) {
        log!("energia: economia {} ({})", if eco { "ligada" } else { "desligada" }, if bat { "na bateria" } else if eco { "Economia de Energia do Windows" } else { "na tomada" });
    }
    mudou
}
/// vigia tomada/bateria, a tela e a Economia de Energia
pub fn start() {
    atualizar();
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: shell::inst(), lpszClassName: w!("ShellModoLeve"), ..Default::default() };
        RegisterClassW(&wc);
        if let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("ShellModoLeve"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, shell::inst(), None) {
            for g in [&GUID_CONSOLE_DISPLAY_STATE, &GUID_POWER_SAVING_STATUS] {
                let _ = RegisterPowerSettingNotification(HANDLE(h.0), g, REGISTER_NOTIFICATION_FLAGS(0));
            }
        }
    }
}
