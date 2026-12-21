//! padrao.cpp: o Finder no lugar do Explorador para o .zip (duplo clique descompacta) e o Win+E (só HKCU, reversível).
//! Cria o verbo "arquivos" em CompressedFolder e o torna o verbo padrão; troca o comando "nova janela" do Explorador
//! (Win+E). O que existia antes fica anotado em %APPDATA%\Arquivos\padrao-backup.txt para ser restaurado.
use std::ffi::c_void;

use comum::windows::core::*;
use comum::windows::Win32::System::Registry::*;
use comum::windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use comum::{from_w, pc, wz};

const KEYS: [&str; 1] = ["Software\\Classes\\CompressedFolder\\shell"];
const LEGACY: [&str; 2] = ["Software\\Classes\\Directory\\shell", "Software\\Classes\\Drive\\shell"]; // versões antigas
const WINE_KEY: &str = "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}"; // Win+E
const WINE_CMD: &str = "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\opennewwindow\\command";

fn log(l: &mut Vec<String>, s: String) {
    l.push(s);
}
fn read_default(key: &str) -> Option<String> {
    let mut b = [0u16; 512];
    let mut cb = 1024u32;
    let k = wz(key);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, pc(&k), PCWSTR::null(), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut c_void), Some(&mut cb)).ok().ok()? };
    Some(from_w(&b))
}
fn key_exists(key: &str) -> bool {
    let mut h = HKEY::default();
    let k = wz(key);
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, pc(&k), 0, KEY_READ, &mut h).is_err() {
            return false;
        }
        let _ = RegCloseKey(h);
    }
    true
}
fn set_string(key: &str, name: Option<&str>, val: &str) -> bool {
    let (k, v) = (wz(key), wz(val));
    let n = name.map(wz);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, pc(&k), n.as_ref().map(|x| pc(x)).unwrap_or(PCWSTR::null()), REG_SZ.0, Some(v.as_ptr() as *const c_void), (v.len() * 2) as u32).is_ok() }
}
fn delete_tree(key: &str) {
    let k = wz(key);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, pc(&k));
    }
}
fn delete_default(key: &str) {
    let k = wz(key);
    let mut h = HKEY::default();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, pc(&k), 0, KEY_SET_VALUE, &mut h).is_ok() {
            let _ = RegDeleteValueW(h, PCWSTR::null());
            let _ = RegCloseKey(h);
        }
    }
}
fn delete_key(key: &str) {
    let k = wz(key);
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, pc(&k)); // só some se ficou vazia
    }
}
fn backup_path() -> std::path::PathBuf {
    let d = std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Arquivos");
    let _ = std::fs::create_dir_all(&d);
    d.join("padrao-backup.txt")
}
/// tira o verbo "arquivos" das versões antigas (pastas e discos) e o verbo padrão que apontava para ele
fn clean_legacy(l: &mut Vec<String>) {
    for k in LEGACY {
        let verb = format!("{k}\\arquivos");
        if !key_exists(&verb) {
            continue;
        }
        delete_tree(&verb);
        if read_default(k).as_deref() == Some("arquivos") {
            delete_default(k);
        }
        delete_key(k);
        log(l, format!("registro: removido HKCU\\{verb} (versão antiga: pastas pelo verbo)"));
    }
}
pub fn enabled() -> bool {
    read_default(KEYS[0]).as_deref() == Some("arquivos")
}
/// Liga. Cada parte só é feita (e anotada no backup) se ainda não estiver feita.
pub fn enable(l: &mut Vec<String>) -> bool {
    clean_legacy(l);
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    // --abrir: um .zip (que o Windows abre como pasta) chega aqui; o Finder descompacta em vez de só selecionar
    let cmd = format!("\"{exe}\" --abrir \"%1\"");
    let mut ok = true;
    let mut bk = String::new();
    if !enabled() {
        for k in KEYS {
            let old = read_default(k);
            bk += &format!("{k}\t{}\t{}\n", if old.is_some() { "1" } else { "0" }, old.clone().unwrap_or_default());
            let verb = format!("{k}\\arquivos");
            ok &= set_string(&verb, None, "Abrir no Finder");
            ok &= set_string(&format!("{verb}\\command"), None, &cmd);
            ok &= set_string(k, None, "arquivos");
            log(l, format!("registro: HKCU\\{k} = arquivos; {verb}\\command = {cmd}"));
        }
    } else {
        // já ligado: o programa pode ter mudado de nome/lugar: atualiza o caminho
        for k in KEYS {
            let verb = format!("{k}\\arquivos\\command");
            if read_default(&verb).as_deref() == Some(cmd.as_str()) {
                continue;
            }
            ok &= set_string(&verb, None, &cmd);
            log(l, format!("registro: HKCU\\{verb} = {cmd} (caminho atualizado)"));
        }
    }
    let c = format!("\"{exe}\"");
    if key_exists(WINE_CMD) {
        // Win+E já é nosso: confere o caminho também
        if let Some(cur) = read_default(WINE_CMD) {
            if cur != c && cur.contains("shell-proprio") {
                ok &= set_string(WINE_CMD, None, &c);
            }
        }
    } else {
        // Win+E: o comando "nova janela" do Explorador passa a abrir o Finder
        bk += &format!("{WINE_KEY}\t{}\t\n", if key_exists(WINE_KEY) { "existia" } else { "novo" });
        ok &= set_string(WINE_CMD, None, &c);
        ok &= set_string(WINE_CMD, Some("DelegateExecute"), "");
        log(l, format!("registro: HKCU\\{WINE_CMD} = {c} (Win+E)"));
    }
    if !bk.is_empty() {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(backup_path()) {
            let _ = f.write_all(bk.as_bytes());
        }
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    ok
}
/// Desliga: apaga o que criamos e devolve o que havia antes.
pub fn disable(l: &mut Vec<String>) -> bool {
    clean_legacy(l);
    for k in KEYS {
        delete_tree(&format!("{k}\\arquivos"));
        delete_default(k);
        log(l, format!("registro: removido HKCU\\{k}\\arquivos e o verbo padrão"));
    }
    let (mut wine_ours, mut wine_existed) = (false, false);
    for s in comum::app2d::read_lines(&backup_path()) {
        let p: Vec<&str> = s.splitn(3, '\t').collect();
        if p.len() < 3 {
            continue;
        }
        if p[0] == WINE_KEY {
            wine_ours |= p[1] == "novo";
            wine_existed |= p[1] == "existia";
            continue;
        }
        if p[1] == "1" {
            set_string(p[0], None, p[2]); // verbo padrão que havia antes
        }
    }
    if wine_ours && !wine_existed {
        delete_tree(WINE_KEY); // a chave inteira era nossa
    } else {
        delete_tree(&format!("{WINE_KEY}\\shell\\opennewwindow"));
    }
    log(l, "registro: removido o Win+E do Finder".into());
    for k in KEYS {
        delete_key(k);
    }
    let _ = std::fs::remove_file(backup_path());
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    !enabled()
}
