//! A parte do src\menu\context_menu.cpp que o Finder usa: o menu de contexto do Windows (IContextMenu) dos itens ou do
//! fundo da pasta, relido e redesenhado no visual do macOS (comum::ctxmenu, o mesmo menu dos outros apps e do Shell),
//! os verbos sem menu ("copy", "delete", "properties"...) e o objeto de interface (IDataObject, IDropTarget) de vários
//! itens.

use comum::ctxmenu;
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;

#[derive(Clone, Default, Debug)]
pub struct Resultado {
    /// um comando foi escolhido
    pub chosen: bool,
    /// escolheu Renomear: a janela dona faz a edição no lugar
    pub rename: bool,
    /// verbo canônico ("copy", "delete"...) quando a extensão informa
    pub verb: String,
    pub hr: HRESULT,
}

/// IShellFolder::GetUIObjectOf de vários itens da mesma pasta
pub fn get_ui_object<T: Interface>(owner: HWND, paths: &[String]) -> Result<T> {
    ctxmenu::get_ui_object(owner, paths)
}
/// Executa um verbo canônico sem mostrar menu.
pub fn invoke_verb(owner: HWND, folder: &str, paths: &[String], verb: &str) -> HRESULT {
    ctxmenu::invoke_verb(owner, folder, paths, verb)
}
/// Menu dos itens `paths` (da mesma pasta) ou, vazio, do fundo de `folder`. full = Shift (todas as opções).
pub fn show(owner: HWND, p: POINT, folder: &str, paths: &[String], full: bool) -> Resultado {
    let r = ctxmenu::show(owner, p, folder, paths, full);
    Resultado { chosen: r.chosen, rename: r.rename, verb: r.verb, hr: HRESULT(r.hr) }
}
/// repassa as mensagens de desenho dos submenus do Windows para o menu aberto
pub fn forward_owner_msg(m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    ctxmenu::forward_owner_msg(m, w, l)
}
/// Abre os menus do Windows uma vez numa thread, para o primeiro clique direito não esperar as extensões carregarem.
pub fn warmup_async(folder: String, file: String) {
    ctxmenu::warmup_async(folder, file);
}
