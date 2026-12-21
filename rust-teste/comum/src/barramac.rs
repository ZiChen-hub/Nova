//! Porte de src\comum\barra_mac.h: o app carrega a NovaWindow.dll da pasta dele e pede a barra de título do Mac
//! (NovaPropria). No teste em Rust (target\release) a DLL não está ao lado: fica a barra do Windows.

use windows::core::{s, PCWSTR};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::LibraryLoader::*;

use crate::{pc, wz, Global};

static ST: Global<Option<bool>> = Global::new(None);

pub fn ligar() -> bool {
    *ST.get().get_or_insert_with(|| unsafe {
        let p = crate::exe_dir().join("NovaWindow.dll");
        if !p.exists() {
            return false;
        }
        let w = wz(&p.to_string_lossy());
        let Ok(m) = LoadLibraryExW(pc(&w), None, LOAD_WITH_ALTERED_SEARCH_PATH) else { return false };
        let Some(f) = GetProcAddress(m, s!("NovaPropria")) else { return false };
        let f: unsafe extern "system" fn() -> BOOL = std::mem::transmute(f);
        let _ = PCWSTR::null();
        f().as_bool()
    })
}
