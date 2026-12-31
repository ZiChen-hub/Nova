//! O braco do Jarvis no Windows: le a tela pela UI Automation e mexe no mouse e no teclado de verdade,
//! pelo motor `nova-drive` (desenho herdado do Freefall, MIT). Antes de uma acao de risco o Nova
//! pergunta na hora, num dialogo modal do proprio Shell; Esc duas vezes para tudo.
//!
//! As ferramentas que o modelo ve (siri_agente_api.rs): drive_state, drive_tree, drive_find,
//! drive_act, drive_resume, drive_windows, drive_wait.

use std::sync::{Arc, OnceLock};

use nova_drive::{Acao, Consent, Motor, Risco};

struct ConfirmacaoNova;

static CONFIRMANDO: std::sync::Mutex<Option<std::sync::mpsc::Sender<bool>>> = std::sync::Mutex::new(None);

/// 语音“确认 / 不要”处理当前待确认的风险操作；返回 true 表示确实有等待中的确认
pub fn responde_confirmacao(ok: bool) -> bool {
    let tx = CONFIRMANDO.lock().ok().and_then(|mut g| g.take());
    if let Some(tx) = tx {
        let _ = tx.send(ok);
        // 关闭视觉告警（在主线程操作 Nova 告警）
        crate::shell::na_interface(Box::new(move || {
            crate::alertas::responder_voz(if ok { 1 } else { 0 });
        }));
        true
    } else {
        false
    }
}

impl Consent for ConfirmacaoNova {
    fn pedir(&self, risco: Risco, detalhe: &str) -> bool {
        let _ = risco;
        let p = crate::alertas::Pergunta {
            titulo: "Jarvis 操作确认".into(),
            info: format!("Jarvis 想要执行一个不可撤销的操作：\n\n{detalhe}\n\n允许这次操作吗？（也可以说“确认”或“不要”）"),
            botoes: vec![("取消".into(), 0), ("允许".into(), 0)],
            padrao: 1,
            cancelar: Some(0),
            ..Default::default()
        };
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        if let Ok(mut g) = CONFIRMANDO.lock() {
            *g = Some(tx.clone());
        }
        // 在主线程显示 Nova/macOS 风格告警，避免老式 Windows MessageBox；工具线程等待结果
        let (tx_show, rx_show) = std::sync::mpsc::channel::<bool>();
        crate::shell::na_interface(Box::new(move || {
            let ok = crate::alertas::perguntar(
                p,
                comum::windows::Win32::Foundation::HWND::default(),
                None,
                Box::new(move |i, _| {
                    let _ = tx.send(i == 1);
                }),
                None,
            );
            let _ = tx_show.send(ok);
        }));
        let mostrado = rx_show.recv_timeout(std::time::Duration::from_secs(15)).unwrap_or(false);
        if mostrado {
            let r = rx.recv_timeout(std::time::Duration::from_secs(120)).unwrap_or(false);
            if let Ok(mut g) = CONFIRMANDO.lock() {
                *g = None;
            }
            return r;
        }
        if let Ok(mut g) = CONFIRMANDO.lock() {
            *g = None;
        }
        // 极少数无法显示 Nova 告警时退回系统确认框，避免静默执行危险操作
        use comum::windows::Win32::UI::WindowsAndMessaging::*;
        let texto = format!("Jarvis 想要执行：{detalhe}\n\n允许这次操作吗？");
        let corpo = comum::wz(&texto);
        let titulo = comum::wz("Nova");
        unsafe {
            let r = MessageBoxW(
                None,
                comum::windows::core::PCWSTR(corpo.as_ptr()),
                comum::windows::core::PCWSTR(titulo.as_ptr()),
                MB_YESNO | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND,
            );
            r == IDYES
        }
    }
}

static MOTOR: OnceLock<Motor> = OnceLock::new();

fn motor() -> &'static Motor {
    MOTOR.get_or_init(|| {
        let m = Motor::novo(Arc::new(ConfirmacaoNova));
        let _ = m.ligar_ganchos();
        m
    })
}

/// o ajuste ilha_ia_agente_drive (padrao ligado)
pub fn ligado() -> bool {
    crate::shell::setting("ilha_ia_agente_drive", "1") == "1"
}

/// 用户是否刚接管了鼠标/键盘（点击、按住）。
/// 注意：不包含 `parado()`（两次 Esc 的停止状态在 `retomar` 之前一直是 true，算进来会让实时模式永久锁死）
pub fn usuario_assumiu() -> bool {
    let m = motor();
    m.pausado() || nova_drive::hooks::pessoa_segurando()
}

/// 用户重新开始（新的实时会话、或说“继续”）：清掉两次 Esc 的停止状态
pub fn retomar() {
    motor().retomar();
}

/// o Jarvis recebe as ferramentas drive_*
pub fn disponivel() -> bool {
    ligado()
}

fn texto(v: &serde_json::Value, chave: &str) -> Option<String> {
    v.get(chave).and_then(|x| x.as_str()).map(|s| s.to_string())
}

fn numero(v: &serde_json::Value, chave: &str) -> Option<i32> {
    v.get(chave).and_then(|x| x.as_i64()).map(|n| n as i32)
}

fn booleano(v: &serde_json::Value, chave: &str, padrao: bool) -> bool {
    v.get(chave).and_then(|x| x.as_bool()).unwrap_or(padrao)
}

/// 解析 Set-of-Mark 的 target_id / element_id / som_id / id（#N 或 N），返回最近一次 see/zoom 的元素
pub(crate) fn som_de_args(v: &serde_json::Value, chaves: &[&str]) -> Option<crate::visao::SomItem> {
    for k in chaves {
        if let Some(id) = v.get(*k) {
            let n = id.as_u64().map(|x| x as u32).or_else(|| id.as_str().and_then(|s| s.trim().trim_start_matches('#').parse().ok()));
            if let Some(s) = n.and_then(crate::visao::elemento_som) {
                return Some(s);
            }
        }
    }
    None
}

fn janela(v: &serde_json::Value) -> isize {
    match texto(v, "window").as_deref() {
        None | Some("foreground") | Some("screen") | Some("") => 0,
        Some(t) => nova_drive::uia::achar_janela(t).map(|h| h.0 as isize).unwrap_or(0),
    }
}

fn linha(n: &nova_drive::No) -> String {
    let mut s = format!("e{} {} \"{}\" {},{} {}x{}", n.id, n.papel, n.nome, n.x, n.y, n.largura, n.altura);
    if !n.a_id.is_empty() {
        s.push_str(&format!(" aid={}", n.a_id));
    }
    if n.senha {
        s.push_str(" [password]");
    } else if let Some(v) = &n.valor {
        let v: String = v.chars().take(120).collect();
        s.push_str(&format!(" = \"{v}\""));
    }
    if !n.habilitado {
        s.push_str(" [disabled]");
    }
    if n.focado {
        s.push_str(" [focused]");
    }
    if n.selecionado {
        s.push_str(" [selected]");
    }
    if n.fora_da_tela {
        s.push_str(" (offscreen)");
    }
    if n.clicavel {
        s.push_str(" *");
    }
    s
}

/// texto da busca (obrigatorio para achar e clicar)
fn alvo_texto(v: &serde_json::Value) -> Option<String> {
    texto(v, "target").or_else(|| texto(v, "text"))
}

fn indice(v: &serde_json::Value) -> usize {
    v.get("index").and_then(|x| x.as_i64()).unwrap_or(0).max(0) as usize
}

/// o centro de um elemento achado pelo texto (right_click/middle_click/hover por texto). Quando a UI Automation do
/// app não expõe nada (canvas, jogos, Electron, UI desenhada), o OCR da tela acha a caixa e o centro vira o ponto
/// 给标注工具用：在真实屏幕上找一段文字/控件的位置（新鲜 OCR 优先，其次遍历可见窗口 UIA）。
/// 返回屏幕像素 (x,y,w,h) 和来源说明；找不到返回 None。
pub(crate) fn caixa_por_texto(alvo: &str) -> Option<(i32, i32, i32, i32, String)> {
    let a = alvo.trim();
    if a.is_empty() {
        return None;
    }
    // 桌面快捷方式（微信、QQ、浏览器等）优先整体定位：图标本体 + 下方名称一起框住
    if let Some(c) = crate::visao::caixa_icone_desktop(a) {
        return Some(c);
    }
    let (linhas, _) = crate::visao::achar_ocr_clique(a);
    // 选最像目标的一段可见文字：完全匹配优先，其次文字长短（长句里包含词不算好目标）、面积小优先
    let alvo_n = crate::visao::normal(a);
    let mut melhor_ocr: Option<(i32, i32, i32, i32, String)> = None;
    let mut melhor_chave = (9i64, 9i64, i64::MAX);
    for l in linhas.iter().filter(|l| l.w > 0 && l.h > 0) {
        let ln = crate::visao::normal(&l.texto);
        let exato = if ln == alvo_n { 0 } else { 1 };
        let sobra = (ln.chars().count().saturating_sub(alvo_n.chars().count())) as i64;
        let chave = (exato, sobra, l.w as i64 * l.h as i64);
        if chave < melhor_chave {
            melhor_chave = chave;
            melhor_ocr = Some((l.x, l.y, l.w, l.h, format!("OCR \"{}\"", l.texto)));
        }
    }
    if let Some(c) = melhor_ocr {
        return Some(c);
    }
    let m = motor();
    let baixo = a.to_lowercase();
    let mut melhor: Option<(i32, i32, i32, i32, String, u8)> = None;
    for j in nova_drive::uia::janelas() {
        // 跳过 Nova 自己的对话/面板窗口（避免把聊天里提到的词当目标）
        if j.processo.eq_ignore_ascii_case("NovaShell.exe") && matches!(j.classe.as_str(), "ShellSiri" | "ShellIlha" | "ShellAlerta") {
            continue;
        }
        let Ok(nos) = m.achar_todos(j.hwnd as isize, a) else { continue };
        for n in nos {
            if n.fora_da_tela || !n.habilitado || n.largura <= 0 || n.altura <= 0 {
                continue;
            }
            let nome = n.nome.trim().to_string();
            let sc = if nome.to_lowercase() == baixo {
                0
            } else if n.clicavel {
                1
            } else {
                2
            };
            let melhor_sc = melhor.as_ref().map(|x| x.5).unwrap_or(9);
            if sc < melhor_sc {
                melhor = Some((n.x, n.y, n.largura, n.altura, nome.clone(), sc));
            }
            if sc == 0 {
                break;
            }
        }
    }
    melhor.map(|(x, y, w, h, n, _)| (x, y, w, h, format!("UIA \"{n}\"")))
}

fn centro_de(h: isize, alvo: &str, idx: usize) -> Result<(i32, i32, String), String> {
    let m = motor();
    if let Some(n) = m.achar(h, alvo)? {
        if !n.fora_da_tela && n.habilitado && n.largura > 0 && n.altura > 0 {
            let (cx, cy) = (n.x + n.largura / 2, n.y + n.altura / 2);
            crate::anotacao::mostrar_ponteiro(cx, cy);
            return Ok((cx, cy, n.nome));
        }
    }
    match centro_ocr(alvo, idx) {
        Some((x, y, t)) => Ok((x, y, t)),
        None => Err(format!("nothing named {alvo} on screen (UI Automation and OCR)")),
    }
}

/// o centro da linha do OCR que casa com o texto (índice = qual das que casam)
fn centro_ocr(alvo: &str, idx: usize) -> Option<(i32, i32, String)> {
    // 点击前用新鲜的整屏 OCR + 词级精确边框定位，避免点到整行中间或旧画面上的旧位置
    let (linhas, _) = crate::visao::achar_ocr_clique(alvo);
    let l = linhas.get(idx)?;
    // 小目标自动二次核对：放大目标周围重新 OCR，确认后再点
    if idx == 0 && (l.w <= 72 || l.h <= 24) {
        if let Some(r) = crate::visao::refina_ocr(alvo, l) {
            let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
            crate::anotacao::mostrar_ponteiro(cx, cy);
            return Some((cx, cy, r.texto));
        }
    }
    let (cx, cy) = (l.x + l.w / 2, l.y + l.h / 2);
    crate::anotacao::mostrar_ponteiro(cx, cy);
    Some((cx, cy, l.texto.clone()))
}

/// o texto do OCR numa linha só (a saída das ferramentas é linha a linha)
fn sem_quebra(t: &str) -> String {
    t.replace(['\r', '\n', '\t'], " ")
}

/// a UI Automation desta janela tem esse texto? (senão o OCR da tela decide)
fn uia_tem(h: isize, alvo: &str) -> bool {
    // 只有“可见且可用”的无障碍元素才算命中；隐藏/离屏/禁用的元素交给 OCR 兜底
    motor()
        .achar_todos(h, alvo)
        .map(|v| v.iter().any(|n| !n.fora_da_tela && n.habilitado && n.largura > 0 && n.altura > 0))
        .unwrap_or(false)
}

/// o texto clicado por OCR é de risco (enviar, pagar, apagar)? A trava da UI Automation não o vê: pergunta aqui,
/// com o mesmo diálogo, e a recusa é definitiva
fn confirma_risco_ocr(alvo: &str, x: i32, y: i32) -> Result<(), String> {
    if nova_drive::safety::risco_do_texto(alvo) == nova_drive::Risco::Grave {
        let detalhe = format!("click \"{alvo}\" at {x},{y} (text read from the screen with OCR)");
        if !motor().confirmar(&detalhe) {
            return Err(format!("NOT RUN: the user refused this action (click \"{alvo}\")."));
        }
    }
    Ok(())
}

/// espera o texto aparecer (ou sumir) olhando a UI Automation e o OCR da tela: é o "espero que X aconteça" que o
/// modelo declara junto da ação (verificação de verdade, não fé no clique)
fn espera_texto(h: isize, alvo: &str, aparecer: bool, segs: u64) -> bool {
    let fim = std::time::Instant::now() + std::time::Duration::from_millis(segs.clamp(500, 30_000));
    loop {
        if crate::ilha_live::cancelado() {
            return false;
        }
        let tem = uia_tem(h, alvo) || !crate::visao::achar_ocr(alvo).0.is_empty();
        if tem == aparecer {
            return true;
        }
        if std::time::Instant::now() >= fim {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(350));
    }
}

/// executa uma ferramenta drive_* e devolve o texto para o modelo
pub fn executar(tool: &str, args: &str) -> String {
    // nível de permissão: "só leitura" não deixa clicar nem digitar
    if tool == "drive_act" && !crate::permissoes::pode_agir() {
        let r = crate::permissoes::recusa(tool);
        crate::permissoes::auditar(tool, args, &r);
        return r;
    }
    // 真人式接管/自动续做（实时与非实时通用）：用户正在操作键鼠时先等停手（最多 3.5 秒），
    // 几乎同时进入的取消令牌会让长步骤立刻退出。
    if matches!(tool, "drive_act" | "drive_wait") && !(crate::ilha_live::cancelado() || crate::siri::ag_cancelado()) {
        if usuario_assumiu() {
            let t0 = std::time::Instant::now();
            let mut avisou = false;
            while usuario_assumiu() && t0.elapsed() < std::time::Duration::from_millis(3500) {
                if crate::ilha_live::cancelado() || crate::siri::ag_cancelado() {
                    return "CANCELLED: the user cancelled while waiting.".into();
                }
                if !avisou {
                    crate::log!("drive: 用户正在使用鼠标/键盘，等待停手后自动继续（sayhand 续做）…");
                    avisou = true;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if usuario_assumiu() {
                return "USER_TOOK_OVER: the user is still using the mouse/keyboard. Paused; wait for their instruction (or say 继续).".into();
            }
            crate::log!("drive: 用户已停手，自动继续执行剩余步骤");
        }
    }
    if crate::ilha_live::cancelado() || crate::siri::ag_cancelado() {
        return "CANCELLED: the user said stop/cancel. Do nothing; wait for their next instruction.".into();
    }
    let v: serde_json::Value = serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
    // plano curto numa só chamada (ideia do sayhand): steps=[{action:...}, {action:...}] executa em ordem, para no
    // primeiro erro ou verificação falha e devolve o resultado de cada passo (menos idas e voltas com o modelo)
    if tool == "drive_act" {
        if let Some(steps) = v.get("steps").and_then(|s| s.as_array()) {
            if !steps.is_empty() {
                let mut out = String::new();
                let mut feitos = 0usize;
                let total = steps.len().min(30);
                for (i, passo) in steps.iter().take(total).enumerate() {
                    // 用户说“停/算了/取消”时立刻作废剩余步骤（实时/非实时都生效）
                    if crate::ilha_live::cancelado() || crate::siri::ag_cancelado() {
                        out.push_str(&format!("(cancelled by user at step {}/{total})\n", i + 1));
                        break;
                    }
                    let txt = executar("drive_act", &passo.to_string());
                    out.push_str(&format!("step {}: {}\n", i + 1, txt));
                    feitos += 1;
                    if txt.starts_with("ERROR") || txt.starts_with("BLOCKED") || txt.starts_with("NOT RUN") || txt.contains("verify=failed") {
                        out.push_str(&format!("(stopped at step {}/{total}: fix that and continue with the remaining steps)", i + 1));
                        break;
                    }
                }
                if feitos == total {
                    out.push_str(&format!("steps_done={feitos}/{total}"));
                }
                return out;
            }
        }
    }
    let m = motor();
    let saida = match tool {
        "drive_state" => {
            let estado = if m.parado() {
                "stopped_by_user"
            } else if m.pausado() {
                "paused_user_input"
            } else {
                "ready"
            };
            // estado de ambiente (percepcao continua leve, sem screenshot): janela da frente, processo, ponteiro e tela
            use comum::windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};
            let (mx, my) = nova_drive::input::posicao();
            let fg = nova_drive::uia::janelas().into_iter().find(|j| j.primeiro_plano);
            let tela = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
            let frente = match fg {
                Some(j) => format!("{}{} ({}), \"{}\"", j.hwnd, if j.minimizada { " minimized" } else { "" }, j.processo, j.titulo),
                None => "(none)".to_string(),
            };
            format!(
                "state={estado} locked={} screen={}x{} virtual={}x{}@{},{} cursor={},{} foreground_window={} {}\n(locked=0 表示桌面可用：LogonUI/LockApp 进程平时也常驻，不要据此判断锁屏)",
                crate::avaliacao::tela_bloqueada() as u8,
                tela.0, tela.1, tela.4, tela.5, tela.2, tela.3, mx, my, frente, crate::visao::resumo_estado()
            )
        }
        "drive_resume" => {
            // 两次 Esc 的停止只有用户能解除（新提问/新会话/说“继续”）；模型自己不能恢复，否则会违背用户的停止
            if m.parado() {
                "STILL STOPPED: the user pressed Esc twice and only they can resume (by asking again). Do not act.".to_string()
            } else {
                m.religar();
                "resumed".to_string()
            }
        }
        "drive_windows" => {
            let filtro = texto(&v, "filter").map(|s| s.to_lowercase()).unwrap_or_default();
            let lista = nova_drive::uia::janelas();
            let mut s = String::new();
            let mut n = 0;
            for j in lista.iter() {
                if !filtro.is_empty() && !j.titulo.to_lowercase().contains(&filtro) && !j.processo.to_lowercase().contains(&filtro) {
                    continue;
                }
                n += 1;
                if n > 40 {
                    break;
                }
                s.push_str(&format!(
                    "hwnd={} \"{}\"{} ({}{})\n",
                    j.hwnd,
                    j.titulo,
                    if j.primeiro_plano { " [front]" } else { "" },
                    j.processo,
                    if j.minimizada { ", minimized" } else { "" }
                ));
            }
            if n == 0 {
                format!("no visible window matches \"{filtro}\"")
            } else {
                // inclui os limites da tela/area de trabalho virtual: coordenadas de clique sao pixels dessa tela
                use comum::windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};
                let (w, h, vx, vy, vw, vh) = unsafe {
                    (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
                };
                format!("screen={w}x{h} virtual={vw}x{vh} at {vx},{vy}\n{}\nwindows={n}\n{s}", crate::visao::layout_monitores())
            }
        }
        "drive_tree" => {
            let h = janela(&v);
            let prof = numero(&v, "max_depth").unwrap_or(6).clamp(1, 14) as u32;
            let max = numero(&v, "max_nodes").unwrap_or(60).clamp(1, 800) as usize;
            let cru = booleano(&v, "raw", false);
            match m.arvore_ex(h, prof, max, cru) {
                Ok(nos) => {
                    let titulo = nova_drive::uia::janela(h).map(|w| nova_drive::uia::titulo(w)).unwrap_or_default();
                    let mut s = format!("window=\"{titulo}\" nodes={}\n", nos.len());
                    for n in nos.iter() {
                        s.push_str(&linha(n));
                        s.push('\n');
                    }
                    if nos.len() >= max {
                        s.push_str("(truncated: raise max_nodes or narrow max_depth)\n");
                    }
                    if nos.len() <= 2 {
                        s.push_str("(this window exposes almost nothing: try raw=true, or use drive_windows + run_powershell instead)\n");
                    }
                    s
                }
                Err(e) => format!("ERROR: {e}"),
            }
        }
        "drive_find" => {
            crate::visao::marca_olhar();
            let h = janela(&v);
            let Some(alvo) = alvo_texto(&v) else { return "ERROR: text is required".into() };
            // 桌面快捷方式（如微信/QQ）：整体框 = 图标 + 名称，标注时不能只标名称文字
            let icone = crate::visao::caixa_icone_desktop(&alvo);
            match m.achar_todos(h, &alvo) {
                Ok(nos) if nos.is_empty() => {
                    // a UI Automation desta janela não vê o texto: o OCR da tela acha a caixa (e o ponto do clique)
                    let (linhas, fonte) = crate::visao::achar_ocr(&alvo);
                    if linhas.is_empty() && icone.is_none() {
                        return format!("not found: {alvo} (UI Automation and OCR both found nothing; call drive_see to see the screen)");
                    }
                    let mut s = format!("not in the accessibility tree; found on screen by OCR (source={fonte}) matches={}\n", linhas.len());
                    let mut idx = 0usize;
                    if let Some((x, y, w, h, desc)) = icone {
                        s.push_str(&format!(
                            "[{idx}] [desktop icon+label] {desc} whole box {},{} {}x{} (includes the icon above AND its name below; use these x,y,w,h to annotate the whole shortcut) *\n",
                            x, y, w, h
                        ));
                        s.push_str("(mark with target='<name>' resolves to this whole icon+label box automatically; do NOT mark only the text line)\n");
                        idx += 1;
                    }
                    for l in linhas.iter().take(12) {
                        s.push_str(&format!("[{idx}] text=\"{}\" at {},{},{}x{} center {},{} *\n", sem_quebra(&l.texto), l.x, l.y, l.w, l.h, l.x + l.w / 2, l.y + l.h / 2));
                        idx += 1;
                    }
                    if linhas.len() > 1 {
                        s.push_str("(several match: pass index to click the right one)\n");
                    }
                    s.push_str("(click it with drive_act action=click target=... — it clicks the OCR box center)\n");
                    s
                }
                Ok(nos) => {
                    let mut s = format!("matches={}\n", nos.len());
                    let mut idx = 0usize;
                    if let Some((x, y, w, h, desc)) = icone {
                        s.push_str(&format!("[{idx}] [desktop icon+label] {desc} whole box {},{} {}x{} (use this box to annotate the whole shortcut: icon + name) *\n", x, y, w, h));
                        s.push_str("(mark with target='<name>' resolves to this whole icon+label box automatically)\n");
                        idx += 1;
                    }
                    for n in nos.iter().take(12) {
                        s.push_str(&format!("[{idx}] {}\n", linha(n)));
                        idx += 1;
                    }
                    if nos.len() > 1 {
                        s.push_str("(several match: pass index to click the right one)\n");
                    }
                    s
                }
                Err(e) => format!("ERROR: {e}"),
            }
        }
        "drive_wait" => {
            let espera = (v.get("timeout_ms").and_then(|x| x.as_i64()).unwrap_or(8000).clamp(500, 60000) / 1000).max(1) as u64;
            let aparecer = booleano(&v, "appear", true);
            let tipo = texto(&v, "for").unwrap_or_default();
            let titulo_janela = texto(&v, "window");
            match tipo.as_str() {
                "window" | "window_gone" => {
                    let Some(t) = titulo_janela else { return "ERROR: wait for window needs window (a title substring)".into() };
                    let quer = tipo == "window";
                    let acao = Acao::EsperarJanela { titulo: t, aparecer: quer, segundos: espera };
                    match m.fazer(0, acao) {
                        Ok(msg) => msg,
                        Err(e) => format!("ERROR: {e}"),
                    }
                }
                // texto na tela pelo OCR: vale para canvas, jogos, vídeo, PDFs e qualquer app fora da UI Automation
                "text" | "text_gone" => {
                    let Some(alvo) = alvo_texto(&v) else { return "ERROR: wait for text needs text".into() };
                    let quer = tipo == "text";
                    format!("{}\n(OCR)", crate::visao::esperar_ocr(&alvo, quer, espera))
                }
                _ => {
                    let Some(alvo) = alvo_texto(&v) else { return "ERROR: wait needs text".into() };
                    let h = janela(&v);
                    let acao = Acao::EsperarElemento { texto: alvo, aparecer, segundos: espera };
                    match m.fazer(h, acao) {
                        Ok(msg) => msg,
                        Err(e) => format!("ERROR: {e}"),
                    }
                }
            }
        }
        "drive_act" => {
            let h = janela(&v);
            let acao = texto(&v, "action").unwrap_or_default();
            let idx = indice(&v);
            let acao = match acao.as_str() {
                // 剪贴板读写工具（工具生态）：读取用户剪贴板文本 / 写入文本
                "clipboard_get" | "read_clipboard" => {
                    let t = comum::clipboard_get_text(Default::default()).unwrap_or_default();
                    let out = format!("clipboard ({} chars): {}", t.chars().count(), t.chars().take(4000).collect::<String>());
                    crate::permissoes::auditar(tool, args, &out);
                    return out;
                }
                "clipboard_set" | "write_clipboard" | "copy_text" => {
                    let t = texto(&v, "text").unwrap_or_default();
                    if t.is_empty() {
                        return "ERROR: clipboard_set needs text".into();
                    }
                    let ok = comum::clipboard_set_text(Default::default(), &t);
                    let out = if ok { format!("clipboard set ({} chars)", t.chars().count()) } else { "ERROR: could not write the clipboard".to_string() };
                    crate::permissoes::auditar(tool, args, &out);
                    return out;
                }
                // por texto: a UI Automation primeiro (InvokePattern, sem mexer no ponteiro); se ela não vê o texto
                // (canvas, jogo, Electron, UI desenhada), o OCR acha a caixa e o clique vai no centro dela
                "click" | "double_click" => {
                    let duplo = acao == "double_click";
                    if let Some(s) = som_de_args(&v, &["target_id", "element_id", "som_id", "id"]) {
                        let (x, y) = (s.x + s.w / 2, s.y + s.h / 2);
                        if let Err(e) = confirma_risco_ocr(&s.texto, x, y) {
                            return e;
                        }
                        if duplo { Acao::DuploClick { x, y } } else { Acao::Click { x, y } }
                    } else if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        if duplo { Acao::DuploClick { x, y } } else { Acao::Click { x, y } }
                    } else if let Some(t) = alvo_texto(&v) {
                        if uia_tem(h, &t) {
                            if duplo { Acao::DuploClickNoTexto { texto: t, indice: idx } } else if idx > 0 { Acao::ClickNoTextoIndice { texto: t, indice: idx } } else { Acao::ClickNoTexto { texto: t } }
                        } else {
                            match centro_ocr(&t, idx) {
                                Some((x, y, _)) => {
                                    if let Err(e) = confirma_risco_ocr(&t, x, y) {
                                        return e;
                                    }
                                    if duplo { Acao::DuploClick { x, y } } else { Acao::Click { x, y } }
                                }
                                None => return format!("ERROR: nothing named {t} on screen (UI Automation found nothing and OCR did not read it; call drive_see to look at the screen)"),
                            }
                        }
                    } else {
                        return format!("ERROR: {acao} needs target text or x,y");
                    }
                }
                "right_click" | "middle_click" | "move" | "hover" => {
                    let (x, y) = if let Some(s) = som_de_args(&v, &["target_id", "element_id", "som_id", "id"]) {
                        (s.x + s.w / 2, s.y + s.h / 2)
                    } else if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        (x, y)
                    } else if let Some(t) = alvo_texto(&v) {
                        match centro_de(h, &t, idx) {
                            Ok((x, y, _)) => {
                                if !uia_tem(h, &t) {
                                    if let Err(e) = confirma_risco_ocr(&t, x, y) {
                                        return e;
                                    }
                                }
                                (x, y)
                            }
                            Err(e) => return format!("ERROR: {e}"),
                        }
                    } else {
                        return format!("ERROR: {acao} needs target text or x,y");
                    };
                    match acao.as_str() {
                        "right_click" => Acao::BotaoDireito { x, y },
                        "middle_click" => Acao::MeioClick { x, y },
                        "move" => Acao::Mover { x, y },
                        _ => Acao::Hover { x, y },
                    }
                }
                "type" => match texto(&v, "text") {
                    Some(t) => {
                        // textos longos vao pela area de transferencia na hora (digitar letra a letra demora e perde letras)
                        if t.chars().count() > 400 {
                            Acao::Colar(t)
                        } else {
                            Acao::Digitar(t)
                        }
                    }
                    None => return "ERROR: type needs text".into(),
                },
                "paste" => match texto(&v, "text") {
                    Some(t) => Acao::Colar(t),
                    None => return "ERROR: paste needs text".into(),
                },
                "keys" => match texto(&v, "keys") {
                    Some(t) => Acao::Teclas(t),
                    None => return "ERROR: keys needs keys (e.g. ctrl+s)".into(),
                },
                "mouse_down" | "mouse_up" => {
                    let b = match texto(&v, "button").unwrap_or_default().to_lowercase().as_str() {
                        "right" | "direito" | "右" => nova_drive::input::Botao::Direito,
                        "middle" | "meio" | "中" => nova_drive::input::Botao::Meio,
                        _ => nova_drive::input::Botao::Esquerdo,
                    };
                    // 可选 x,y：先把指针移到目标位置再按下/松开
                    if let (Some(x), Some(y)) = (numero(&v, "x"), numero(&v, "y")) {
                        let mv = m.fazer(h, Acao::Mover { x, y });
                        if let Err(e) = mv {
                            return format!("ERROR: {e}");
                        }
                    }
                    if acao == "mouse_down" { Acao::BotaoAbaixo(b) } else { Acao::BotaoAcima(b) }
                }
                "hold" | "key_down" => match texto(&v, "keys").or_else(|| texto(&v, "key")) {
                    Some(t) => Acao::Segurar(t),
                    None => return "ERROR: hold needs keys (e.g. ctrl, shift)".into(),
                },
                "release" | "key_up" => match texto(&v, "keys").or_else(|| texto(&v, "key")) {
                    Some(t) => Acao::Soltar(t),
                    None => return "ERROR: release needs keys (e.g. ctrl, shift)".into(),
                },
                "scroll" => {
                    let dir = texto(&v, "direction").unwrap_or_else(|| "up".into());
                    let passos = numero(&v, "amount").unwrap_or(3).clamp(1, 30) as u32;
                    if dir == "left" || dir == "right" {
                        Acao::RolarH { para_direita: dir == "right", passos }
                    } else {
                        let cima = dir != "down";
                        match (numero(&v, "x"), numero(&v, "y")) {
                            (Some(x), Some(y)) => Acao::RolarEm { x, y, para_cima: cima, passos },
                            _ => Acao::Rolar { para_cima: cima, passos },
                        }
                    }
                }
                "drag" => {
                    // 跨应用文件搬运：支持坐标 from/to、x,y,to_x,to_y，或按屏幕文字/控件名 from_target/to_target
                    let ponto = |k_x: &str, k_y: &str, arr: &str, alvo_keys: &[&str]| -> Option<(i32, i32)> {
                        let ids: &[&str] = if arr == "from" { &["from_id", "source_id", "from_target_id"] } else { &["to_id", "dest_id", "to_target_id"] };
                        if let Some(s) = som_de_args(&v, ids) {
                            return Some((s.x + s.w / 2, s.y + s.h / 2));
                        }
                        if let (Some(x), Some(y)) = (numero(&v, k_x), numero(&v, k_y)) {
                            return Some((x, y));
                        }
                        if let Some(a) = v.get(arr).and_then(|a| a.as_array()).filter(|a| a.len() == 2) {
                            return Some((a[0].as_i64().unwrap_or(0) as i32, a[1].as_i64().unwrap_or(0) as i32));
                        }
                        for k in alvo_keys {
                            if let Some(t) = texto(&v, k) {
                                if let Ok((x, y, _)) = centro_de(h, &t, idx) {
                                    return Some((x, y));
                                }
                                if let Some((x, y, w, hh, _)) = crate::drive::caixa_por_texto(&t) {
                                    return Some((x + w / 2, y + hh / 2));
                                }
                            }
                        }
                        None
                    };
                    let de = ponto("x", "y", "from", &["from_target", "from_text", "source_target", "source"]).or_else(|| {
                        if let Some(t) = texto(&v, "from_target").or_else(|| texto(&v, "source")) {
                            crate::drive::caixa_por_texto(&t).map(|(x, y, w, hh, _)| (x + w / 2, y + hh / 2))
                        } else {
                            None
                        }
                    });
                    let ate = ponto("to_x", "to_y", "to", &["to_target", "to_text", "target_text", "dest_target"]).or_else(|| {
                        if let Some(t) = texto(&v, "to_target").or_else(|| texto(&v, "to_text")) {
                            crate::drive::caixa_por_texto(&t).map(|(x, y, w, hh, _)| (x + w / 2, y + hh / 2))
                        } else if let Some(t) = texto(&v, "to_window").or_else(|| texto(&v, "window")) {
                            nova_drive::uia::achar_janela(&t).and_then(|w| {
                                use comum::windows::Win32::Foundation::RECT;
                                use comum::windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
                                let mut r = RECT::default();
                                unsafe { GetWindowRect(w, &mut r).ok()? };
                                Some(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
                            })
                        } else {
                            None
                        }
                    });
                    let (Some(de), Some(ate)) = (de, ate) else {
                        return "ERROR: drag needs from [x,y] + to [x,y] (or x,y,to_x,to_y), or from_target/to_target text, or to_window (window title), optional copy=true (Ctrl) / move=true (Shift) / hold_ms".into();
                    };
                    let modo = {
                        let m = texto(&v, "mode").or_else(|| texto(&v, "modifier")).unwrap_or_default().to_lowercase();
                        if booleano(&v, "copy", false) || matches!(m.as_str(), "copy" | "ctrl" | "copiar" | "复制") {
                            Some("ctrl".to_string())
                        } else if booleano(&v, "move", false) || matches!(m.as_str(), "move" | "shift" | "mover" | "移动") {
                            Some("shift".to_string())
                        } else {
                            None
                        }
                    };
                    let espera_ms = numero(&v, "hold_ms").or_else(|| numero(&v, "espera_ms")).unwrap_or(320).clamp(120, 3000) as u64;
                    Acao::Arrastar { de, ate, modo, espera_ms }
                }
                "focus" => match texto(&v, "window") {
                    Some(t) => Acao::FocarJanela { titulo: t },
                    None => return "ERROR: focus needs window".into(),
                },
                "launch" => match texto(&v, "app").or_else(|| texto(&v, "target")).or_else(|| texto(&v, "text")) {
                    Some(t) => {
                        let e_url = t.to_lowercase().starts_with("http://") || t.to_lowercase().starts_with("https://");
                        let e_caminho = t.contains('\\') || t.contains('/') || t.contains(':');
                        if !e_url && !e_caminho {
                            // nome de app (ex.: "Spotify", "微信"): procura nas AppsFolder como o @open faz
                            if let Some((alvo, nome)) = crate::ilha::resolve_app_nome(&t) {
                                crate::assistente::registra_uso(&format!("app {nome}"));
                                Acao::Abrir(format!("shell:AppsFolder\\{alvo}"))
                            } else {
                                Acao::Abrir(t)
                            }
                        } else {
                            if e_url {
                                if let Some(host) = t.split("//").nth(1).and_then(|x| x.split('/').next()) {
                                    if !host.is_empty() {
                                        crate::assistente::registra_uso(&format!("site {}", host.trim_start_matches("www.")));
                                    }
                                }
                            }
                            Acao::Abrir(t)
                        }
                    }
                    None => return "ERROR: launch needs app (a name, a path or a URL)".into(),
                },
                "pause" => Acao::Pausa { ms: numero(&v, "ms").unwrap_or(500).clamp(0, 10000) as u64 },
                "window_state" => {
                    let Some(t) = texto(&v, "window").or_else(|| texto(&v, "target")) else {
                        return "ERROR: window_state needs window (a title substring)".into();
                    };
                    let estado = texto(&v, "state").unwrap_or_else(|| "max".into());
                    Acao::EstadoJanela { titulo: t, estado }
                }
                outro => return format!("ERROR: unknown action {outro}"),
            };
            // hover e pausa não mexem na tela: não vale gastar uma leitura neles
            let olhar_depois = !matches!(acao, Acao::Pausa { .. } | Acao::Hover { .. } | Acao::Mover { .. });
            // 自绘指针显示目标位置 + 滚动时让已有标注跟着内容移动（SayHand track）
            match &acao {
                Acao::Click { x, y } | Acao::DuploClick { x, y } | Acao::BotaoDireito { x, y } | Acao::MeioClick { x, y } => {
                    crate::anotacao::mostrar_ponteiro_clique(*x, *y);
                }
                Acao::Mover { x, y } | Acao::Hover { x, y } => {
                    crate::anotacao::mostrar_ponteiro(*x, *y);
                }
                Acao::RolarEm { x, y, .. } => {
                    crate::anotacao::mostrar_ponteiro(*x, *y);
                }
                Acao::Rolar { para_cima, passos } => {
                    let d = *passos as f32 * 80.0;
                    crate::anotacao::rolar_marcas(0.0, if *para_cima { d } else { -d });
                }
                Acao::RolarH { para_direita, passos } => {
                    let d = *passos as f32 * 80.0;
                    crate::anotacao::rolar_marcas(if *para_direita { -d } else { d }, 0.0);
                }
                Acao::Teclas(t) => {
                    let tl = t.to_lowercase();
                    if tl == "pagedown" || tl == "pgdn" || tl == "space" {
                        crate::anotacao::rolar_marcas(0.0, -650.0);
                    } else if tl == "pageup" || tl == "pgup" {
                        crate::anotacao::rolar_marcas(0.0, 650.0);
                    }
                }
                _ => {}
            }
            let antes_tela = if olhar_depois && booleano(&v, "observe", true) { crate::visao::impressao_tela() } else { None };
            let mut saida = match m.fazer(h, acao) {
                Ok(msg) => msg,
                Err(e) => format!("ERROR: {e}"),
            };
            // a verificação que o modelo pediu junto da ação: "espero que X apareça (ou suma)"
            let exp = texto(&v, "expect").filter(|t| !t.trim().is_empty());
            let exp_gone = texto(&v, "expect_gone").filter(|t| !t.trim().is_empty());
            let ms = numero(&v, "expect_ms").unwrap_or(4000).clamp(500, 30_000) as u64;
            let mut verif = String::new();
            if !saida.starts_with("ERROR") && !saida.starts_with("NOT RUN") {
                if let Some(t) = exp.as_ref() {
                    let ok = espera_texto(h, t, true, ms);
                    verif = if ok { format!("verify=ok (\"{t}\" appeared)") } else { format!("verify=failed (\"{t}\" did not appear in {ms} ms)") };
                } else if let Some(t) = exp_gone.as_ref() {
                    let ok = espera_texto(h, t, false, ms);
                    verif = if ok { format!("verify=ok (\"{t}\" is gone)") } else { format!("verify=failed (\"{t}\" is still on screen after {ms} ms)") };
                }
            }
            // o ciclo fechado (do MiniSkydive): a saída de cada ação já traz o que está na tela depois dela — o modelo
            // não precisa de um drive_see extra para saber se o clique funcionou
            if olhar_depois && booleano(&v, "observe", true) && !saida.starts_with("ERROR") && !saida.starts_with("NOT RUN") {
                std::thread::sleep(std::time::Duration::from_millis(140));
                // 自动等画面落定（加载完成/弹窗出现），再把新画面交给模型；比固定 160ms 更接近真人
                crate::visao::espera_assentar(1800);
                let linhas = numero(&v, "observe_lines").unwrap_or(8).clamp(2, 24) as usize;
                let obs = crate::visao::observacao(linhas);
                if !obs.is_empty() {
                    saida.push_str("\n---\n");
                    saida.push_str(&obs);
                }
                // 动作前后屏幕指纹对比：动作没有引起任何变化时明确提示模型（避免盲点/重复盲试）
                if let Some(a) = antes_tela {
                    if let Some(b) = crate::visao::impressao_tela() {
                        if a == b && verif.is_empty() {
                            saida.push_str("\nverify=no_visible_change (screen fingerprint is identical before and after; if a change was expected, inspect with drive_see/drive_zoom or try another approach instead of repeating this exact call)");
                        } else if a != b && verif.is_empty() {
                            saida.push_str("\nverify=screen_changed (visible change detected)");
                        }
                    }
                }
            }
            if !verif.is_empty() {
                saida.push_str("\n");
                saida.push_str(&verif);
                if verif.starts_with("verify=failed") {
                    saida.push_str("\n(the action did not have the expected effect: look at the screen state above, pick another way — scroll it into view, use the exact label, or try drive_see/drive_tree — instead of repeating the same call)");
                }
            }
            saida
        }
        outro => format!("ERROR: unknown tool {outro}"),
    };
    // auditoria: o que foi executado, com o nível de permissão em vigor
    if matches!(tool, "drive_act" | "drive_wait" | "drive_resume") {
        crate::permissoes::auditar(tool, args, &saida);
    }
    // gravando uma macro: cada ação que deu certo entra na sequência
    if !saida.starts_with("ERROR") && !saida.starts_with("BLOCKED") && !saida.starts_with("NOT RUN") {
        crate::macros::grava(tool, args);
    }
    saida
}
