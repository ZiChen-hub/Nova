//! Tarefas em segundo plano ("o Jarvis que se divide"): pedidos longos ou complexos (um resumo de livro inteiro, um
//! relatório, um PDF, uma página interativa) não podem prender a conversa nem estourar o tempo de uma resposta.
//!
//! Fluxo:
//! - `deve_background(q)` reconhece o pedido (palavras como "em segundo plano / termine e me avise", ou um pedido longo
//!   com cara de entregável: resumo, documento, PDF, HTML, código, revisão, relatório...);
//! - `inicia(q, origem)` responde na hora, cria `%LOCALAPPDATA%\Nova\tarefas\<id>\` e roda numa thread:
//!   - delegando ao Codex CLI ou ao Claude Code CLI quando existem e o pedido é de produção longa (documento/código);
//!   - ou ao agente interno (Nova Drive + PowerShell) usando o mesmo serviço de IA configurado;
//!   - ao terminar, chama `ilha::tarefa_concluida` (aviso na Ilha, voz para o Jarvis, resumo e pasta de saída).
//! O estado fica em arquivos (`status.txt`, `resultado.txt`), então não some com um reinício.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use comum::*;
use crate::log;

static SEQ: AtomicU64 = AtomicU64::new(1);

pub fn pasta_padrao() -> PathBuf {
    std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("tarefas")
}
fn base() -> PathBuf {
    let custom = crate::shell::setting("ilha_tarefas_dir", "");
    let p = if custom.trim().is_empty() { pasta_padrao() } else { PathBuf::from(custom.trim()) };
    let _ = std::fs::create_dir_all(&p);
    p
}
/// a pasta onde ficam as tarefas em segundo plano (botão dos Ajustes)
pub fn pasta_base() -> PathBuf {
    base()
}
fn agora() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// o pedido é para fazer em segundo plano? (pelo tamanho e/ou pelas palavras do usuário)
pub fn deve_background(q: &str) -> bool {
    let t = q.trim();
    if t.chars().count() < 16 {
        return false;
    }
    let l = t.to_lowercase();
    // pedido explícito de segundo plano / aviso ao terminar
    if ["后台", "背景", "分身在", "分身去", "完成后通知我", "做完通知我", "弄完通知我", "完成后告诉我", "in background", "em segundo plano"].iter().any(|w| l.contains(w)) {
        return true;
    }
    if t.chars().count() < 70 {
        return false;
    }
    // pedido longo com cara de produção de conteúdo/arquivo/software
    let kws = [
        "总结", "整理", "生成", "编写", "撰写", "写一份", "写一篇", "写个", "文档", "报告", "PDF", "pdf", "HTML", "html", "网页", "复习", "试卷", "测试卷", "习题", "笔记", "教案",
        "课件", "PPT", "幻灯片", "代码", "程序", "项目", "脚本", "方案", "计划书", "论文", "翻译整", "全书", "整本书", "重点", "大纲", "思维导图",
    ];
    kws.iter().any(|k| t.contains(k))
}

/// começa uma tarefa em segundo plano; devolve a resposta imediata para a conversa.
/// `origem`: "jarvis" (avisa falando), "siri" (só texto) ou "remoto"
pub fn inicia(q: String, origem: &str) -> String {
    let id = SEQ.fetch_add(1, Ordering::SeqCst);
    let carimbo = agora() % 100000;
    let pasta = base().join(format!("t-{carimbo}-{id}"));
    let _ = std::fs::create_dir_all(&pasta);
    let _ = std::fs::write(pasta.join("pedido.txt"), &q);
    let _ = std::fs::write(pasta.join("status.txt"), "working");
    let titulo: String = q.chars().take(38).collect::<String>().replace(['\r', '\n'], " ");
    log!("tarefas: #{} iniciada ({} letras): {}", carimbo, q.chars().count(), titulo);
    let origem = origem.to_string();
    let pasta2 = pasta.clone();
    std::thread::spawn(move || {
        unsafe {
            let _ = comum::windows::Win32::System::Com::CoInitializeEx(None, comum::windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let (motor, saida) = executa(&q, &pasta2, &origem);
        let resumo: String = saida.chars().rev().take(220).collect::<Vec<_>>().into_iter().rev().collect::<String>().replace(['\r', '\n'], " ");
        let _ = std::fs::write(pasta2.join("status.txt"), "done");
        let _ = std::fs::write(pasta2.join("resultado.txt"), &saida);
        log!("tarefas: #{} concluída via {motor} ({} letras): {}", carimbo, saida.chars().count(), resumo.chars().take(120).collect::<String>());
        let arquivos = lista_arquivos(&pasta2);
        let dir = pasta2.to_string_lossy().to_string();
        let resumo2 = resumo.clone();
        let origem2 = origem.clone();
        let titulo2 = titulo.clone();
        crate::shell::na_interface(Box::new(move || {
            crate::ilha::tarefa_concluida(&titulo2, &resumo2, &dir, &arquivos, &origem2);
        }));
    });
    format!("收到。这个任务比较复杂，我已经把它转到后台去做了（任务 #{carimbo}）。你可以先做别的事，完成后我会通知你；结果会放在任务文件夹里。")
}

fn executa(q: &str, pasta: &Path, origem: &str) -> (String, String) {
    let l = q.to_lowercase();
    // pedido de produção longa (documento, código, página, PDF...): prefere um CLI de agente local, que pode trabalhar
    // dezenas de minutos e escrever arquivos grandes
    let longo = q.chars().count() >= 120
        && ["总结", "整理", "生成", "编写", "文档", "报告", "pdf", "html", "网页", "复习", "试卷", "代码", "项目", "ppt", "幻灯片", "全书", "整本书", "论文", "笔记"]
            .iter()
            .any(|k| l.contains(k));
    if longo {
        let pref = crate::shell::setting("ilha_tarefas_cli", "auto");
        match pref.as_str() {
            "interno" => {}
            "dsh" => {
                if let Some(saida) = roda_dsh(q, pasta) {
                    return ("DSH".into(), saida);
                }
            }
            "trae" => {
                if let Some(saida) = roda_trae(q, pasta) {
                    return ("Trae CN".into(), saida);
                }
            }
            "codex" => {
                if let Some(saida) = roda_codex(q, pasta) {
                    return ("Codex".into(), saida);
                }
            }
            "claude" => {
                if let Some(saida) = roda_claude(q, pasta) {
                    return ("Claude Code".into(), saida);
                }
            }
            _ => {
                // 本机装了 DSH 就用 DSH（失败后不自动弹 Trae 窗口）；没有 DSH 才看 Trae / 旧 CLI
                if acha_dsh().is_some() {
                    if let Some(saida) = roda_dsh(q, pasta) {
                        return ("DSH".into(), saida);
                    }
                } else if acha_trae().is_some() {
                    if let Some(saida) = roda_trae(q, pasta) {
                        return ("Trae CN".into(), saida);
                    }
                } else {
                    if let Some(saida) = roda_codex(q, pasta) {
                        return ("Codex".into(), saida);
                    }
                    if let Some(saida) = roda_claude(q, pasta) {
                        return ("Claude Code".into(), saida);
                    }
                }
            }
        }
    }
    // agente interno (mesmo cérebro configurado, com ferramentas do PC)
    let sistema = format!(
        "You are the background worker of Nova's assistant, running a long task for the user on their Windows PC. Work steadily and finish the job by yourself; do not ask the user questions. The working folder for this task is {} — put every deliverable file (PDF, HTML, Markdown, code, images) inside it, creating files with run_powershell (for example a PowerShell or Python script that writes the file). If the task asks for a document or an interactive page, really produce the file(s), not just an explanation. When finished, reply with a short summary in the user's language: what you created (file names) and the key points. Never type passwords; before anything truly destructive ask instead of doing it.",
        pasta.display()
    );
    let (r, erro) = crate::siri::tarefa_ia(&sistema, q);
    if erro && r.is_empty() {
        return ("agente interno".into(), "后台任务没有完成：AI 服务返回了空结果。请把请求拆小一点，或在「Siri 与 Jarvis → 后台任务」里改用 DSH / Trae CN 智能体。".into());
    }
    let _ = origem;
    ("agente interno".into(), r)
}

fn lista_arquivos(pasta: &Path) -> String {
    let mut v: Vec<String> = std::fs::read_dir(pasta)
        .ok()
        .map(|it| {
            it.flatten()
                .filter(|e| e.path().is_file())
                .filter(|e| !matches!(e.file_name().to_string_lossy().as_ref(), "pedido.txt" | "status.txt" | "resultado.txt"))
                .map(|e| format!("{} ({} KB)", e.file_name().to_string_lossy(), e.metadata().map(|m| m.len() / 1024).unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.truncate(8);
    v.join(", ")
}

/// acha o Codex CLI (o mesmo `acha_codex` do resto do app)
fn acha(exe: &str) -> Option<String> {
    if exe == "codex" {
        return crate::siri::acha_codex();
    }
    let out = std::process::Command::new("cmd").args(["/C", &format!("where {exe}")]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    s.lines().next().map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

fn prompt_cli(q: &str, pasta: &Path) -> String {
    format!(
        "{q}\n\n---\nYou are working as a background task for the user on their Windows PC. Your current working directory is {}. Create every deliverable as real files inside this directory (e.g. a PDF, an HTML file, Markdown). If the request is about studying, make the document detailed, well structured and truly useful (with diagrams if you can render them, examples and practice questions with answers). Work for as long as needed to finish; do not ask questions. When you are done, write a short final message in Chinese summarizing what you produced and the file names.",
        pasta.display()
    )
}

fn roda_cli(cmdline: &str, prompt: &str, pasta: &Path, timeout_s: u64, envs: &[(&str, String)]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    log!("tarefas: rodando CLI em {}: {}", pasta.display(), cmdline.chars().take(120).collect::<String>());
    let mut comando = std::process::Command::new("cmd");
    comando.args(["/C", cmdline]).current_dir(pasta).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).creation_flags(0x0800_0000);
    for (k, v) in envs {
        comando.env(k, v);
    }
    let mut ch = comando.spawn().ok()?;
    if let Some(mut e) = ch.stdin.take() {
        let _ = e.write_all(prompt.as_bytes());
        let _ = e.flush();
    }
    // lê as duas saídas em paralelo para não travar o pipe
    let (mut so, mut se) = (ch.stdout.take()?, ch.stderr.take()?);
    let t_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let fim = std::time::Instant::now() + std::time::Duration::from_secs(timeout_s);
    let mut ok = false;
    loop {
        match ch.try_wait() {
            Ok(Some(st)) => {
                ok = st.success();
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if std::time::Instant::now() >= fim {
            log!("tarefas: CLI passou do tempo ({timeout_s} s); encerrando");
            let _ = ch.kill();
            let _ = ch.wait();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let out = String::from_utf8_lossy(&t_out.join().unwrap_or_default()).to_string();
    let err = String::from_utf8_lossy(&t_err.join().unwrap_or_default()).to_string();
    // o Codex grava a última mensagem em ultima.txt
    let mut r = if let Ok(u) = std::fs::read_to_string(pasta.join("ultima.txt")) {
        if !u.trim().is_empty() { u } else { out.clone() }
    } else {
        out.clone()
    };
    if r.trim().is_empty() {
        r = err.clone();
    }
    if !ok && lista_arquivos(pasta).is_empty() && r.trim().is_empty() {
        log!("tarefas: CLI não respondeu nem produziu arquivos");
        let _ = std::fs::write(pasta.join("cli-falhou.log"), format!("cmd: {cmdline}\nstdout:\n{out}\nstderr:\n{err}"));
        return None;
    }
    if r.trim().is_empty() && !ok {
        log!("tarefas: CLI terminou sem mensagem final, mas deixou arquivos; considera concluído");
        r = "Tarefa concluída (arquivos gerados na pasta da tarefa).".into();
    }
    Some(r)
}

fn roda_codex(q: &str, pasta: &Path) -> Option<String> {
    let exe = acha("codex")?;
    let exe_q = if exe.contains(' ') { format!("\"{exe}\"") } else { exe };
    let cmd = format!("{exe_q} --search exec --skip-git-repo-check --sandbox danger-full-access --color never --output-last-message ultima.txt -");
    roda_cli(&cmd, &prompt_cli(q, pasta), pasta, 45 * 60, &[])
}

fn roda_claude(q: &str, pasta: &Path) -> Option<String> {
    let _exe = acha("claude")?;
    let cmd = "claude --permission-mode bypassPermissions --output-format text -p".to_string();
    roda_cli(&cmd, &prompt_cli(q, pasta), pasta, 45 * 60, &[])
}

/// 找本机的 DSH（DeepSeek Harness）命令行：设置覆盖 → PATH → 常见安装位置
fn acha_dsh() -> Option<String> {
    let custom = crate::shell::setting("ilha_tarefas_dsh", "");
    if !custom.trim().is_empty() && Path::new(custom.trim()).exists() {
        return Some(custom.trim().to_string());
    }
    let ld = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let pf = std::env::var("ProgramFiles").unwrap_or_default();
    let mut cands: Vec<String> = vec![
        format!("{ld}\\Programs\\DeepSeekHarness\\resources\\runtime\\cli\\bin\\dsh.cmd"),
        format!("{ld}\\Programs\\DeepSeek Harness\\resources\\runtime\\cli\\bin\\dsh.cmd"),
        format!("{ld}\\DeepSeekHarness\\resources\\runtime\\cli\\bin\\dsh.cmd"),
        "D:\\DeepSeekH\\resources\\runtime\\cli\\bin\\dsh.cmd".into(),
        "C:\\DeepSeekH\\resources\\runtime\\cli\\bin\\dsh.cmd".into(),
        format!("{pf}\\DeepSeekH\\resources\\runtime\\cli\\bin\\dsh.cmd"),
        format!("{pf}\\DeepSeek Harness\\resources\\runtime\\cli\\bin\\dsh.cmd"),
    ];
    if let Ok(out) = std::process::Command::new("cmd").args(["/C", "where dsh"]).output() {
        if out.status.success() {
            if let Some(l) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let l = l.trim();
                if !l.is_empty() {
                    cands.insert(0, l.to_string());
                }
            }
        }
    }
    cands.into_iter().find(|p| Path::new(p).exists())
}

/// 读取 DSH 已保存的 DeepSeek Key（只给子进程环境用，不写日志）
fn chave_dsh() -> Option<String> {
    if let Ok(k) = std::env::var("DEEPSEEK_API_KEY") {
        let k = k.trim().to_string();
        if !k.is_empty() {
            return Some(k);
        }
    }
    let base = std::env::var("DSH_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".dsh"));
    let y = std::fs::read_to_string(base.join(".credentials.yaml")).ok()?;
    for l in y.lines() {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix("DEEPSEEK_API_KEY:") {
            let v = rest.trim().trim_matches(|c| c == '"' || c == '\'');
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// 通过 DSH 的 headless 配置执行任务（stdout 就是最终回答）。
/// 直接启动 DeepSeek Harness.exe（ELECTRON_RUN_AS_NODE=1）运行 cli.js，避免 cmd /C 的引号转义问题
fn roda_dsh(q: &str, pasta: &Path) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let dsh = acha_dsh()?;
    // acha_dsh 指向 <raiz>\resources\runtime\cli\bin\dsh.cmd；上溯 5 级就是安装根目录
    let mut raiz = PathBuf::from(&dsh);
    for _ in 0..5 {
        raiz = raiz.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    }
    let exe = raiz.join("DeepSeek Harness.exe");
    let cli = raiz.join("resources").join("app.asar").join("dsh").join("node_modules").join("@deepseek-ai").join("dsh-desktop-host").join("lib").join("cli.js");
    let prompt = prompt_cli(q, pasta);
    if !exe.exists() || !cli.exists() {
        log!("tarefas: DSH encontrado em {dsh}, mas o executável/CLI não foi localizado");
        return None;
    }
    log!("tarefas: rodando DSH headless em {}", pasta.display());
    let mut comando = std::process::Command::new(&exe);
    comando
        .arg("--expose-internals")
        .arg(&cli)
        .args(["--profile", "headless", "--permission-mode", "workspace-write", "--add-dir", &pasta.to_string_lossy(), "-"])
        .current_dir(pasta)
        .env("ELECTRON_RUN_AS_NODE", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(0x0800_0000);
    if let Some(k) = chave_dsh() {
        comando.env("DEEPSEEK_API_KEY", k);
    }
    let mut ch = comando.spawn().ok()?;
    if let Some(mut e) = ch.stdin.take() {
        let _ = e.write_all(prompt.as_bytes());
        let _ = e.flush();
    }
    let (mut so, mut se) = (ch.stdout.take()?, ch.stderr.take()?);
    let t_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let fim = std::time::Instant::now() + std::time::Duration::from_secs(45 * 60);
    let mut ok = false;
    loop {
        match ch.try_wait() {
            Ok(Some(st)) => {
                ok = st.success();
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if std::time::Instant::now() >= fim {
            log!("tarefas: DSH passou do tempo; encerrando");
            let _ = ch.kill();
            let _ = ch.wait();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let out = String::from_utf8_lossy(&t_out.join().unwrap_or_default()).to_string();
    let err = String::from_utf8_lossy(&t_err.join().unwrap_or_default()).to_string();
    let r = out.trim().to_string();
    if r.is_empty() {
        if !ok {
            log!("tarefas: DSH falhou: {}", err.chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect::<String>());
        }
        return None;
    }
    Some(r)
}

fn acha_trae() -> Option<String> {
    let custom = crate::shell::setting("ilha_tarefas_trae", "");
    if !custom.trim().is_empty() && Path::new(custom.trim()).exists() {
        return Some(custom.trim().to_string());
    }
    let ld = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let pf = std::env::var("ProgramFiles").unwrap_or_default();
    let mut cands: Vec<String> = vec![
        "D:\\TraeCN\\Trae CN\\bin\\trae-cn.cmd".into(),
        "C:\\TraeCN\\Trae CN\\bin\\trae-cn.cmd".into(),
        format!("{ld}\\Programs\\Trae CN\\bin\\trae-cn.cmd"),
        format!("{ld}\\Programs\\TraeCN\\bin\\trae-cn.cmd"),
        format!("{pf}\\Trae CN\\bin\\trae-cn.cmd"),
    ];
    for exe in ["trae-cn", "trae"] {
        if let Ok(out) = std::process::Command::new("cmd").args(["/C", &format!("where {exe}")]).output() {
            if out.status.success() {
                if let Some(l) = String::from_utf8_lossy(&out.stdout).lines().next() {
                    let l = l.trim();
                    if !l.is_empty() {
                        cands.insert(0, l.to_string());
                    }
                }
            }
        }
    }
    cands.into_iter().find(|p| Path::new(p).exists())
}

fn nomes_arquivos(pasta: &Path) -> std::collections::HashSet<String> {
    std::fs::read_dir(pasta)
        .map(|it| {
            it.flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| !matches!(n.as_str(), "pedido.txt" | "status.txt" | "resultado.txt" | "cli-falhou.log"))
                .collect()
        })
        .unwrap_or_default()
}

/// Trae CN 的 chat 是图形智能体窗口（没有 headless 模式）：在任务文件夹打开智能体，然后等它生成文件
fn roda_trae(q: &str, pasta: &Path) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let cmd_exe = acha_trae()?;
    let prompt = prompt_cli(q, pasta);
    // trae-cn.cmd 在 <raiz>\bin 下，真实入口是 <raiz>\Trae CN.exe + resources\app\out\cli.js
    let raiz = PathBuf::from(&cmd_exe).parent().and_then(|p| p.parent()).map(|p| p.to_path_buf()).unwrap_or_default();
    let exe = raiz.join("Trae CN.exe");
    let cli = raiz.join("resources").join("app").join("out").join("cli.js");
    log!("tarefas: abrindo Trae CN em {}", pasta.display());
    let mut comando = if exe.exists() && cli.exists() {
        let mut c = std::process::Command::new(&exe);
        c.arg(&cli).args(["chat", "--mode", "agent", "--new-window", "-"]);
        c.env("ELECTRON_RUN_AS_NODE", "1");
        c
    } else {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", &cmd_exe, "chat", "--mode", "agent", "--new-window", "-"]);
        c
    };
    let mut ch = comando
        .current_dir(pasta)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .ok()?;
    if let Some(mut e) = ch.stdin.take() {
        let _ = e.write_all(prompt.as_bytes());
        let _ = e.flush();
    }
    let antes = nomes_arquivos(pasta);
    let inicio = std::time::Instant::now();
    let mut vistos = 0usize;
    let mut ultimo_arquivo = std::time::Instant::now();
    loop {
        let atuais = nomes_arquivos(pasta);
        let novos: Vec<&String> = atuais.iter().filter(|n| !antes.contains(*n)).collect();
        if novos.len() != vistos {
            vistos = novos.len();
            ultimo_arquivo = std::time::Instant::now();
        }
        if vistos > 0 && ultimo_arquivo.elapsed().as_secs() >= 12 {
            let nomes: Vec<String> = novos.iter().map(|s| s.to_string()).collect();
            return Some(format!("Trae CN 已生成 {} 个文件：{}", nomes.len(), nomes.join(", ")));
        }
        if vistos == 0 {
            let saiu = matches!(ch.try_wait(), Ok(Some(_)));
            if saiu && inicio.elapsed().as_secs() >= 70 {
                return Some(format!("已把任务发送到 Trae CN 的智能体窗口（任务文件夹：{}）。如果 Trae 窗口还在等待确认，请在 Trae 中点击发送/继续，生成的文件会保存在这个文件夹。", pasta.display()));
            }
        }
        if inicio.elapsed().as_secs() >= 30 * 60 {
            let _ = ch.kill();
            return Some(format!("Trae CN 在等待时间内没有生成新文件（任务文件夹：{}）。请在 Trae 窗口中确认任务状态。", pasta.display()));
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

/// lista as tarefas (para um futuro painel/consulta)
pub fn lista() -> String {
    let mut out = String::new();
    if let Ok(rd) = std::fs::read_dir(base()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let pedido = std::fs::read_to_string(p.join("pedido.txt")).unwrap_or_default();
                let st = std::fs::read_to_string(p.join("status.txt")).unwrap_or_default();
                let t: String = pedido.chars().take(60).collect::<String>().replace(['\r', '\n'], " ");
                out.push_str(&format!("- {} [{}] {}\n", e.file_name().to_string_lossy(), st.trim(), t));
            }
        }
    }
    if out.is_empty() { "nenhuma tarefa em segundo plano".into() } else { out.trim_end().to_string() }
}
