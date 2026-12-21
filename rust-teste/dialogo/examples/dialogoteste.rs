//! Testa a DialogoMac.dll sem registrá-la e sem abrir o Finder: carrega a DLL, pede a fábrica do diálogo de Abrir e
//! do de Salvar, configura como um programa faria e confere o que volta (sem chamar o Show).
use comum::windows::core::*;
use comum::windows::Win32::Foundation::HMODULE;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::LibraryLoader::*;
use comum::windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use comum::windows::Win32::UI::Shell::*;

fn main() -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let dll = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("DialogoMac.dll");
        let m = LoadLibraryW(&HSTRING::from(dll.to_string_lossy().as_ref()))?;
        let f = GetProcAddress(m, s!("DllGetClassObject")).expect("DllGetClassObject");
        let f: unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut core::ffi::c_void) -> HRESULT = std::mem::transmute(f);
        for (nome, clsid) in [("abrir", FileOpenDialog), ("salvar", FileSaveDialog)] {
            let mut p = std::ptr::null_mut();
            f(&clsid, &IClassFactory::IID, &mut p).ok()?;
            let fac = IClassFactory::from_raw(p);
            let d: IFileDialog = fac.CreateInstance(None)?;
            let tipos = [COMDLG_FILTERSPEC { pszName: w!("Texto"), pszSpec: w!("*.txt") }, COMDLG_FILTERSPEC { pszName: w!("Todos"), pszSpec: w!("*.*") }];
            d.SetFileTypes(&tipos)?;
            d.SetFileTypeIndex(2)?;
            d.SetFileName(w!("Sem título"))?;
            let o = d.GetOptions()?;
            d.SetOptions(o | FOS_FORCEFILESYSTEM)?;
            println!("{nome}: tipo={} opcoes=0x{:X} IFileDialog2={} Customize={} Open={} Save={}", d.GetFileTypeIndex()?, d.GetOptions()?.0, d.cast::<IFileDialog2>().is_ok(), d.cast::<IFileDialogCustomize>().is_ok(), d.cast::<IFileOpenDialog>().is_ok(), d.cast::<IFileSaveDialog>().is_ok());
            // o embrulho: o QueryInterface do objeto mora na DialogoMac.dll (gancho_qi); uma interface que ele não
            // implementa (IOleWindow) tem de vir do diálogo original, como no C++
            let qi = **(d.as_raw() as *const *const usize);
            let mut dono = HMODULE::default();
            let _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(qi as *const u16), &mut dono);
            println!("  embrulhado={} IOleWindow (do original)={} IUnknown igual={}", dono == m, d.cast::<comum::windows::Win32::System::Ole::IOleWindow>().is_ok(), d.cast::<IUnknown>()?.as_raw() == d.cast::<IUnknown>()?.as_raw());
            if let Ok(c) = d.cast::<IFileDialogCustomize>() {
                c.AddCheckButton(7, w!("Opção extra"), true)?;
                println!("  controle extra repassado: marcado={}", c.GetCheckButtonState(7)?.as_bool());
            }
        }
    }
    Ok(())
}
