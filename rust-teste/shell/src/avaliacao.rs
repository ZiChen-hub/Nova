//! --avaliacao=<报告文件>：从对话记录（registro-ia.jsonl）统计固定 20 个任务的
//! 成功率 / 平均步数 / 平均耗时 / 重复调用率，写出报告并与上一版基线（<报告文件>.resumo）比较。

pub fn cli(saida: &str) -> i32 {
    let chamadas = comum::registro::le();
    let atual = comum::avaliacao::resumir_tarefas(&chamadas);
    let mut txt = comum::avaliacao::relatorio(&chamadas);
    let base = format!("{saida}.resumo");
    if let Ok(antigo) = std::fs::read_to_string(&base) {
        if let Some(ant) = comum::avaliacao::ler_resumo(&antigo) {
            txt.push_str(&format!("\n{}\n", comum::avaliacao::compara(&ant, &atual)));
        }
    }
    txt.push_str(&format!("\n基线：{}\n", comum::avaliacao::linha_resumo(&atual)));
    let _ = std::fs::write(saida, &txt);
    let _ = std::fs::write(&base, comum::avaliacao::linha_resumo(&atual));
    print!("{txt}");
    0
}
