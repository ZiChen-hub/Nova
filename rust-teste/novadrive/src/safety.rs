//! A trava de seguranca: o que nunca roda sem a pessoa dizer sim.
//! Mesmas familias de risco do Freefall (safety.rs), em lista propria.

use crate::Acao;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risco {
    Nenhum,
    /// envia, publica, compra, paga, apaga, desinstala
    Grave,
}

const PALAVRAS_GRAVES: &[&str] = &[
    // envio / publicacao
    "send", "submit", "publish", "post", "reply", "share", "发送", "提交", "发布", "回复", "分享", "转发",
    // dinheiro
    "buy", "pay", "purchase", "checkout", "order", "subscribe", "购买", "支付", "付款", "下单", "结算", "充值",
    // destruicao
    "delete", "remove", "trash", "uninstall", "format", "erase", "overwrite", "删除", "移除", "卸载", "格式化", "清空", "覆盖",
    // conta / seguranca
    "sign out", "log out", "logout", "change password", "reset password", "退出登录", "注销", "修改密码", "重置密码",
];

pub fn risco_da(acao: &Acao) -> Risco {
    match acao {
        // clicar num botao cujo nome e "Send"/"发送"/"Pay" e o caso classico
        Acao::ClickNoTexto { texto } => {
            let t = texto.to_lowercase();
            if PALAVRAS_GRAVES.iter().any(|p| t.contains(p)) {
                Risco::Grave
            } else {
                Risco::Nenhum
            }
        }
        // teclas que costumam fechar/confirmar algo irreversivel
        Acao::Teclas(t) => {
            let t = t.to_lowercase().replace(' ', "");
            if t == "alt+f4" || t == "ctrl+shift+delete" {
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
        Acao::Teclas(t) => format!("press {t}"),
        Acao::Click { x, y } => format!("click at {x},{y}"),
        Acao::DuploClick { x, y } => format!("double click at {x},{y}"),
        Acao::BotaoDireito { x, y } => format!("right click at {x},{y}"),
        Acao::Digitar(t) => format!("type {} characters", t.chars().count()),
        Acao::Rolar { para_cima, passos } => format!("scroll {} {passos}", if *para_cima { "up" } else { "down" }),
        Acao::Arrastar { de, ate } => format!("drag from {},{ } to {},{}", de.0, de.1, ate.0, ate.1),
        Acao::FocarJanela { titulo } => format!("focus window \"{titulo}\""),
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
        assert_eq!(risco_da(&Acao::Teclas("alt+f4".into())), Risco::Grave);
        assert_eq!(risco_da(&Acao::Teclas("ctrl+s".into())), Risco::Nenhum);
    }
}
