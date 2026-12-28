//! Le a interface pela UI Automation (a mesma arvore que os leitores de tela usam) e clica/ativa
//! elementos sem mover o ponteiro quando o proprio controle oferece InvokePattern.
//! Regra de ouro herdada do Freefall (privacy.rs): o valor de um campo de senha NUNCA e lido.
//!
//! 2026-12: alem do nome e do valor, cada no traz o AutomationId, a classe, se esta habilitado, se tem o
//! foco, se esta selecionado e se esta fora da area visivel (precisa rolar). A busca aceita os quatro
//! campos e devolve quantos casaram, para o modelo saber quando o texto e ambiguo.

use std::ffi::c_void;

use comum::windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, WPARAM};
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

fn classe(h: HWND) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// acha uma janela visivel cujo titulo contenha o texto
pub fn achar_janela(needle: &str) -> Option<HWND> {
    achar_janelas(needle).into_iter().next()
}

/// todas as janelas visiveis com o texto no titulo (a primeira e a de cima)
pub fn achar_janelas(needle: &str) -> Vec<HWND> {
    struct Busca<'a> {
        needle: &'a str,
        achados: Vec<HWND>,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let b = &mut *(l.0 as *mut Busca);
        if IsWindowVisible(h).as_bool() {
            let mut t = [0u16; 512];
            let n = GetWindowTextW(h, &mut t);
            let s = String::from_utf16_lossy(&t[..n.max(0) as usize]);
            if !s.trim().is_empty() && s.to_lowercase().contains(&b.needle.to_lowercase()) {
                b.achados.push(h);
            }
        }
        BOOL(1)
    }
    let mut b = Busca { needle, achados: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut b as *mut Busca as isize));
    }
    b.achados
}

/// uma janela de primeiro nivel, para a lista de janelas
pub struct JanelaInfo {
    pub hwnd: isize,
    pub titulo: String,
    pub classe: String,
    pub primeiro_plano: bool,
    pub minimizada: bool,
    pub processo: String,
}

/// as janelas visiveis (com titulo) em z-order, a da frente primeiro
pub fn janelas() -> Vec<JanelaInfo> {
    struct Busca {
        fora: Vec<JanelaInfo>,
        frente: HWND,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let b = &mut *(l.0 as *mut Busca);
        if !IsWindowVisible(h).as_bool() {
            return BOOL(1);
        }
        let mut t = [0u16; 512];
        let n = GetWindowTextW(h, &mut t);
        let s = String::from_utf16_lossy(&t[..n.max(0) as usize]).trim().to_string();
        if s.is_empty() {
            return BOOL(1);
        }
        let mut p = 0u32;
        let _ = GetWindowThreadProcessId(h, Some(&mut p));
        b.fora.push(JanelaInfo {
            hwnd: h.0 as isize,
            titulo: s,
            classe: classe(h),
            primeiro_plano: h == b.frente,
            minimizada: IsIconic(h).as_bool(),
            processo: nome_processo(p),
        });
        BOOL(1)
    }
    let frente = unsafe { GetForegroundWindow() };
    let mut b = Busca { fora: Vec::new(), frente };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut b as *mut Busca as isize));
    }
    b.fora.truncate(80);
    b.fora
}

fn nome_processo(pid: u32) -> String {
    use comum::windows::Win32::System::Threading::*;
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut b = [0u16; 512];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, comum::windows::core::PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = comum::windows::Win32::Foundation::CloseHandle(h);
        if !ok {
            return String::new();
        }
        let s = String::from_utf16_lossy(&b[..n as usize]);
        s.rsplit('\\').next().unwrap_or("").to_string()
    }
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

/// controles que quase sempre respondem a um clique (nao gasta chamada de pattern)
fn clicavel_por_papel(tipo: u32) -> bool {
    matches!(tipo, 50000 | 50002 | 50005 | 50011 | 50013 | 50018 | 50019 | 50031)
}

/// papeis que as vezes aceitam Invoke/Toggle/Select (listas, abas virtuais, cards): pergunta ao controle
fn clicavel_por_pattern(tipo: u32) -> bool {
    matches!(tipo, 50007 | 50020 | 50024 | 50025 | 50026 | 50029 | 50033)
}

fn aceita_acao(e: &IUIAutomationElement) -> bool {
    unsafe {
        e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).is_ok()
            || e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).is_ok()
            || e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).is_ok()
            || e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId).is_ok()
    }
}

fn dados(e: &IUIAutomationElement) -> Option<No> {
    unsafe {
        let tipo = e.CurrentControlType().ok()?;
        let tid = tipo.0 as u32;
        let nome = e.CurrentName().map(|s| s.to_string()).unwrap_or_default();
        let a_id = e.CurrentAutomationId().map(|s| s.to_string()).unwrap_or_default();
        let cls = e.CurrentClassName().map(|s| s.to_string()).unwrap_or_default();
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
        let habilitado = e.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(true);
        let focado = e.CurrentHasKeyboardFocus().map(|b| b.as_bool()).unwrap_or(false);
        let selecionado = e
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .ok()
            .and_then(|p| p.CurrentIsSelected().ok())
            .map(|b| b.as_bool())
            .unwrap_or(false);
        let fora = e.CurrentIsOffscreen().map(|b| b.as_bool()).unwrap_or(false);
        let clicavel = clicavel_por_papel(tid) || (clicavel_por_pattern(tid) && aceita_acao(e));
        Some(No {
            nivel: 0,
            id: 0,
            papel: papel(tid).to_string(),
            nome,
            valor,
            a_id,
            classe: cls,
            x: caixa.left,
            y: caixa.top,
            largura: caixa.right - caixa.left,
            altura: caixa.bottom - caixa.top,
            senha,
            clicavel,
            habilitado,
            focado,
            selecionado,
            fora_da_tela: fora,
        })
    }
}

/// percorre a arvore da janela (largura limitada por profundidade e numero de nos)
pub fn arvore(h: HWND, profundidade: u32, max_nos: usize) -> Result<Vec<No>, String> {
    arvore_ex(h, profundidade, max_nos, false)
}

/// `cru`: anda pela arvore crua (RawViewWalker), que mostra o que o ControlView esconde (nos sem papel,
/// itens virtuais de listas). Sem `cru`, o ControlView, que e o que os leitores de tela usam.
pub fn arvore_ex(h: HWND, profundidade: u32, max_nos: usize, cru: bool) -> Result<Vec<No>, String> {
    let s = sessao()?;
    unsafe {
        let raiz = s.uia.ElementFromHandle(h).map_err(|e| format!("cannot read that window ({e})"))?;
        let walker = if cru {
            s.uia.RawViewWalker().map_err(|e| format!("no raw tree walker ({e})"))?
        } else {
            s.uia.ControlViewWalker().map_err(|e| format!("no tree walker ({e})"))?
        };
        let mut saida = Vec::new();
        let mut id = 0usize;
        let mut pilha: Vec<(IUIAutomationElement, u32)> = vec![(raiz, 0)];
        while let Some((e, nivel)) = pilha.pop() {
            if saida.len() >= max_nos {
                break;
            }
            if let Some(mut no) = dados(&e) {
                id += 1;
                no.nivel = nivel;
                no.id = id;
                saida.push(no);
            }
            if nivel >= profundidade {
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
                    if filhos.len() >= 300 {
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

/// o texto de busca casa com o nome, o valor, o AutomationId ou a classe?
fn casa(no: &No, alvo: &str) -> bool {
    no.nome.to_lowercase().contains(alvo)
        || no.a_id.to_lowercase().contains(alvo)
        || no.classe.to_lowercase().contains(alvo)
        || no.valor.as_ref().map(|v| v.to_lowercase().contains(alvo)).unwrap_or(false)
}

/// 候选元素排序：优先完整匹配、可见且可用、可点击、面积小（按钮优先于整行容器），避免点到隐藏/无关控件
fn chave_candidato(n: &No, alvo: &str) -> (u8, u8, u8, u8, u8, i64, i32) {
    let nome = n.nome.to_lowercase();
    let exato = if nome == alvo { 0 } else if nome.starts_with(alvo) { 1 } else { 2 };
    let fora = if n.fora_da_tela || n.largura <= 0 || n.altura <= 0 { 1 } else { 0 };
    let desab = if n.habilitado { 0 } else { 1 };
    let clic = if n.clicavel { 0 } else { 1 };
    let vazio = if nome.is_empty() && n.a_id.is_empty() { 1 } else { 0 };
    let area = (n.largura.max(1) as i64) * (n.altura.max(1) as i64);
    (fora, desab, exato, clic, vazio, area, n.y)
}

/// todos os elementos que casam, ordenados por qualidade (o modelo escolhe pelo indice quando ha varios)
pub fn achar_todos(h: HWND, texto: &str) -> Result<Vec<No>, String> {
    let alvo = texto.to_lowercase();
    let mut nos: Vec<No> = arvore(h, 10, 1200)?.into_iter().filter(|n| casa(n, &alvo)).collect();
    nos.sort_by_key(|n| chave_candidato(n, &alvo));
    Ok(nos)
}

/// primeiro elemento cujo nome/valor/id/classe contenha o texto (sem diferenciar maiusculas)
pub fn achar(h: HWND, texto: &str) -> Result<Option<No>, String> {
    Ok(achar_todos(h, texto)?.into_iter().next())
}

/// o elemento sob um ponto da tela (para saber o que um clique por coordenada vai atingir)
pub fn elemento_em(x: i32, y: i32) -> Option<No> {
    let s = sessao().ok()?;
    unsafe {
        let e = s.uia.ElementFromPoint(POINT { x, y }).ok()?;
        dados(&e)
    }
}

/// o controle mais interno da janela que contem o ponto (mais confiavel que o ponto global: nao depende
/// do desktop de entrada nem do DPI) — descarta os que nao tem nome
pub fn elemento_em_janela(h: HWND, x: i32, y: i32) -> Option<No> {
    let nos = arvore(h, 12, 1500).ok()?;
    nos.into_iter()
        .filter(|n| !n.nome.trim().is_empty() && x >= n.x && x < n.x + n.largura && y >= n.y && y < n.y + n.altura)
        .min_by_key(|n| (n.largura.max(1) as i64) * (n.altura.max(1) as i64))
}

/// ativa o elemento (indice = qual dos que casam): Invoke/Toggle/Select, ExpandCollapse, ou clique no centro.
/// `vezes` = 2 faz duplo clique quando cai no clique.
pub fn ativar(h: HWND, texto: &str, indice: usize, vezes: u32) -> Result<String, String> {
    let s = sessao()?;
    unsafe {
        let raiz = s.uia.ElementFromHandle(h).map_err(|e| format!("cannot read that window ({e})"))?;
        let walker = s.uia.ControlViewWalker().map_err(|e| format!("no tree walker ({e})"))?;
        let alvo = texto.to_lowercase();
        let mut pilha = vec![raiz];
        let mut vistos = 0;
        let mut candidatos: Vec<(No, IUIAutomationElement)> = Vec::new();
        while let Some(e) = pilha.pop() {
            vistos += 1;
            if vistos > 2000 {
                break;
            }
            if let Some(no) = dados(&e) {
                if casa(&no, &alvo) {
                    candidatos.push((no, e.clone()));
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
        // 先排序再选：可见、可用、完整匹配、可点击、面积小的优先，避免隐藏/无关或大容器的误点
        candidatos.sort_by_key(|(n, _)| chave_candidato(n, &alvo));
        let Some((no, e)) = candidatos.into_iter().nth(indice) else {
            return Err(format!("nothing named {texto} on screen"));
        };
        if !no.habilitado {
            return Err(format!("REFUSED: \"{}\" exists but is disabled", if no.nome.is_empty() { &no.a_id } else { &no.nome }));
        }
        if no.senha {
            return Err("REFUSED: that is a password field".into());
        }
        if let Ok(inv) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            inv.Invoke().map_err(|err| format!("Invoke failed ({err})"))?;
            return Ok(format!("invoked \"{}\" ({})", no.nome, no.papel));
        }
        if let Ok(t) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            t.Toggle().map_err(|err| format!("Toggle failed ({err})"))?;
            return Ok(format!("toggled \"{}\" ({})", no.nome, no.papel));
        }
        if let Ok(sel) = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
            sel.Select().map_err(|err| format!("Select failed ({err})"))?;
            return Ok(format!("selected \"{}\" ({})", no.nome, no.papel));
        }
        // lista/arvore/menu: abre o no antes de clicar
        if let Ok(ec) = e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
            if ec.Expand().is_ok() {
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
        }
        // rola ate ele quando esta fora da area visivel
        if let Ok(si) = e.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId) {
            let _ = si.ScrollIntoView();
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        let no2 = dados(&e).unwrap_or(no.clone());
        let _ = e.SetFocus();
        let cx = no2.x + no2.largura / 2;
        let cy = no2.y + no2.altura / 2;
        input::click(cx, cy, input::Botao::Esquerdo, vezes)?;
        Ok(format!("clicked \"{}\" ({}) at {cx},{cy}", no2.nome, no2.papel))
    }
}

/// ativa o elemento pelo nome: InvokePattern (sem mexer no ponteiro) ou clique no centro
pub fn clicar_no(h: HWND, texto: &str) -> Result<(), String> {
    ativar(h, texto, 0, 1).map(|_| ())
}

/// poe o foco num campo de texto pelo nome (ou no primeiro edit da janela)
pub fn focar_campo(h: HWND, nome: Option<&str>) -> Result<No, String> {
    let nos = arvore(h, 10, 1200)?;
    let alvo = nome.map(|n| n.to_lowercase());
    let achado = nos
        .iter()
        .find(|n| n.papel == "edit" && alvo.as_ref().map(|a| n.nome.to_lowercase().contains(a) || n.a_id.to_lowercase().contains(a)).unwrap_or(true))
        .cloned();
    let no = achado.ok_or_else(|| "no text field in that window".to_string())?;
    if no.fora_da_tela {
        // fora da area visivel: foca e rola
        if let Ok(n2) = focar_campo_por_indice(h, &no) {
            return Ok(n2);
        }
    }
    input::click(no.x + no.largura / 2, no.y + no.altura / 2, input::Botao::Esquerdo, 1)?;
    Ok(no)
}

fn focar_campo_por_indice(h: HWND, alvo: &No) -> Result<No, String> {
    let s = sessao()?;
    unsafe {
        let raiz = s.uia.ElementFromHandle(h).map_err(|e| format!("cannot read that window ({e})"))?;
        let walker = s.uia.ControlViewWalker().map_err(|e| format!("no tree walker ({e})"))?;
        let mut pilha = vec![raiz];
        let mut vistos = 0;
        while let Some(e) = pilha.pop() {
            vistos += 1;
            if vistos > 2000 {
                break;
            }
            if let Some(no) = dados(&e) {
                if no.papel == "edit" && no.x == alvo.x && no.y == alvo.y && no.nome == alvo.nome {
                    let _ = e.SetFocus();
                    if let Ok(si) = e.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId) {
                        let _ = si.ScrollIntoView();
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    return Ok(dados(&e).unwrap_or(no));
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
    Err("field moved away".into())
}

/// espera ate `segundos` por um elemento cujo nome/valor/id contenha `texto` (ou por ele sumir)
pub fn esperar_elemento(h: HWND, texto: &str, aparecer: bool, segundos: u64) -> Result<No, String> {
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(segundos.clamp(1, 60));
    loop {
        let achado = achar(h, texto)?;
        match (achado, aparecer) {
            (Some(n), true) => return Ok(n),
            (None, false) => {
                return Ok(No {
                    nivel: 0,
                    id: 0,
                    papel: String::new(),
                    nome: format!("{texto} is gone"),
                    valor: None,
                    a_id: String::new(),
                    classe: String::new(),
                    x: 0,
                    y: 0,
                    largura: 0,
                    altura: 0,
                    senha: false,
                    clicavel: false,
                    habilitado: true,
                    focado: false,
                    selecionado: false,
                    fora_da_tela: false,
                })
            }
            _ => {}
        }
        if std::time::Instant::now() > limite {
            return Err(if aparecer { format!("{texto} did not appear in {segundos}s") } else { format!("{texto} is still there after {segundos}s") });
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

/// maximiza, minimiza, restaura, fecha ou leva a janela para a frente (por titulo)
pub fn estado_janela(titulo: &str, estado: &str) -> Result<String, String> {
    let h = achar_janela(titulo).ok_or_else(|| format!("no window titled {titulo}"))?;
    unsafe {
        match estado {
            "max" | "maximize" | "maximizar" => {
                let _ = ShowWindow(h, SW_MAXIMIZE);
                Ok(format!("maximized \"{titulo}\""))
            }
            "min" | "minimize" | "minimizar" => {
                let _ = ShowWindow(h, SW_MINIMIZE);
                Ok(format!("minimized \"{titulo}\""))
            }
            "restore" | "restaurar" => {
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
                Ok(format!("restored \"{titulo}\""))
            }
            "close" | "fechar" => {
                if PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0)).is_err() {
                    return Err(format!("could not close \"{titulo}\""));
                }
                Ok(format!("close requested for \"{titulo}\""))
            }
            outro => Err(format!("unknown window state {outro} (max, min, restore, close)")),
        }
    }
}

/// espera uma janela com o titulo aparecer (ou sumir)
pub fn esperar_janela(titulo: &str, aparecer: bool, segundos: u64) -> Result<HWND, String> {    let limite = std::time::Instant::now() + std::time::Duration::from_secs(segundos.clamp(1, 60));
    loop {
        let achada = achar_janela(titulo);
        if aparecer && achada.is_some() {
            return Ok(achada.unwrap_or_default());
        }
        if !aparecer && achada.is_none() {
            return Ok(HWND::default());
        }
        if std::time::Instant::now() > limite {
            return Err(if aparecer { format!("window \"{titulo}\" did not appear in {segundos}s") } else { format!("window \"{titulo}\" is still open after {segundos}s") });
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
