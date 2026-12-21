//! O volume do próprio Spotify pelo painel da Ilha, sem configuração (pedido de 01/12/2026: "uma chamada direta pro
//! app"): pela UI Automation, o slider de volume do Spotify ("Change volume" / "Alterar volume", faixa 0..1, que o Spotify arredonda em passos de 0,1) na janela
//! dele (Chrome_WidgetWin_1 do Spotify.exe, mesmo escondida na bandeja). Acessar pela UIA já liga a acessibilidade do
//! Chromium. Numa thread própria (COM MTA): o slider do painel manda RangeValue.SetValue com 150 ms de espera para juntar
//! o arrasto; com a Música à vista, lê o valor a cada ~1 s. O elemento achado fica guardado; sem o slider, a ilha volta
//! ao volume do Spotify no mixer do Windows, como antes, e o motivo vai uma vez para o log.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::Threading::*;
use comum::windows::Win32::UI::Accessibility::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;

use crate::log;

#[derive(Default)]
struct Est {
    /// o volume pedido pelo slider do painel (0..1) e quando
    quer: Option<f32>,
    quer_at: u64,
    /// o volume do Spotify lido (ou o último pedido) e quando
    volume: Option<f32>,
    lido_at: u64,
    /// a Música do painel está à vista com o Spotify tocando (atualizado a cada quadro dela)
    olhando_at: u64,
    /// achou o slider do Spotify (o painel manda nele)
    achou: bool,
}
static EST: Mutex<Option<Est>> = Mutex::new(None);
static CV: Condvar = Condvar::new();
static RODANDO: AtomicBool = AtomicBool::new(false);

fn agora() -> u64 {
    unsafe { comum::windows::Win32::System::SystemInformation::GetTickCount64() }
}
fn com<R>(f: impl FnOnce(&mut Est) -> R) -> R {
    let mut g = EST.lock().unwrap();
    f(g.get_or_insert_with(Est::default))
}
/// o painel pode mandar no volume do próprio Spotify (o slider dele foi achado)
pub fn ativo() -> bool {
    com(|e| e.achou)
}
/// o volume do Spotify (0..1) lido nos últimos 5 s (ou o último pedido)
pub fn volume() -> Option<f32> {
    let t = agora();
    com(|e| e.volume.filter(|_| t - e.lido_at < 5000 || e.quer.is_some()))
}
/// o slider do painel mudou: manda (juntando o arrasto em 150 ms)
pub fn pede_volume(v: f32) {
    let v = v.clamp(0.0, 1.0);
    let t = agora();
    com(|e| {
        e.quer = Some(v);
        e.quer_at = t;
        e.volume = Some(v);
        e.lido_at = t;
    });
    liga();
}
/// a Música do painel está à vista com o Spotify tocando: acha o slider e lê o volume de vez em quando
pub fn acompanha() {
    let t = agora();
    com(|e| e.olhando_at = t);
    liga();
}
fn liga() {
    CV.notify_all();
    if !RODANDO.swap(true, Ordering::SeqCst) {
        std::thread::spawn(trabalho);
    }
}

/// as janelas principais do Spotify.exe (Chrome_WidgetWin_1, visíveis ou não)
fn janelas_do_spotify() -> Vec<HWND> {
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<HWND>);
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, &mut cls) as usize;
        if String::from_utf16_lossy(&cls[..n]) != "Chrome_WidgetWin_1" || GetWindowTextLengthW(h) == 0 {
            return TRUE;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if let Ok(ph) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut b = [0u16; 260];
            let mut len = b.len() as u32;
            if QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut len).is_ok() && String::from_utf16_lossy(&b[..len as usize]).to_lowercase().ends_with("\\spotify.exe") {
                v.push(h);
            }
            let _ = CloseHandle(ph);
        }
        TRUE
    }
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut v as *mut _ as isize));
    }
    v
}
/// a janela do Spotify está na tela (nem na bandeja nem minimizada): só então a UIA mexe nela. O "SetValue" do Chromium
/// nesse slider anda de 0,1 em 0,1 como as setas do teclado e foca o slider; escondida, a janela vinha para a tela (pedido
/// de 01/12/2026: "fazer ele parar de abrir na tela") e o valor chegava atrasado. Escondida, o volume vai pelo mixer.
pub fn a_vista(h: HWND) -> bool {
    unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() }
}
/// o slider de volume do Spotify: um Slider com "volume" no nome e faixa até 1 (o de progresso vai em milissegundos)
unsafe fn acha_slider(uia: &IUIAutomation) -> Option<(HWND, IUIAutomationRangeValuePattern)> {
    let cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_SliderControlTypeId.0)).ok()?;
    for h in janelas_do_spotify().into_iter().filter(|&h| a_vista(h)) {
        let Ok(raiz) = uia.ElementFromHandle(h) else { continue };
        let Ok(arr) = raiz.FindAll(TreeScope_Descendants, &cond) else { continue };
        for i in 0..arr.Length().unwrap_or(0) {
            let Ok(e) = arr.GetElement(i) else { continue };
            let nome = e.CurrentName().map(|b| b.to_string()).unwrap_or_default().to_lowercase();
            if !nome.contains("volume") {
                continue;
            }
            if let Ok(rv) = e.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId) {
                if rv.CurrentMaximum().unwrap_or(100.0) <= 1.5 && !rv.CurrentIsReadOnly().map(|b| b.as_bool()).unwrap_or(true) {
                    return Some((h, rv));
                }
            }
        }
    }
    None
}

/// NovaShell.exe --teste-spotify=<arquivo>: acha o slider pela thread, muda o volume pelo pede_volume, confere lendo
/// o próprio Spotify e devolve o volume de antes (o resultado vai para o arquivo)
pub fn teste(out: &str) -> i32 {
    let mut r = String::new();
    let ler = || -> Option<f64> {
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            acha_slider(&uia)?.1.CurrentValue().ok()
        }
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let t0 = agora();
    while !ativo() && agora() - t0 < 8000 {
        acompanha();
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let na_tela = janelas_do_spotify().into_iter().any(a_vista);
    r += &format!("janela na tela: {na_tela}\nativo: {} em {} ms\n", ativo(), agora() - t0);
    let ok = match ler() {
        Some(antes) if ativo() => {
            let alvo = if antes > 0.5 { antes - 0.25 } else { antes + 0.25 };
            // como o arrasto do painel: vários pedidos seguidos, só o último vale
            for k in 1..=5 {
                pede_volume((antes + (alvo - antes) * k as f64 / 5.0) as f32);
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            std::thread::sleep(std::time::Duration::from_millis(700));
            let depois = ler().unwrap_or(-1.0);
            pede_volume(antes as f32);
            std::thread::sleep(std::time::Duration::from_millis(700));
            let devolvido = ler().unwrap_or(-1.0);
            r += &format!("antes: {antes:.3}\npedido: {alvo:.3}\nlido depois: {depois:.3}\ndevolvido: {devolvido:.3}\n");
            // o Spotify só aceita passos de 0,1 (0,75 vira 0,8)
            (depois - alvo).abs() <= 0.051 && (depois - antes).abs() > 0.1 && (devolvido - antes).abs() < 0.02
        }
        // escondida ou minimizada: a UIA não pode tocar nela (o painel vai pelo mixer)
        _ if !na_tela => {
            r += "janela fora da tela: volume pelo mixer\n";
            !ativo()
        }
        _ => {
            r += "sem o slider do Spotify\n";
            false
        }
    };
    r += if ok { "OK\n" } else { "FALHOU\n" };
    let _ = std::fs::write(out, r);
    if ok { 0 } else { 1 }
}

/// o SetValue sem o Spotify vir para a frente: o Chromium foca o slider para mexer nele e, com o direito de primeiro plano
/// que o clique na ilha dá ao Shell, a janela dele subia. Tranca a troca de primeiro plano durante a chamada e, se mesmo
/// assim a janela mudar (subir, sair do minimizado, aparecer), devolve exatamente como estava.
unsafe fn muda_sem_mostrar(h: HWND, rv: &IUIAutomationRangeValuePattern, v: f64) -> Result<()> {
    let frente = GetForegroundWindow();
    let (vis, min) = (IsWindowVisible(h).as_bool(), IsIconic(h).as_bool());
    let trancou = LockSetForegroundWindow(LSFW_LOCK).is_ok();
    let r = rv.SetValue(v);
    // o Chromium responde em seguida: vigia por 400 ms
    for _ in 0..20 {
        if frente != h && GetForegroundWindow() == h && !frente.is_invalid() {
            let _ = SetForegroundWindow(frente);
        }
        if !vis && IsWindowVisible(h).as_bool() {
            let _ = ShowWindow(h, SW_HIDE);
        } else if min && !IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if trancou {
        let _ = LockSetForegroundWindow(LSFW_UNLOCK);
    }
    r
}

fn trabalho() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let uia: Option<IUIAutomation> = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
    let Some(uia) = uia else {
        log!("spotify: a UI Automation não abriu; volume pelo mixer");
        RODANDO.store(false, Ordering::SeqCst);
        return;
    };
    let mut slider: Option<(HWND, IUIAutomationRangeValuePattern)> = None;
    let (mut procurou_at, mut tentativas, mut avisou_falta, mut avisou_achou) = (0u64, 0u32, false, false);
    let mut ocioso = agora();
    loop {
        {
            let g = EST.lock().unwrap();
            let _ = CV.wait_timeout(g, std::time::Duration::from_millis(100));
        }
        let t = agora();
        // escondida na bandeja ou minimizada: a UIA não toca nela (o painel usa o mixer); o elemento fica guardado
        let na_tela = slider.as_ref().map(|(h, _)| a_vista(*h));
        com(|e| e.achou = na_tela == Some(true));
        let (manda, olhando, ler) = com(|e| {
            let manda = if e.quer.is_some() && t - e.quer_at >= 150 { e.quer.take() } else { None };
            let olhando = t - e.olhando_at < 4000;
            (manda, olhando, olhando && t - e.lido_at >= 1000 && e.quer.is_none())
        });
        // acha o slider, só com a janela na tela (a 1ª árvore do Chromium pode vir vazia: tenta de novo em 1,5 s; depois
        // a cada 20 s)
        if slider.is_none() && (olhando || manda.is_some()) && t - procurou_at >= if tentativas < 3 { 1500 } else { 20_000 } && janelas_do_spotify().into_iter().any(a_vista) {
            procurou_at = t;
            tentativas += 1;
            slider = unsafe { acha_slider(&uia) };
            match &slider {
                Some(_) => {
                    tentativas = 0;
                    if !avisou_achou {
                        log!("spotify: volume pelo próprio app (UI Automation, slider de volume achado)");
                        avisou_achou = true;
                    }
                }
                None if tentativas == 3 && !avisou_falta => {
                    log!("spotify: o slider de volume do Spotify não apareceu na UI Automation; volume pelo mixer do Windows");
                    avisou_falta = true;
                }
                None => {}
            }
            com(|e| e.achou = slider.is_some());
        }
        let na_tela = slider.as_ref().is_some_and(|(h, _)| a_vista(*h));
        if let (Some(v), Some((h, rv)), true) = (manda, &slider, na_tela) {
            if unsafe { muda_sem_mostrar(*h, rv, v as f64) }.is_err() {
                // a janela mudou (o Spotify fechou ou recarregou): procura de novo
                slider = None;
                procurou_at = 0;
                com(|e| {
                    e.achou = false;
                    e.quer = Some(v);
                    e.quer_at = 0;
                });
            } else {
                // o Spotify arredonda em passos de 0,1: mostra o que ele aceitou
                let aceito = unsafe { rv.CurrentValue() }.ok();
                com(|e| {
                    if let (Some(a), None) = (aceito, e.quer) {
                        e.volume = Some((a as f32).clamp(0.0, 1.0));
                    }
                    e.lido_at = agora();
                });
            }
            ocioso = t;
        } else if ler && na_tela {
            if let Some((_, rv)) = &slider {
                match unsafe { rv.CurrentValue() } {
                    Ok(v) => com(|e| {
                        if e.quer.is_none() {
                            e.volume = Some((v as f32).clamp(0.0, 1.0));
                        }
                        e.lido_at = agora();
                    }),
                    Err(_) => {
                        slider = None;
                        procurou_at = 0;
                        com(|e| e.achou = false);
                    }
                }
            }
            ocioso = t;
        }
        // 30 s sem a Música à vista nem pedidos: a thread acaba (volta no próximo pedido; o slider é procurado de novo)
        let parado = com(|e| e.quer.is_none() && t - e.olhando_at > 4000);
        if !parado {
            ocioso = t;
        } else if t - ocioso > 30_000 {
            com(|e| e.achou = false);
            RODANDO.store(false, Ordering::SeqCst);
            if com(|e| e.quer.is_some() || agora() - e.olhando_at < 4000) && !RODANDO.swap(true, Ordering::SeqCst) {
                continue; // pediram enquanto fechava
            }
            break;
        }
    }
    drop(slider);
    drop(uia);
    unsafe { CoUninitialize() };
}
