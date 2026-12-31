//! 量化评测基线：固定的 20 个任务、从对话记录（registro-ia.jsonl）统计
//! 成功率 / 平均步数 / 平均耗时 / 重复调用率，并支持与上一版基线对比。
//!
//! 用法：在记录面板/日常使用中按 `TAREFAS` 里的固定说法各跑一遍，然后运行
//! `NovaShell.exe --avaliacao=<报告文件>`，每版生成报告并和上次基线比较。

use crate::registro::Chamada;

pub struct Tarefa {
    pub id: &'static str,
    pub categoria: &'static str,
    /// 固定任务说法（评测时按这句发）
    pub pedido: &'static str,
    /// 在记录里匹配该任务的关键词（全部包含，忽略大小写）
    pub palavras: &'static [&'static str],
    pub criterio: &'static str,
    /// 开始这条任务前要做的环境复位（让每版的前置状态一致，结果才可比）
    pub preparo: &'static [Preparo],
}

/// 评测前的环境复位动作：每次只做最小必要的那几步
#[derive(Clone, Copy, Debug)]
pub enum Preparo {
    /// 关闭这个程序的全部进程（taskkill /F /IM <nome>）
    Fechar(&'static str),
    /// 删除用户目录下的相对路径（如 "Desktop\\评测.txt"；不存在就忽略）
    Apagar(&'static str),
    /// 关掉记事本、清掉它的标签会话状态，再开一个空白记事本（否则新版记事本会恢复上次的标签）
    NotepadLimpo,
    /// 打开一个内容固定的本地页面并置前（读页面类任务的结果才可比）
    PaginaFixa,
}

/// 20 个固定任务：每个版本都用同样的说法、同样的前置状态跑，结果才有可比性
pub const TAREFAS: &[Tarefa] = &[
    Tarefa { id: "T01", categoria: "启动", pedido: "打开记事本", palavras: &["打开记事本"], criterio: "记事本窗口出现", preparo: &[Preparo::Fechar("notepad.exe")] },
    Tarefa { id: "T02", categoria: "输入", pedido: "在记事本里输入你好世界", palavras: &["记事本", "输入"], criterio: "文本框出现这段文字", preparo: &[Preparo::NotepadLimpo] },
    Tarefa { id: "T03", categoria: "观察", pedido: "现在打开了哪些窗口", palavras: &["哪些窗口"], criterio: "列出当前可见窗口", preparo: &[] },
    Tarefa { id: "T04", categoria: "读取", pedido: "读一下当前浏览器页面上的标题和正文", palavras: &["浏览器", "标题"], criterio: "返回页面 URL/标题/正文", preparo: &[Preparo::PaginaFixa] },
    Tarefa { id: "T05", categoria: "截图", pedido: "截个图", palavras: &["截个图"], criterio: "生成新的截图文件", preparo: &[] },
    Tarefa { id: "T06", categoria: "截图", pedido: "打开刚才的截图", palavras: &["刚才的截图"], criterio: "打开已有截图而不是重新截图", preparo: &[] },
    Tarefa { id: "T07", categoria: "视觉", pedido: "看看刚才屏幕上发生了什么变化", palavras: &["什么变化"], criterio: "返回屏幕变化时间线", preparo: &[] },
    Tarefa { id: "T08", categoria: "视觉", pedido: "放大看看屏幕左上角的小字", palavras: &["放大", "小字"], criterio: "返回放大图与 OCR 框", preparo: &[] },
    Tarefa { id: "T09", categoria: "标注", pedido: "把屏幕上的确定按钮标出来", palavras: &["确定按钮", "标"], criterio: "屏幕上出现标注", preparo: &[] },
    Tarefa { id: "T10", categoria: "记忆", pedido: "记住我喜欢深色模式", palavras: &["记住我喜欢"], criterio: "写入长期记忆", preparo: &[] },
    Tarefa { id: "T11", categoria: "记忆", pedido: "查一下我记住的偏好", palavras: &["记住的偏好"], criterio: "返回记忆列表", preparo: &[] },
    Tarefa { id: "T12", categoria: "文件", pedido: "在桌面新建一个叫评测.txt的文本文件", palavras: &["评测.txt"], criterio: "桌面出现该文件", preparo: &[Preparo::Apagar("Desktop\\评测.txt")] },
    Tarefa { id: "T13", categoria: "文件", pedido: "列出下载文件夹里最新的五个文件", palavras: &["下载文件夹", "最新"], criterio: "返回 5 个文件名", preparo: &[] },
    Tarefa { id: "T14", categoria: "媒体", pedido: "暂停正在播放的音乐", palavras: &["暂停", "音乐"], criterio: "播放状态变为暂停", preparo: &[] },
    Tarefa { id: "T15", categoria: "查询", pedido: "现在几点了", palavras: &["几点了"], criterio: "返回当前时间", preparo: &[] },
    Tarefa { id: "T16", categoria: "操作", pedido: "关闭当前窗口", palavras: &["关闭当前窗口"], criterio: "前台窗口关闭", preparo: &[Preparo::NotepadLimpo] },
    Tarefa { id: "T17", categoria: "滚动", pedido: "把页面滚到底部然后告诉我最后写了什么", palavras: &["滚到底部"], criterio: "页面到底并读到末尾文字", preparo: &[Preparo::PaginaFixa] },
    Tarefa {
        id: "T18",
        categoria: "写作",
        pedido: "在记事本里写一句测试并保存到桌面",
        palavras: &["测试并保存"],
        criterio: "文件保存成功",
        preparo: &[Preparo::NotepadLimpo, Preparo::Apagar("Desktop\\测试句子.txt"), Preparo::Apagar("Desktop\\这是一句测试句子。.txt")],
    },
    Tarefa { id: "T19", categoria: "浏览", pedido: "打开浏览器搜索今天的天气", palavras: &["搜索", "天气"], criterio: "浏览器显示搜索结果", preparo: &[] },
    Tarefa { id: "T20", categoria: "控件", pedido: "读一下当前窗口的控件树然后点击确定", palavras: &["控件树"], criterio: "读出控件树并点击成功", preparo: &[Preparo::NotepadLimpo] },
];

#[derive(Clone, Copy, Debug, Default)]
pub struct Resumo {
    pub turnos: usize,
    pub sucessos: usize,
    pub passos: usize,
    pub passos_repetidos: usize,
    pub duracao_ms: u64,
}

impl Resumo {
    pub fn taxa_sucesso(&self) -> f64 {
        if self.turnos == 0 { 0.0 } else { self.sucessos as f64 / self.turnos as f64 }
    }
    pub fn passos_medios(&self) -> f64 {
        if self.turnos == 0 { 0.0 } else { self.passos as f64 / self.turnos as f64 }
    }
    pub fn duracao_media_ms(&self) -> f64 {
        if self.turnos == 0 { 0.0 } else { self.duracao_ms as f64 / self.turnos as f64 }
    }
    pub fn taxa_repeticao(&self) -> f64 {
        if self.passos == 0 { 0.0 } else { self.passos_repetidos as f64 / self.passos as f64 }
    }
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// 这轮对话是否对应固定任务（所有关键词都出现）
pub fn casa(t: &Tarefa, pedido: &str) -> bool {
    let p = pedido.to_lowercase();
    t.palavras.iter().all(|w| p.contains(&w.to_lowercase()))
}

fn resumir_turno(c: &Chamada, r: &mut Resumo) {
    r.turnos += 1;
    if !c.erro() && !c.cancelada() {
        r.sucessos += 1;
    }
    r.duracao_ms = r.duracao_ms.saturating_add(c.dur_ms);
    let mut vistos: Vec<String> = Vec::new();
    for p in &c.passos {
        r.passos += 1;
        let assinatura = format!("{}:{}", p.nome, norm(&p.args));
        if vistos.iter().any(|x| x == &assinatura) {
            r.passos_repetidos += 1;
        } else {
            vistos.push(assinatura);
        }
    }
}

pub fn resumir(chamadas: &[Chamada]) -> Resumo {
    let mut r = Resumo::default();
    for c in chamadas {
        resumir_turno(c, &mut r);
    }
    r
}

/// 只统计命中固定任务（20 个）的对话轮次
pub fn resumir_tarefas(chamadas: &[Chamada]) -> Resumo {
    let mut r = Resumo::default();
    for c in chamadas {
        if TAREFAS.iter().any(|t| casa(t, &c.pedido)) {
            resumir_turno(c, &mut r);
        }
    }
    r
}

pub fn por_tarefa(chamadas: &[Chamada]) -> Vec<(&'static Tarefa, Resumo)> {
    TAREFAS
        .iter()
        .map(|t| {
            let mut r = Resumo::default();
            for c in chamadas.iter().filter(|c| casa(t, &c.pedido)) {
                resumir_turno(c, &mut r);
            }
            (t, r)
        })
        .collect()
}

pub fn linha_resumo(r: &Resumo) -> String {
    format!(
        "turnos={} sucesso={} passos={} dur_ms={} repetidos={}",
        r.turnos, r.sucessos, r.passos, r.duracao_ms, r.passos_repetidos
    )
}

pub fn ler_resumo(texto: &str) -> Option<Resumo> {
    let linha = texto.lines().find(|l| l.starts_with("turnos="))?;
    let mut r = Resumo::default();
    for par in linha.split_whitespace() {
        let Some((k, v)) = par.split_once('=') else { continue };
        let n: u64 = v.parse().unwrap_or(0);
        match k {
            "turnos" => r.turnos = n as usize,
            "sucesso" => r.sucessos = n as usize,
            "passos" => r.passos = n as usize,
            "dur_ms" => r.duracao_ms = n,
            "repetidos" => r.passos_repetidos = n as usize,
            _ => {}
        }
    }
    Some(r)
}

/// 与上一版基线的对比（中文，直接可贴进发版说明/报告）
pub fn compara(anterior: &Resumo, atual: &Resumo) -> String {
    let pp = |a: f64, b: f64| (b - a) * 100.0;
    let fmt_sinal = |v: f64, suf: &str| format!("{}{:.1}{}", if v >= 0.0 { "+" } else { "" }, v, suf);
    format!(
        "对比上一版：任务 {}→{} | 成功率 {:.1}%→{:.1}% ({}) | 平均步数 {:.2}→{:.2} ({}) | 平均耗时 {}→{} ms ({}) | 重复率 {:.1}%→{:.1}% ({})",
        anterior.turnos,
        atual.turnos,
        anterior.taxa_sucesso() * 100.0,
        atual.taxa_sucesso() * 100.0,
        fmt_sinal(pp(anterior.taxa_sucesso(), atual.taxa_sucesso()), "%"),
        anterior.passos_medios(),
        atual.passos_medios(),
        fmt_sinal(atual.passos_medios() - anterior.passos_medios(), ""),
        anterior.duracao_media_ms().round(),
        atual.duracao_media_ms().round(),
        fmt_sinal(atual.duracao_media_ms() - anterior.duracao_media_ms(), " ms"),
        anterior.taxa_repeticao() * 100.0,
        atual.taxa_repeticao() * 100.0,
        fmt_sinal(pp(anterior.taxa_repeticao(), atual.taxa_repeticao()), "%")
    )
}

/// 完整报告（固定任务表 + 每项指标 + 总体指标）
pub fn relatorio(chamadas: &[Chamada]) -> String {
    let mut s = String::from("Nova 量化评测报告（固定 20 任务）\n");
    s += "说明：每项按固定说法运行，统计命中该说法的对话轮次；成功率=未出错且未取消的轮次占比，重复率=同一轮内相同工具+参数的重复调用占比。\n\n";
    let linhas = por_tarefa(chamadas);
    let mut rodados = 0usize;
    for (t, r) in &linhas {
        if r.turnos > 0 {
            rodados += 1;
        }
        s += &format!(
            "{} [{}] {} | 轮次 {} 成功率 {:.0}% 平均步数 {:.1} 平均耗时 {:.0}ms 重复率 {:.0}% | 标准：{}\n",
            t.id,
            t.categoria,
            t.pedido,
            r.turnos,
            r.taxa_sucesso() * 100.0,
            r.passos_medios(),
            r.duracao_media_ms(),
            r.taxa_repeticao() * 100.0,
            t.criterio
        );
    }
    let total = resumir_tarefas(chamadas);
    s += &format!(
        "\n总体：已覆盖 {}/{} 个固定任务 | 命中轮次 {} | 成功率 {:.1}% | 平均步数 {:.2} | 平均耗时 {:.0} ms | 重复率 {:.1}%\n",
        rodados,
        TAREFAS.len(),
        total.turnos,
        total.taxa_sucesso() * 100.0,
        total.passos_medios(),
        total.duracao_media_ms(),
        total.taxa_repeticao() * 100.0
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registro::Passo;

    fn passo(nome: &str, args: &str) -> Passo {
        Passo { t_ms: 0, nome: nome.into(), ok: true, dur_ms: 100, args: args.into(), saida: "ok".into() }
    }

    #[test]
    fn tarefas_sao_vinte_e_unicas() {
        assert_eq!(TAREFAS.len(), 20);
        let mut ids: Vec<&str> = TAREFAS.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 20);
        assert!(TAREFAS.iter().all(|t| !t.pedido.is_empty() && !t.palavras.is_empty()));
        // 每个固定说法都能命中自己的任务
        assert!(TAREFAS.iter().all(|t| casa(t, t.pedido)));
    }

    #[test]
    fn resumo_calcula_sucesso_passos_duracao_e_repeticao() {
        let mut c = Chamada::default();
        c.pedido = "打开记事本".into();
        c.dur_ms = 2000;
        c.passos = vec![passo("drive_act", "click 1"), passo("drive_act", "click  1"), passo("drive_state", "")];
        let mut c2 = Chamada::default();
        c2.pedido = "打开记事本".into();
        c2.flags = crate::registro::FLAG_ERRO;
        c2.dur_ms = 1000;
        c2.passos = vec![passo("run_powershell", "start notepad")];
        let r = resumir(&[c, c2]);
        assert_eq!(r.turnos, 2);
        assert_eq!(r.sucessos, 1);
        assert_eq!(r.passos, 4);
        assert_eq!(r.passos_repetidos, 1);
        assert_eq!(r.duracao_ms, 3000);
        assert!((r.taxa_sucesso() - 0.5).abs() < 1e-9);
        assert!((r.passos_medios() - 2.0).abs() < 1e-9);
        assert!((r.duracao_media_ms() - 1500.0).abs() < 1e-9);
        assert!((r.taxa_repeticao() - 0.25).abs() < 1e-9);
    }

    #[test]
    fn baseline_e_comparacao_funcionam() {
        let a = Resumo { turnos: 20, sucessos: 15, passos: 80, passos_repetidos: 10, duracao_ms: 400_000 };
        let b = Resumo { turnos: 20, sucessos: 18, passos: 70, passos_repetidos: 4, duracao_ms: 300_000 };
        let lido = ler_resumo(&linha_resumo(&a)).unwrap();
        assert_eq!(lido.turnos, a.turnos);
        assert_eq!(lido.sucessos, a.sucessos);
        assert_eq!(lido.passos_repetidos, a.passos_repetidos);
        assert_eq!(lido.duracao_ms, a.duracao_ms);
        let cmp = compara(&a, &b);
        assert!(cmp.contains("成功率 75.0%→90.0%"));
        assert!(cmp.contains("+15.0%"));
        assert!(cmp.contains("平均步数 4.00→3.50"));
    }
}
