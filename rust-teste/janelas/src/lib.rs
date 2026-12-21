//! NovaWindow.dll em Rust (porte de src\janelas): a barra de título do Mac nas janelas dos outros programas.
//! Entra nos programas pelo gancho por thread que o Shell põe (GetMsgProc), ou pelo próprio app do Nova
//! (NovaPropria); nos programas de 32 bits pelo hospedeiro rundll32 (NovaHostW).
//!
//! TESTE: compilada só para conferir o porte. Nunca foi injetada em programa nenhum.
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments, dead_code, unused_imports, static_mut_refs)]

/// Toda entrada vinda de fora (procs de janela, ganchos, callbacks, exportadas) passa por aqui: a DLL roda dentro de
/// programas dos outros, e um pânico do Rust (índice fora, unwrap) derrubaria o programa. Com o perfil `dll`
/// (panic = "unwind", build-rust.ps1), o pânico vira o valor neutro da entrada; no perfil release (abort) é só a
/// mesma chamada.
#[inline]
pub fn guarda<R>(padrao: R, f: impl FnOnce() -> R) -> R {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => padrao,
    }
}

/// GetWindowSubclass pelo ordinal 411, como o comctl32.lib do C++: o comctl32 5.82 (o que o rundll32 de 32 bits e os
/// programas sem manifesto carregam) não exporta esse nome, e importado por nome (o do windows-rs) a DLL de 32 bits
/// inteira não carregava (erro 127): o hospedeiro de 32 bits abria a caixa de erro do rundll32 e saía.
mod ordinal {
    use comum::windows::Win32::Foundation::{BOOL, HWND};
    use comum::windows::Win32::UI::Shell::SUBCLASSPROC;
    #[link(name = "comctl32", kind = "raw-dylib")]
    extern "system" {
        #[link_ordinal(411)]
        // outro nome: com o mesmo, o linker pegava o __imp_GetWindowSubclass (por nome) do windows-targets
        pub fn GetWindowSubclassOrdinal411(hwnd: HWND, pfn: SUBCLASSPROC, id: usize, refdata: *mut usize) -> BOOL;
    }
}
pub unsafe fn GetWindowSubclass(h: comum::windows::Win32::Foundation::HWND, pfn: comum::windows::Win32::UI::Shell::SUBCLASSPROC, id: usize, refdata: Option<*mut usize>) -> comum::windows::Win32::Foundation::BOOL {
    ordinal::GetWindowSubclassOrdinal411(h, pfn, id, refdata.unwrap_or(std::ptr::null_mut()))
}

pub mod controles;
#[path = "../../shell/src/jogos.rs"]
pub mod jogos;
pub mod sombra;
pub mod sq;

mod mj {
    pub use std::collections::HashMap;
    pub use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    pub use std::sync::Mutex;

    pub use comum::windows::core::*;
    pub use comum::windows::Win32::Foundation::*;
    pub use comum::windows::Win32::Graphics::Direct2D::Common::*;
    pub use comum::windows::Win32::Graphics::Direct2D::*;
    pub use comum::windows::Win32::Graphics::Direct3D::*;
    pub use comum::windows::Win32::Graphics::Direct3D11::*;
    pub use comum::windows::Win32::Graphics::DirectComposition::*;
    pub use comum::windows::Win32::Graphics::Dxgi::*;
    pub use comum::windows::Win32::Graphics::DirectWrite::*;
    pub use comum::windows::Win32::Graphics::Dwm::*;
    pub use comum::windows::Win32::Graphics::Dxgi::Common::*;
    pub use comum::windows::Win32::Graphics::Gdi::*;
    pub use comum::windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    pub use comum::windows::Win32::System::DataExchange::COPYDATASTRUCT;
    pub use comum::windows::Win32::System::Diagnostics::Debug::*;
    pub use comum::windows::Win32::System::Environment::GetCommandLineW;
    pub use comum::windows::Win32::System::LibraryLoader::*;
    pub use comum::windows::Win32::System::Memory::*;
    pub use comum::windows::Win32::System::ProcessStatus::*;
    pub use comum::windows::Win32::System::Registry::*;
    pub use comum::windows::Win32::System::SystemInformation::*;
    pub use comum::windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    pub use comum::windows::Win32::System::SystemServices::*;
    pub use comum::windows::Win32::System::Threading::*;
    pub use comum::windows::Win32::UI::Accessibility::*;
    pub use comum::windows::Win32::UI::Controls::*;
    pub use comum::windows::Win32::UI::HiDpi::*;
    pub use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
    pub use comum::windows::Win32::UI::Shell::*;
    pub use comum::windows::Win32::UI::WindowsAndMessaging::*;
    pub use comum::*;

    pub use crate::{controles, jogos, sombra, sq};
    pub use crate::GetWindowSubclass;

    include!("mj1.rs");
    include!("mj2.rs");
    include!("mj3.rs");
    include!("mj4.rs");
    include!("mj5.rs");
    include!("mj6.rs");
}
