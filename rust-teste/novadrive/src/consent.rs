//! Pedido de permissao antes de uma acao grave. O Jarvis nao pode responder por voce.

use crate::safety::Risco;

pub trait Consent: Send + Sync {
    /// true = pode fazer. Chamado na thread que executa a acao.
    fn pedir(&self, risco: Risco, detalhe: &str) -> bool;
}

/// sem interface (probe, testes): recusa sempre as acoes graves
pub struct SemConsent;

impl Consent for SemConsent {
    fn pedir(&self, _risco: Risco, _detalhe: &str) -> bool {
        false
    }
}

/// pergunta no console (probe e uso pela linha de comando)
pub struct DialogoConsent;

impl Consent for DialogoConsent {
    fn pedir(&self, risco: Risco, detalhe: &str) -> bool {
        use std::io::{BufRead, Write};
        let _ = risco;
        print!("Nova Drive: allow {detalhe}? [y/N] ");
        let _ = std::io::stdout().flush();
        let mut s = String::new();
        if std::io::stdin().lock().read_line(&mut s).is_err() {
            return false;
        }
        matches!(s.trim().to_lowercase().as_str(), "y" | "yes" | "s" | "sim" | "是")
    }
}
