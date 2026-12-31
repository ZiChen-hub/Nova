//! --avaliacao=<报告文件>：从对话记录（registro-ia.jsonl）统计固定 20 个任务的
//! 成功率 / 平均步数 / 平均耗时 / 重复调用率，写出报告并与上一版基线（<报告文件>.resumo）比较。
//!
//! --avaliacao-executar=<报告文件>：无界面地把固定任务逐条交给 Jarvis 代理执行（真实工具循环，
//! 写进记录面板），只统计本次运行的记录，再产出报告与基线；可用 --avaliacao-ids=T03,T05 只跑子集。
//! 每个任务在独立子进程里运行（--avaliacao-tarefa=T0x），单个任务崩溃或超时不会拖垮整轮评测，
//! 父进程会为它补记一条失败轮次。运行进度写在 <报告文件>.progresso 末尾（追加）。

use comum::avaliacao::Preparo;
use std::io::Write;
use std::time::{Duration, Instant};

const ES_CONTINUOUS: u32 = 0x8000_0000;
const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;

#[link(name = "kernel32")]
extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
}

/// 评测全程要靠读屏判断结果：让显示器保持常亮，否则空闲关屏后截图全黑、任务会假失败
fn mantem_tela_ligada() {
    unsafe {
        let _ = SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    }
}

/// 屏幕是否锁着：锁屏时截图拿不到可见文字，任务会成片假失败，先别跑。
/// 不能看进程是否存在——LockApp.exe 平时也常驻；要看前台窗口是不是锁屏界面。
pub fn tela_bloqueada() -> bool {
    use comum::windows::Win32::Foundation::CloseHandle;
    use comum::windows::Win32::System::Threading::*;
    use comum::windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(ph) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut b = [0u16; 512];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, comum::windows::core::PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(ph);
        if !ok {
            return false;
        }
        let s = String::from_utf16_lossy(&b[..n as usize]);
        let exe = s.rsplit('\\').next().unwrap_or("").to_lowercase();
        exe == "lockapp.exe" || exe == "logonui.exe"
    }
}

const SISTEMA: &str = "You are Jarvis, the built-in assistant of Nova on the user's Windows PC. Do what the user asks on this PC using the available tools, then confirm in one short sentence in Chinese.";
/// 单个任务子进程的最长时间（秒）
const LIMITE_TAREFA: Duration = Duration::from_secs(180);

fn separa_ids(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

fn anexa_linha(arquivo: &str, linha: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(arquivo) {
        let _ = writeln!(f, "{linha}");
        let _ = f.flush();
    }
    println!("{linha}");
}

/// 结束这个程序的全部进程（评测自己打开的窗口，别让它污染下一条任务的前置状态）
fn fecha_processo(nome: &str) {
    use std::process::Stdio;
    let _ = std::process::Command::new("taskkill").args(["/F", "/IM", nome]).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// 删除用户目录下的相对路径；返回是否真的删掉了
fn apaga_arquivo(rel: &str) -> bool {
    let Some(home) = std::env::var_os("USERPROFILE") else { return false };
    std::fs::remove_file(std::path::PathBuf::from(home).join(rel)).is_ok()
}

/// 新版记事本会把上次的标签存在这里：不清掉，所谓的"空白记事本"会带着上轮的标签
fn limpa_sessao_notepad() {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_default();
    for sub in ["TabState", "WindowState"] {
        let d = std::path::Path::new(&base).join("Packages").join("Microsoft.WindowsNotepad_8wekyb3d8bbwe").join("LocalState").join(sub);
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(&p);
            } else {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

/// 内容固定的本地页面：读页面/滚动类任务每次读到的都是同一份文字
fn pagina_fixa() -> String {
    let p = std::env::temp_dir().join("nova-avaliacao-pagina.html");
    let html = "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>Nova 评测固定页面</title></head>\
<body><h1>Nova 评测固定页面</h1>\
<p>本页用于量化评测，每次内容都相同。</p>\
<p>第一段：这是一段用于测试浏览器读取能力的固定文字。</p>\
<p>第二段：页面标题是「Nova 评测固定页面」，正文包含三段固定内容。</p>"
        .to_string()
        + &"<p>第三段：填充文字，用于让页面可以向下滚动。</p>".repeat(60)
        + "<p id=\"fim\">最后一行：本页到此结束，末尾标记 NOVA-EVAL-END。</p></body></html>";
    let _ = std::fs::write(&p, html);
    p.to_string_lossy().into_owned()
}

/// 每条任务开始前把它要的环境复位做掉（关残留窗口、删临时产物、备一个空白记事本），
/// 这样每版跑同一批任务时的起点一致，步数/耗时才有可比性
fn aplica_preparo(t: &comum::avaliacao::Tarefa) -> Vec<String> {
    let mut feitos = Vec::new();
    for a in t.preparo {
        match a {
            Preparo::Fechar(nome) => {
                fecha_processo(nome);
                std::thread::sleep(Duration::from_millis(300));
                feitos.push(format!("关闭 {nome}"));
            }
            Preparo::Apagar(rel) => {
                let saiu = apaga_arquivo(rel);
                feitos.push(if saiu { format!("删除 {rel}") } else { format!("{rel} 本来不存在") });
            }
            Preparo::NotepadLimpo => {
                fecha_processo("notepad.exe");
                std::thread::sleep(Duration::from_millis(400));
                limpa_sessao_notepad();
                let _ = std::process::Command::new("notepad.exe").spawn();
                std::thread::sleep(Duration::from_millis(1600));
                feitos.push("重置为空白记事本（含标签会话）".to_string());
            }
            Preparo::PaginaFixa => {
                let p = pagina_fixa();
                let _ = std::process::Command::new("cmd").args(["/C", "start", "", &p]).spawn();
                std::thread::sleep(Duration::from_millis(3000));
                feitos.push("打开固定评测页面".to_string());
            }
        }
    }
    feitos
}

/// 上一版基线：优先 <报告>.resumo；没有就取同目录里最新的其它 .resumo（上一版的基线文件）
fn baseline_anterior(saida: &str) -> Option<comum::avaliacao::Resumo> {
    let base = format!("{saida}.resumo");
    if let Some(r) = std::fs::read_to_string(&base).ok().and_then(|s| comum::avaliacao::ler_resumo(&s)) {
        return Some(r);
    }
    let dir = std::path::Path::new(saida).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| std::path::Path::new("."));
    let mut v: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".resumo"))
        .filter_map(|e| {
            let t = e.metadata().ok()?.modified().ok()?;
            Some((t, e.path()))
        })
        .collect();
    v.sort();
    let (_, p) = v.pop()?;
    std::fs::read_to_string(&p).ok().and_then(|s| comum::avaliacao::ler_resumo(&s))
}

pub fn cli(saida: &str, desde_ms: u64) -> i32 {
    let mut chamadas = comum::registro::le();
    if desde_ms > 0 {
        // 只看某一时刻之后的轮次（分批跑同一轮评测时，把整轮的起点传进来）
        chamadas.retain(|c| c.ts_ms >= desde_ms);
    }
    let atual = comum::avaliacao::resumir_tarefas(&chamadas);
    let mut txt = comum::avaliacao::relatorio(&chamadas);
    if let Some(ant) = baseline_anterior(saida) {
        txt.push_str(&format!("\n{}\n", comum::avaliacao::compara(&ant, &atual)));
    }
    txt.push_str(&format!("\n基线：{}\n", comum::avaliacao::linha_resumo(&atual)));
    let base = format!("{saida}.resumo");
    let _ = std::fs::write(saida, &txt);
    let _ = std::fs::write(&base, comum::avaliacao::linha_resumo(&atual));
    print!("{txt}");
    0
}

/// 子进程入口：--avaliacao-tarefa=T03 --avaliacao-tarefa-saida=<文件>
/// 把结果写成三行：OK/ERRO、耗时毫秒、答复摘要；返回 0=完成 1=失败 2=不认识的 id
pub fn tarefa(id: &str, saida: &str) -> i32 {
    mantem_tela_ligada();
    if !saida.is_empty() {
        let log = format!("{saida}.log");
        let _ = std::fs::remove_file(&log);
        crate::shell::log_anexar(&log);
    }
    let Some(t) = comum::avaliacao::TAREFAS.iter().find(|t| t.id.eq_ignore_ascii_case(id.trim())) else {
        if !saida.is_empty() {
            let _ = std::fs::write(saida, format!("ERRO\n0\n没有这个固定任务 id：{id}\n"));
        }
        return 2;
    };
    crate::registro_live::comeca("jarvis", "评测", t.pedido);
    let t0 = Instant::now();
    let (r, erro) = crate::siri::pergunta_ilha(SISTEMA, t.pedido);
    crate::registro_live::termina(Some(&r), erro, false);
    let resumo: String = r.split_whitespace().collect::<Vec<_>>().join(" ");
    if !saida.is_empty() {
        let _ = std::fs::write(saida, format!("{}\n{}\n{}\n", if erro { "ERRO" } else { "OK" }, t0.elapsed().as_millis(), resumo));
    }
    if erro { 1 } else { 0 }
}

/// 父进程：逐个任务 spawn 独立子进程，统计本次运行，写报告；全量（20 条都跑）时才更新基线
pub fn executar(saida: &str, ids_txt: &str, pausa_ms: u64) -> i32 {
    mantem_tela_ligada();
    let ids = separa_ids(ids_txt);
    let prog = format!("{saida}.progresso");
    let _ = std::fs::remove_file(&prog);
    if crate::shell::setting("ilha_registro", "1") == "0" {
        anexa_linha(&prog, "ERRO 记录开关未开启（系统设置 > Siri 与 Jarvis > 记录）：评测需要记录数据，请先打开「记录」。");
        return 1;
    }
    if !crate::siri::agente_api_ativo() {
        anexa_linha(&prog, "ERRO 代理模式未开启：需要 ilha_ia_agente=1、ilha_ia_agente_api=1，并选择 OpenAI 兼容服务商（如 DeepSeek）。");
        return 1;
    }
    if tela_bloqueada() {
        anexa_linha(&prog, "ERRO 屏幕已锁定（检测到 LogonUI/LockApp）：评测靠读屏判断结果，请先解锁桌面再运行。");
        return 1;
    }
    let alvo: Vec<&comum::avaliacao::Tarefa> = comum::avaliacao::TAREFAS
        .iter()
        .filter(|t| ids.is_empty() || ids.iter().any(|x| x.eq_ignore_ascii_case(t.id)))
        .collect();
    if alvo.is_empty() {
        anexa_linha(&prog, "ERRO 没有匹配的固定任务 id（可用 T01–T20，逗号分隔）。");
        return 1;
    }
    let inicio = comum::registro::agora_ms();
    let pasta = format!("{saida}.tarefas");
    let _ = std::fs::create_dir_all(&pasta);
    let exe = std::env::current_exe().unwrap_or_default();
    // 记忆回滚：T10 每轮都会写一条偏好，跨轮累积会让 T11 越来越慢（已见过同名偏好叠到 5 条）。
    // 全量运行时先把记忆文件备份，跑完再放回去，用户真实数据不受影响。
    let memoria = std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Shell").join("assistente.bin");
    let memoria_bak = format!("{saida}.assistente.bak");
    let full = alvo.len() == comum::avaliacao::TAREFAS.len();
    let tem_backup = if full && memoria.exists() {
        let ok = std::fs::copy(&memoria, &memoria_bak).is_ok();
        if ok {
            anexa_linha(&prog, "[记忆] 已备份 assistente.bin，跑完恢复（避免每轮累积偏好条目）");
        }
        ok
    } else {
        false
    };
    anexa_linha(&prog, &format!("开始评测：{} 个任务（记录起始 {}）", alvo.len(), inicio));
    for (i, t) in alvo.iter().enumerate() {
        // 环境复位：保证每条任务的起点与上一版一致（否则残留窗口会把步数/耗时带偏）
        let feitos = aplica_preparo(t);
        if !feitos.is_empty() {
            anexa_linha(&prog, &format!("[前置复位] {} {}", t.id, feitos.join("；")));
        }
        let sub = format!("{pasta}\\{}.txt", t.id);
        let _ = std::fs::remove_file(&sub);
        let t0 = Instant::now();
        let mut saiu: Option<i32> = None;
        let mut timeout = false;
        let mut spawn_falhou = String::new();
        match std::process::Command::new(&exe)
            .arg(format!("--avaliacao-tarefa={}", t.id))
            .arg(format!("--avaliacao-tarefa-saida={sub}"))
            .spawn()
        {
            Ok(mut child) => loop {
                match child.try_wait() {
                    Ok(Some(st)) => {
                        saiu = st.code();
                        break;
                    }
                    Ok(None) => {
                        if t0.elapsed() >= LIMITE_TAREFA {
                            let _ = child.kill();
                            let _ = child.wait();
                            timeout = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    Err(_) => {
                        let _ = child.kill();
                        break;
                    }
                }
            },
            Err(e) => spawn_falhou = e.to_string(),
        }
        let dur_ms = t0.elapsed().as_millis() as u64;
        let txt = std::fs::read_to_string(&sub).unwrap_or_default();
        let linhas: Vec<&str> = txt.lines().collect();
        let ok = saiu == Some(0) && linhas.first() == Some(&"OK");
        let resumo: String = linhas.get(2).unwrap_or(&"").chars().take(120).collect();
        let motivo = if !spawn_falhou.is_empty() {
            format!("子进程启动失败：{spawn_falhou}")
        } else if timeout {
            "超时（子进程被终止）".to_string()
        } else if linhas.is_empty() {
            format!("子进程异常退出（code={saiu:?}）")
        } else if ok {
            "完成".to_string()
        } else {
            "失败".to_string()
        };
        if linhas.is_empty() {
            // 崩溃/超时没有写进记录：补一条失败轮次，统计里才有这一笔
            let agora = comum::registro::agora_ms();
            let c = comum::registro::Chamada {
                id: agora,
                ts_ms: agora,
                quem: "jarvis".into(),
                modo: "评测".into(),
                provedor: String::new(),
                modelo: String::new(),
                dur_ms,
                flags: comum::registro::FLAG_ERRO,
                pedido: t.pedido.to_string(),
                resposta: format!("评测子进程未完成：{motivo}"),
                tarefa: String::new(),
                capturas: Vec::new(),
                passos: Vec::new(),
            };
            comum::registro::anexa(&c);
        }
        anexa_linha(
            &prog,
            &format!(
                "[{}/{}] {} {} -> {} ({:.1}s) {}",
                i + 1,
                alvo.len(),
                t.id,
                t.pedido,
                motivo,
                dur_ms as f64 / 1000.0,
                resumo
            ),
        );
        if pausa_ms > 0 && i + 1 < alvo.len() {
            std::thread::sleep(Duration::from_millis(pausa_ms));
        }
    }
    // 只统计本次运行写进记录的轮次
    let chamadas: Vec<comum::registro::Chamada> = comum::registro::le().into_iter().filter(|c| c.ts_ms >= inicio).collect();
    let atual = comum::avaliacao::resumir_tarefas(&chamadas);
    let mut txt = comum::avaliacao::relatorio(&chamadas);
    let base = format!("{saida}.resumo");
    let anterior = std::fs::read_to_string(&base).ok().and_then(|s| comum::avaliacao::ler_resumo(&s));
    if let Some(ant) = anterior {
        txt.push_str(&format!("\n{}\n", comum::avaliacao::compara(&ant, &atual)));
    }
    txt.push_str(&format!("\n基线：{}\n", comum::avaliacao::linha_resumo(&atual)));
    let _ = std::fs::write(saida, &txt);
    if full {
        let _ = std::fs::write(&base, comum::avaliacao::linha_resumo(&atual));
    } else {
        anexa_linha(&prog, &format!("子集运行（{} 条），未更新基线文件。", alvo.len()));
    }
    // 记忆回滚：把评测前那份放回去，T10 写的偏好不留到下一轮
    if tem_backup {
        match std::fs::copy(&memoria_bak, &memoria) {
            Ok(_) => anexa_linha(&prog, "[记忆] 已恢复评测前的 assistente.bin"),
            Err(e) => anexa_linha(&prog, &format!("[记忆] 恢复失败（{e}），备份留在 {memoria_bak}")),
        }
    }
    anexa_linha(&prog, &format!("DONE 报告已写入 {saida}"));
    0
}

#[cfg(test)]
mod testes {
    use super::separa_ids;

    #[test]
    fn ids_sao_separados_e_limpos() {
        assert_eq!(separa_ids("T03, T05,,T15 "), vec!["T03", "T05", "T15"]);
        assert!(separa_ids("").is_empty());
        assert!(separa_ids(" , ").is_empty());
    }
}
