//! A trava de seguranca: o que nunca roda sem a pessoa dizer sim.
//! Mesmas familias de risco do Freefall (safety.rs), em lista propria, com os verbos em portugues,
//! ingles e chines (o Jarvis atende nos tres).

use crate::Acao;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risco {
    Nenhum,
    /// envia, publica, compra, paga, apaga, desinstala
    Grave,
}

const PALAVRAS_GRAVES: &[&str] = &[
    // envio / publicacao
    "send", "submit", "publish", "post", "reply", "share", "发送", "提交", "发布", "立即发送", "回复", "分享", "转发", "发表", "群发",
    // dinheiro
    "buy", "pay", "purchase", "checkout", "order", "subscribe", "donate", "购买", "支付", "付款", "下单", "结算", "充值", "立即购买", "确认支付", "转账", "打赏",
    // destruicao
    "delete", "remove", "trash", "uninstall", "format", "erase", "overwrite", "wipe", "reset", "删除", "移除", "卸载", "格式化", "清空", "覆盖", "永久删除", "彻底删除", "恢复出厂",
    // conta / seguranca
    "sign out", "log out", "logout", "change password", "reset password", "turn off firewall", "退出登录", "注销", "修改密码", "重置密码", "关闭防火墙",
    // encerrar / bloquear o PC
    "shut down", "restart the computer", "关机", "重启电脑",
];

/// o texto de um controle e de risco? (tambem usado para o que esta sob um clique por coordenada)
pub fn risco_do_texto(texto: &str) -> Risco {
    let t = texto.to_lowercase();
    if PALAVRAS_GRAVES.iter().any(|p| t.contains(p)) {
        Risco::Grave
    } else {
        Risco::Nenhum
    }
}

pub fn risco_da(acao: &Acao) -> Risco {
    match acao {
        // clicar num botao cujo nome e "Send"/"发送"/"Pay" e o caso classico
        Acao::ClickNoTexto { texto } => risco_do_texto(texto),
        Acao::ClickNoTextoIndice { texto, .. } => risco_do_texto(texto),
        Acao::DuploClickNoTexto { texto, .. } => risco_do_texto(texto),
        // teclas que costumam apagar/confirmar algo irreversivel (fechar janela e' reversivel: nao pede confirmacao)
        Acao::Teclas(t) => {
            let t = t.to_lowercase().replace(' ', "");
            if t == "ctrl+shift+delete" || t == "shift+delete" || t == "alt+prtsc" {
                Risco::Grave
            } else {
                Risco::Nenhum
            }
        }
        _ => Risco::Nenhum,
    }
}

pub fn descrever(acao: &Acao) -> String {
    match acao {
        Acao::ClickNoTexto { texto } => format!("click \"{texto}\""),
        Acao::ClickNoTextoIndice { texto, indice } => format!("click \"{texto}\" (#{})", indice + 1),
        Acao::DuploClickNoTexto { texto, indice } => format!("double click \"{texto}\" (#{})", indice + 1),
        Acao::Teclas(t) => format!("press {t}"),
        Acao::Click { x, y } => format!("click at {x},{y}"),
        Acao::DuploClick { x, y } => format!("double click at {x},{y}"),
        Acao::BotaoDireito { x, y } => format!("right click at {x},{y}"),
        Acao::MeioClick { x, y } => format!("middle click at {x},{y}"),
        Acao::Hover { x, y } => format!("hover {x},{y}"),
        Acao::Mover { x, y } => format!("move {x},{y}"),
        Acao::BotaoAbaixo(b) => format!("mouse down {b:?}"),
        Acao::BotaoAcima(b) => format!("mouse up {b:?}"),
        Acao::Digitar(t) => format!("type {} characters", t.chars().count()),
        Acao::Colar(t) => format!("paste {} characters", t.chars().count()),
        Acao::Rolar { para_cima, passos } => format!("scroll {} {passos}", if *para_cima { "up" } else { "down" }),
        Acao::RolarEm { x, y, para_cima, passos } => format!("scroll {} {passos} at {x},{y}", if *para_cima { "up" } else { "down" }),
        Acao::RolarH { para_direita, passos } => format!("scroll {} {passos}", if *para_direita { "right" } else { "left" }),
        Acao::Arrastar { de, ate, modo, .. } => format!(
            "drag from {},{} to {}{}{}",
            de.0,
            de.1,
            ate.0,
            ate.1,
            if modo.as_deref() == Some("ctrl") {
                " (copy: Ctrl)"
            } else if modo.as_deref() == Some("shift") {
                " (move: Shift)"
            } else {
                ""
            }
        ),
        Acao::FocarJanela { titulo } => format!("focus window \"{titulo}\""),
        Acao::Abrir(alvo) => format!("open \"{alvo}\""),
        Acao::EstadoJanela { titulo, estado } => format!("{estado} window \"{titulo}\""),
        Acao::EsperarElemento { texto, aparecer, segundos } => format!("wait up to {segundos}s for \"{texto}\" to {}", if *aparecer { "appear" } else { "disappear" }),
        Acao::EsperarJanela { titulo, aparecer, segundos } => format!("wait up to {segundos}s for window \"{titulo}\" to {}", if *aparecer { "appear" } else { "close" }),
        Acao::Pausa { ms } => format!("pause {ms} ms"),
        Acao::Segurar(t) => format!("hold {t}"),
        Acao::Soltar(t) => format!("release {t}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envio_e_pagamento_pedem_confirmacao() {
        assert_eq!(risco_da(&Acao::ClickNoTexto { texto: "Send".into() }), Risco::Grave);
        assert_eq!(risco_da(&Acao::ClickNoTexto { texto: "立即支付".into() }), Risco::Grave);
        assert_eq!(risco_da(&Acao::ClickNoTexto { texto: "取消".into() }), Risco::Nenhum);
        assert_eq!(risco_da(&Acao::Teclas("alt+f4".into())), Risco::Nenhum);
        assert_eq!(risco_da(&Acao::EstadoJanela { titulo: "Chrome".into(), estado: "close".into() }), Risco::Nenhum);
        assert_eq!(risco_da(&Acao::Teclas("shift+delete".into())), Risco::Grave);
        assert_eq!(risco_da(&Acao::Teclas("ctrl+s".into())), Risco::Nenhum);
        assert_eq!(risco_do_texto("永久删除"), Risco::Grave);
        assert_eq!(risco_do_texto("保存"), Risco::Nenhum);
    }
}
