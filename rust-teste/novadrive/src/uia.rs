//! Le a interface pela UI Automation (a mesma arvore que os leitores de tela usam) e clica/ativa
//! elementos sem mover o ponteiro quando o proprio controle oferece InvokePattern.
//! Regra de ouro herdada do Freefall (privacy.rs): o valor de um campo de senha NUNCA e lido.

use std::ffi::c_void;

use comum::windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::UI::Accessibility::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;

use crate::input;
use crate::No;

struct Sessao {
    uia: IUIAutomation,
}

fn sessao() -> Result<Sessao, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let uia = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("UI Automation is not available ({e})"))?;
        Ok(Sessao { uia })
    }
}

/// hwnd 0 = janela em primeiro plano
pub fn janela(hwnd: isize) -> Result<HWND, String> {
    unsafe {
        let h = if hwnd == 0 { GetForegroundWindow() } else { HWND(hwnd as *mut c_void) };
        if h.0.is_null() {
            return Err("no window in front".into());
        }
        Ok(h)
    }
}

pub fn titulo(h: HWND) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// acha uma janela visivel cujo titulo contenha o texto
pub fn achar_janela(needle: &str) -> Option<HWND> {
    struct Busca<'a> {
        needle: &'a str,
        achado: Option<HWND>,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let b = &mut *(l.0 as *mut Busca);
        if IsWindowVisible(h).as_bool() {
            let mut t = [0u16; 512];
            let n = GetWindowTextW(h, &mut t);
            let s = String::from_utf16_lossy(&t[..n.max(0) as usize]);
            if !s.trim().is_empty() && s.to_lowercase().contains(&b.needle.to_lowercase()) {
                b.achado = Some(h);
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut b = Busca { needle, achado: None };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut b as *mut Busca as isize));
    }
    b.achado
}

pub fn focar(h: HWND) -> Result<(), String> {
    input::focar(h)
}

fn papel(id: u32) -> &'static str {
    match id {
        50000 => "button",
        50001 => "calendar",
        50002 => "checkbox",
        50003 => "combobox",
        50004 => "edit",
        50005 => "link",
        50006 => "image",
        50007 => "listitem",
        50008 => "list",
        50009 => "menu",
        50010 => "menubar",
        50011 => "menuitem",
        50012 => "progressbar",
        50013 => "radio",
        50014 => "scrollbar",
        50015 => "slider",
        50016 => "spinner",
        50017 => "statusbar",
        50018 => "tab",
        50019 => "tabitem",
        50020 => "text",
        50021 => "toolbar",
        50022 => "tooltip",
        50023 => "tree",
        50024 => "treeitem",
        50025 => "custom",
        50026 => "group",
        50027 => "thumb",
        50028 => "datagrid",
        50029 => "dataitem",
        50030 => "document",
        50031 => "splitbutton",
        50032 => "window",
        50033 => "pane",
        50034 => "header",
        50035 => "headeritem",
        50036 => "table",
        50037 => "titlebar",
        50038 => "separator",
        50039 => "semanticzoom",
        50040 => "appbar",
        _ => "other",
    }
}

fn clicavel(tipo: u32) -> bool {
    matches!(tipo, 50000 | 50002 | 50005 | 50011 | 50013 | 50018 | 50019 | 50031)
}

fn dados(e: &IUIAutomationElement) -> Option<No> {
    unsafe {
        let tipo = e.CurrentControlType().ok()?;
        let nome = e.CurrentName().map(|s| s.to_string()).unwrap_or_default();
        let senha = e.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
        let caixa: RECT = e.CurrentBoundingRectangle().unwrap_or_default();
        if caixa.right <= caixa.left && caixa.bottom <= caixa.top {
            return None;
        }
        // a regra: senha nao tem valor lido nem mostrado
        let valor = if senha {
            Some("********".to_string())
        } else {
            e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()
                .and_then(|v| v.CurrentValue().ok())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty())
        };
        Some(No {
            nivel: 0,
            id: 0,
            papel: papel(tipo.0 as u32).to_string(),
            nome,
            valor,
            x: caixa.left,
            y: caixa.top,
            largura: caixa.right - caixa.left,
            altura: caixa.bottom - caixa.top,
            senha,
            clicavel: clicavel(tipo.0 as u32),
        })
    }
}

/// percorre a arvore da janela (largura limitada por profundidade e numero de nos)
pub fn arvore(h: HWND, profundidade: u32, max_nos: usize) -> Result<Vec<No>, String> {
    let s = sessao()?;
    unsafe {
        let raiz = s.uia.ElementFromHandle(h).map_err(|e| format!("cannot read that window ({e})"))?;
        let walker = s.uia.ControlViewWalker().map_err(|e| format!("no tree walker ({e})"))?;
        let mut saida = Vec::new();
        let mut id = 0usize;
        let mut pilha: Vec<(IUIAutomationElement, u32)> = vec![(raiz, 0)];
        while let Some((e, nivel)) = pilha.pop() {
            if nivel > profundidade || saida.len() >= max_nos {
                break;
            }
            if let Some(mut no) = dados(&e) {
                id += 1;
                no.nivel = nivel;
                no.id = id;
                saida.push(no);
            }
            if nivel == profundidade {
                continue;
            }
            // filhos: pega o primeiro e vai pelos irmaos, empilhando para a busca em profundidade
            let mut filhos = Vec::new();
            if let Ok(mut f) = walker.GetFirstChildElement(&e) {
                loop {
                    filhos.push(f.clone());
                    match walker.GetNextSiblingElement(&f) {
                        Ok(prox) => f = prox,
                        Err(_) => break,
                    }
                    if filhos.len() >= 200 {
                        break;
                    }
                }
            }
            for f in filhos.into_iter().rev() {
                pilha.push((f, nivel + 1));
            }
        }
        Ok(saida)
    }
}

/// primeiro elemento cujo nome contenha o texto (sem diferenciar maiusculas)
pub fn achar(h: HWND, texto: &str) -> Result<Option<No>, String> {
    let alvo = texto.to_lowercase();
    let nos = arvore(h, 8, 600)?;
    Ok(nos.into_iter().find(|n| n.nome.to_lowercase().contains(&alvo)))
}

/// ativa o elemento pelo nome: InvokePattern (sem mexer no ponteiro) ou clique no centro
pub fn clicar_no(h: HWND, texto: &str) -> Result<(), String> {
    let s = sessao()?;
    unsafe {
        let raiz = s.uia.ElementFromHandle(h).map_err(|e| format!("cannot read that window ({e})"))?;
        let walker = s.uia.ControlViewWalker().map_err(|e| format!("no tree walker ({e})"))?;
        let alvo = texto.to_lowercase();
        let mut pilha = vec![raiz];
        let mut vistos = 0;
        while let Some(e) = pilha.pop() {
            vistos += 1;
            if vistos > 800 {
                break;
            }
            if let Some(no) = dados(&e) {
                if !no.nome.to_lowercase().contains(&alvo) {
                    // continua descendo
                } else if let Ok(inv) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                    inv.Invoke().map_err(|err| format!("Invoke failed ({err})"))?;
                    return Ok(());
                } else if let Ok(t) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                    t.Toggle().map_err(|err| format!("Toggle failed ({err})"))?;
                    return Ok(());
                } else if let Ok(sel) = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                    sel.Select().map_err(|err| format!("Select failed ({err})"))?;
                    return Ok(());
                } else {
                    let _ = e.SetFocus();
                    let cx = no.x + no.largura / 2;
                    let cy = no.y + no.altura / 2;
                    input::click(cx, cy, input::Botao::Esquerdo, 1)?;
                    return Ok(());
                }
            }
            if let Ok(mut f) = walker.GetFirstChildElement(&e) {
                loop {
                    pilha.push(f.clone());
                    match walker.GetNextSiblingElement(&f) {
                        Ok(prox) => f = prox,
                        Err(_) => break,
                    }
                }
            }
        }
    }
    Err(format!("nothing named {texto} on screen"))
}

/// poe o foco num campo de texto pelo nome (ou no primeiro edit da janela)
pub fn focar_campo(h: HWND, nome: Option<&str>) -> Result<No, String> {
    let nos = arvore(h, 8, 600)?;
    let alvo = nome.map(|n| n.to_lowercase());
    let achado = nos
        .iter()
        .find(|n| n.papel == "edit" && alvo.as_ref().map(|a| n.nome.to_lowercase().contains(a)).unwrap_or(true))
        .cloned();
    let no = achado.ok_or_else(|| "no text field in that window".to_string())?;
    input::click(no.x + no.largura / 2, no.y + no.altura / 2, input::Botao::Esquerdo, 1)?;
    Ok(no)
}
