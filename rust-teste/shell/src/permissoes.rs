//! As permissões do assistente e a auditoria do que ele fez.
//!
//! Três níveis (ajuste `ilha_ia_perm`):
//! - `completo` (padrão): tudo — ferramentas de leitura, ações na tela e scripts do PowerShell;
//! - `limitado`: lê e age na tela, mas não roda scripts nem comandos (a parte que mexe no sistema fica de fora);
//! - `leitura`: só observa — nenhuma ação, nenhum clique, nenhum script.
//!
//! Toda chamada de ferramenta com efeito (drive_act, run_powershell, pc_*) vai para
//! `%LOCALAPPDATA%\Nova\visao\auditoria-AAAA-MM-DD.jsonl`, com o nível em vigor, os argumentos e o resultado. O arquivo
//! do dia não passa de ~4 MB.

use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nivel {
    Leitura,
    Limitado,
    Completo,
}

impl Nivel {
    pub fn codigo(self) -> &'static str {
        match self {
            Nivel::Leitura => "leitura",
            Nivel::Limitado => "limitado",
            Nivel::Completo => "completo",
        }
    }
    pub fn de_codigo(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "leitura" | "read" | "readonly" => Nivel::Leitura,
            "limitado" | "limited" => Nivel::Limitado,
            _ => Nivel::Completo,
        }
    }
    /// o rótulo que aparece nos Ajustes
    pub fn rotulo(self) -> &'static str {
        match self {
            Nivel::Leitura => "Só leitura",
            Nivel::Limitado => "Limitado",
            Nivel::Completo => "Completo",
        }
    }
}

/// o nível em vigor agora (lido do ajuste a cada chamada: mudar nos Ajustes vale na hora)
pub fn nivel() -> Nivel {
    Nivel::de_codigo(&crate::shell::setting("ilha_ia_perm", "completo"))
}

/// pode mexer na tela (clique, digitação, teclas)?
pub fn pode_agir() -> bool {
    nivel() != Nivel::Leitura
}

/// pode rodar scripts/comandos (PowerShell, computer use externo)?
pub fn pode_script() -> bool {
    nivel() == Nivel::Completo
}

/// o próximo nível (o chip dos Ajustes gira completo → limitado → leitura → completo)
pub fn proximo() -> Nivel {
    match nivel() {
        Nivel::Completo => Nivel::Limitado,
        Nivel::Limitado => Nivel::Leitura,
        Nivel::Leitura => Nivel::Completo,
    }
}

fn pasta() -> std::path::PathBuf {
    let p = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("visao");
    let _ = std::fs::create_dir_all(&p);
    p
}

fn dia() -> String {
    use comum::windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

fn agora_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

static ULTIMO: OnceLock<std::sync::Mutex<(u64, String)>> = OnceLock::new();

/// grava uma linha de auditoria (ferramenta, argumentos, resultado) com o nível em vigor
pub fn auditar(ferramenta: &str, args: &str, resultado: &str) {
    let texto: String = resultado.replace(['\r', '\n', '\t'], " ");
    let args: String = args.replace(['\r', '\n', '\t'], " ");
    let linha = format!(
        "{{\"ts\":{},\"nivel\":\"{}\",\"ferramenta\":{},\"args\":{},\"resultado\":{}}}\n",
        agora_ms(),
        nivel().codigo(),
        serde_json::to_string(ferramenta).unwrap_or_else(|_| "\"\"".into()),
        serde_json::to_string(&args.chars().take(240).collect::<String>()).unwrap_or_else(|_| "\"\"".into()),
        serde_json::to_string(&texto.chars().take(600).collect::<String>()).unwrap_or_else(|_| "\"\"".into())
    );
    let _ = ULTIMO.get_or_init(|| std::sync::Mutex::new((0, String::new())));
    if let Some(m) = ULTIMO.get() {
        // a mesma ferramenta repetida em <300 ms (laço de tentativas) conta uma vez só
        if let Ok(mut u) = m.lock() {
            let agora = agora_ms();
            if u.1 == linha && agora.saturating_sub(u.0) < 300 {
                return;
            }
            *u = (agora, linha.clone());
        }
    }
    let arq = pasta().join(format!("auditoria-{}.jsonl", dia()));
    if std::fs::metadata(&arq).map(|m| m.len() > 4 * 1024 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&arq);
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&arq) {
        let _ = f.write_all(linha.as_bytes());
    }
}

/// a recusa padrão quando o nível não deixa agir
pub fn recusa(ferramenta: &str) -> String {
    format!(
        "BLOCKED by the permission level ({}): {ferramenta} is not allowed right now. Tell the user briefly that the assistant is in read-only/limited mode and that the level can be changed in Island settings > Assistant > Permissions.",
        nivel().rotulo()
    )
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn codigos_e_rotulos() {
        assert_eq!(Nivel::de_codigo("leitura"), Nivel::Leitura);
        assert_eq!(Nivel::de_codigo("LIMITADO"), Nivel::Limitado);
        assert_eq!(Nivel::de_codigo(""), Nivel::Completo);
        assert_eq!(Nivel::Leitura.rotulo(), "Só leitura");
        assert_eq!(Nivel::Completo.codigo(), "completo");
    }
}
