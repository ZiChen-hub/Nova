//! Porte de src\comum\nomes.h e abrircom.h: os nomes dos executáveis e "abrir no app do Mac" (áudio -> Música,
//! vídeo -> QuickTime).

pub const EXE_SHELL: &str = "NovaShell.exe";
pub const EXE_FINDER: &str = "NovaFinder.exe";
pub const EXE_SETTINGS: &str = "NovaSettings.exe";
pub const EXE_MONITOR: &str = "NovaActivityMonitor.exe";
pub const EXE_TERMINAL: &str = "NovaTerminal.exe";
pub const EXE_CALCULATOR: &str = "NovaCalculator.exe";
pub const EXE_NOTES: &str = "NovaNotes.exe";
pub const EXE_SCREENSHOT: &str = "NovaScreenshot.exe";
pub const EXE_ARCHIVE: &str = "NovaArchiveUtility.exe";
pub const EXE_PREVIEW: &str = "NovaPreview.exe";
pub const EXE_REMINDERS: &str = "NovaReminders.exe";
pub const EXE_CALENDAR: &str = "NovaCalendar.exe";
pub const EXE_TEXTEDIT: &str = "NovaTextEdit.exe";
pub const EXE_CLOCK: &str = "NovaClock.exe";
pub const EXE_WEATHER: &str = "NovaWeather.exe";
pub const EXE_MAPS: &str = "NovaMaps.exe";
pub const EXE_APPSTORE: &str = "NovaAppStore.exe";
pub const EXE_SAFARI: &str = "NovaSafari.exe";
pub const EXE_CONTACTS: &str = "NovaContacts.exe";
pub const EXE_PHOTOS: &str = "NovaPhotos.exe";
pub const EXE_PHOTOBOOTH: &str = "NovaPhotoBooth.exe";
pub const EXE_TIMEMACHINE: &str = "NovaTimeMachine.exe";
pub const EXE_MUSIC: &str = "NovaMusic.exe";
pub const EXE_QUICKTIME: &str = "NovaQuickTime.exe";
pub const EXE_FORCEQUIT: &str = "NovaForceQuit.exe";
pub const EXE_TITLEBARS: &str = "NovaTitleBars.exe";
pub const EXE_RECORDS: &str = "NovaRegistro.exe";
pub const DLL_WINDOW: &str = "NovaWindow.dll";
pub const DLL_WINDOW32: &str = "NovaWindow32.dll";
pub const DLL_GANCHO: &str = "NovaGancho.dll";
pub const DLL_GANCHO32: &str = "NovaGancho32.dll";

pub const PULAR_CONFIRMACAO_ATALHOS: &str = "pular_confirmacao_atalhos";

/// Mesa e Finder passam a extensão em minúsculas e o destino apenas para atalhos.
/// A preferência é lida ao abrir, inclusive nas janelas do Finder já abertas.
pub fn confirmar_programa(ext: &str, alvo: &str) -> bool {
    let pular = !alvo.is_empty() && crate::ajustes::setting(PULAR_CONFIRMACAO_ATALHOS, "0") == "1";
    requer_confirmacao(ext, alvo, pular)
}

fn requer_confirmacao(ext: &str, alvo: &str, pular: bool) -> bool {
    match ext.trim_start_matches('.') {
        "exe" => !(pular && std::path::Path::new(alvo).is_absolute() && !alvo.starts_with(r"\\")),
        "msi" | "bat" | "cmd" | "com" | "ps1" => true,
        _ => false,
    }
}

#[test]
fn pular_so_afeta_atalhos_para_exe() {
    let app = r"C:\Apps\Player.exe";
    for ext in ["exe", ".exe"] {
        assert!(requer_confirmacao(ext, app, false));
        assert!(!requer_confirmacao(ext, app, true));
        assert!(requer_confirmacao(ext, "", true));
        assert!(requer_confirmacao(ext, r"\\servidor\pasta\app.exe", true));
        assert!(requer_confirmacao(ext, "app.exe", true));
    }
    for ext in ["msi", "bat", "cmd", "com", "ps1"] {
        assert!(requer_confirmacao(ext, "", true));
        assert!(requer_confirmacao(ext, &format!(r"C:\Apps\teste.{ext}"), true));
    }
    assert!(!requer_confirmacao("txt", "", false));
    assert!(!requer_confirmacao(".lnk", "", true));
}

/// O app do Mac para o arquivo (caminho completo do .exe ao lado deste), ou None
pub fn app_mac_para(path: &str) -> Option<String> {
    let p = std::path::Path::new(path);
    let x = p.extension()?.to_string_lossy().to_lowercase();
    let exe = match x.as_str() {
        "mp3" | "m4a" | "flac" | "wav" | "aac" | "ogg" | "wma" | "aif" | "aiff" | "opus" => EXE_MUSIC,
        "mp4" | "mov" | "m4v" | "mkv" | "avi" | "wmv" | "webm" | "mpg" | "mpeg" | "3gp" => EXE_QUICKTIME,
        _ => return None,
    };
    let full = crate::exe_dir().join(exe);
    full.exists().then(|| full.to_string_lossy().into_owned())
}

/// true = abriu no nosso app. midia_padrao=0 (Ajustes > Geral > Apps Padrão, GitHub #14): áudio e vídeo ficam com o app
/// padrão do Windows (false)
pub fn abrir_no_app_mac(path: &str) -> bool {
    if crate::ajustes::setting("midia_padrao", "1") == "0" {
        return false;
    }
    abrir_no_app_mac_sempre(path)
}
/// o mesmo, sem olhar o midia_padrao: a Pré-Visualização aberta com um vídeo/música não sabe mostrá-lo (entrega sempre)
pub fn abrir_no_app_mac_sempre(path: &str) -> bool {
    match app_mac_para(path) {
        Some(app) => crate::shell_open(&app, Some(&format!("\"{path}\""))),
        None => false,
    }
}
