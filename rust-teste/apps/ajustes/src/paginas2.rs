//! paginas.cpp (2ª parte): Transparência e Efeitos, Apple Intelligence e Siri, Central de Controle e Ilha Dinâmica.
#![allow(dead_code)]

use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use comum::windows::Win32::System::Power::*;
use comum::windows::Win32::System::SystemInformation::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::modelo::*;
use crate::paginas::*;
use crate::{na_interface, rebuild, set_setting, setting, text};

fn flag_set(k: &'static str) -> impl Fn(bool) {
    move |v| set_setting(k, if v { "1" } else { "0" })
}
fn flag_set_rb(k: &'static str) -> impl Fn(bool) {
    move |v| {
        set_setting(k, if v { "1" } else { "0" });
        rebuild();
    }
}
fn is1(k: &'static str, d: &'static str) -> impl Fn() -> bool {
    move || setting(k, d) == "1"
}
fn not0(k: &'static str, d: &'static str) -> impl Fn() -> bool {
    move || setting(k, d) != "0"
}
fn num(k: &str, d: &str) -> f32 {
    setting(k, d).trim().parse().unwrap_or(0.0)
}
/// 实时服务商代码（与 shell 的 ilha_live::cod_provedor 一致）：模型/音色按服务商分别保存，互不串改
fn live_cod(prov: &str) -> &'static str {
    match prov.trim().to_lowercase().as_str() {
        "qwen" | "dashscope" | "aliyun" | "bailian" | "qwen-omni" => "qwen",
        "doubao" | "volc" | "volcengine" | "seeduplex" | "seed-realtime" => "doubao",
        "openai" | "1" => "openai",
        _ => "gemini",
    }
}
fn live_modelo_combina(cod: &str, m: &str) -> bool {
    let l = m.to_lowercase();
    match cod {
        "qwen" => l.contains("qwen") || l.contains("omni"),
        "doubao" => l.contains("doubao") || l.contains("seed") || l.starts_with("1.") || l.starts_with("2."),
        "gemini" => l.contains("gemini"),
        "openai" => l.contains("gpt") || l.contains("realtime"),
        _ => false,
    }
}
fn live_voz_mostrar(prov: &str, def: &str) -> String {
    let cod = live_cod(prov);
    let v = setting(&format!("ilha_live_voz_{cod}"), "");
    if !v.trim().is_empty() {
        return v;
    }
    let antigo = setting("ilha_live_voz", "");
    let l = antigo.to_lowercase();
    let ok = match cod {
        "qwen" => ["tina", "cherry", "jennifer", "ethan", "dylan", "jiajia", "nofish", "aisha", "serena"].iter().any(|x| l.contains(x)),
        "doubao" => l.contains("zh_female") || l.contains("zh_male") || l.contains("uranus") || l.contains("bigtts") || l.contains("saturn") || l.contains("vivi") || l.contains("xiaohe"),
        "gemini" => !l.contains("neural") && !l.starts_with("zh") && !l.contains("zh_"),
        "openai" => ["marin", "cedar", "coral", "sage", "shimmer", "alloy", "ash", "ballad", "echo", "verse", "nova", "onyx", "fable"].contains(&l.as_str()),
        _ => true,
    };
    if !antigo.trim().is_empty() && ok {
        antigo
    } else {
        def.to_string()
    }
}
fn live_modelo_mostrar(prov: &str, def: &str) -> String {
    let cod = live_cod(prov);
    let v = setting(&format!("ilha_live_modelo_{cod}"), "");
    if !v.trim().is_empty() {
        return v;
    }
    let antigo = setting("ilha_live_modelo", "");
    if !antigo.trim().is_empty() && live_modelo_combina(cod, &antigo) {
        antigo
    } else {
        def.to_string()
    }
}
pub fn set_num2(k: &'static str) -> impl Fn(f32) {
    move |v| set_setting(k, &format!("{v:.2}"))
}

// ================= Aparência > Transparência e Efeitos
// O vidro do Shell (Dock, barra de menus, menus, Central de Controle, Spotlight e painéis): o do Sequoia, ou o Liquid
// Glass do macOS Tahoe em "Nítido" ou "Tingido". Tudo vai para ajustes.txt e o Shell reaplica na hora.
pub fn transparencia_efeitos() -> Page {
    let mut p = Page::default();
    let liquid = setting("liquid_glass", "0") == "1";
    let reduce = setting("reduzir_transparencia", "0") == "1";
    // modo leve ligado (a mesma conta do src/shell/leve.cpp): o vidro fica fosco mesmo com o botão ligado (issue #31)
    let leve_on = {
        let m = setting("modo_leve", "auto");
        if m == "1" {
            true
        } else if m == "0" {
            false
        } else {
            unsafe {
                let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
                let _ = GlobalMemoryStatusEx(&mut ms);
                let mut si = SYSTEM_INFO::default();
                GetNativeSystemInfo(&mut si);
                let mut ps = SYSTEM_POWER_STATUS::default();
                let bat = GetSystemPowerStatus(&mut ps).is_ok() && ps.ACLineStatus == 0;
                bat || ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0) <= 10.0 || si.dwNumberOfProcessors <= 4
            }
        }
    };
    // material: três miniaturas (papel de parede com um Dock de vidro em cima)
    let current = || {
        if setting("liquid_glass", "0") != "1" {
            0
        } else if setting("liquid_estilo", "nitido") == "tingido" {
            2
        } else {
            1
        }
    };
    let mat = custom(112.0, move |c, rr| unsafe {
        text(c, "Material", rf(rr.left + 10.0, rr.top, rr.left + 160.0, rr.top + 38.0), &c.body, c.text);
        let names = ["Sequoia", "Nítido", "Tingido"];
        let cur = current();
        let (w_, h, gap) = (92.0, 58.0, 16.0);
        let mut x = rr.right - 10.0 - 3.0 * w_ - 2.0 * gap;
        for k in 0..3 {
            let t = rf(x, rr.top + 12.0, x + w_, rr.top + 12.0 + h);
            // papel de parede: degradê com duas manchas de cor
            let st = if c.dark { [(0.0, col(0.1, 0.16, 0.38, 1.0)), (0.55, col(0.3, 0.12, 0.4, 1.0)), (1.0, col(0.55, 0.2, 0.25, 1.0))] } else { [(0.0, col(0.38, 0.62, 0.98, 1.0)), (0.55, col(0.78, 0.52, 0.95, 1.0)), (1.0, col(1.0, 0.62, 0.45, 1.0))] };
            if let Some(lg) = gradient(c, &st, pt(t.left, t.top), pt(t.right, t.bottom)) {
                c.rt.FillRoundedRectangle(&comum::rr(t, 6.0, 6.0), &lg);
            }
            fill_ellipse(c, pt(t.left + 30.0, t.bottom - 14.0), 10.0, col(1.0, 0.85, 0.35, 0.85));
            fill_ellipse(c, pt(t.right - 24.0, t.bottom - 20.0), 8.0, col(0.2, 0.85, 0.75, 0.8));
            // "Dock" de vidro
            let d = rf(t.left + 12.0, t.bottom - 22.0, t.right - 12.0, t.bottom - 7.0);
            let rad = if k == 0 { 3.5 } else { 7.5 };
            let a = [0.42, 0.16, 0.62][k];
            fill_rr(c, d, rad, if c.dark { col(0.13, 0.14, 0.15, a + 0.1) } else { col(1.0, 1.0, 1.0, a) });
            if k == 0 {
                stroke_rr(c, d, rad, col(1.0, 1.0, 1.0, 0.5), 0.6);
            } else {
                // contorno especular (claro em cima à esquerda e embaixo à direita)
                if let Some(lg) = gradient(c, &[(0.0, col(1.0, 1.0, 1.0, 0.95)), (0.5, col(1.0, 1.0, 1.0, 0.15)), (1.0, col(1.0, 1.0, 1.0, 0.7))], pt(d.left, d.top), pt(d.right, d.bottom)) {
                    c.rt.DrawRoundedRectangle(&comum::rr(inflate(d, -0.5), rad - 0.5, rad - 0.5), &lg, 1.0, None);
                }
                fill_rr(c, rf(d.left + 3.0, d.top + 1.5, d.right - 3.0, d.top + 4.5), 1.5, col(1.0, 1.0, 1.0, 0.22));
            }
            for (i, cl) in [0x0A84FFu32, 0x34C759, 0xFF9500, 0xFF2D55].iter().enumerate() {
                let ix = d.left + 7.0 + i as f32 * ((d.right - d.left - 14.0 - 9.0) / 3.0);
                fill_rr(c, rf(ix, d.top + 3.0, ix + 9.0, d.top + 12.0), 2.2, gg_rgb(*cl));
            }
            if k == cur {
                stroke_rr(c, inflate(t, 3.0), 8.0, c.accent, 2.5);
            }
            text(c, names[k], rf(t.left - 10.0, t.bottom + 6.0, t.right + 10.0, t.bottom + 24.0), &c.note_center, if k == cur { c.text } else { c.text2 });
            x += w_ + gap;
        }
    });
    let mat = on_click_at(mat, |p, rr| {
        let (w_, gap) = (92.0, 16.0);
        let mut x = rr.right - 10.0 - 3.0 * w_ - 2.0 * gap;
        for k in 0..3 {
            if p.x >= x - 6.0 && p.x <= x + w_ + 6.0 {
                if k == 0 {
                    // Sequoia: sai do Golden Gate e do Leopard também
                    set_setting("liquid_glass", "0");
                    set_setting("golden_gate", "0");
                    set_setting("leopard", "0");
                    set_setting("system1", "0");
                } else {
                    set_setting("liquid_estilo", if k == 1 { "nitido" } else { "tingido" });
                    set_setting("liquid_glass", "1");
                }
                rebuild();
            }
            x += w_ + gap;
        }
    });
    let mut lg = toggle("Liquid Glass", is1("liquid_glass", "0"), |v| {
        set_setting("liquid_glass", if v { "1" } else { "0" });
        if !v {
            set_setting("golden_gate", "0");
        } else {
            set_setting("leopard", "0");
            set_setting("system1", "0");
        }
        rebuild();
    }, "O vidro do macOS Tahoe: pouco fosco e mais vivo, com brilho nas bordas e cantos mais redondos.");
    lg.enabled = !reduce;
    // vidro real: a tela por baixo, com refração de verdade na borda (como o Tahoe); desligado, o vidro fosco
    let mut real = toggle("Vidro real (refração)", is1("vidro_real", "1"), flag_set_rb("vidro_real"), "O fundo aparece através do vidro e dobra nas bordas, com o brilho da luz na borda, como no Tahoe. Desligado, o vidro fica fosco.");
    real.enabled = liquid && !reduce && !leve_on;
    // o vidro real desenhado por um shader do Direct3D 11 (backdrop_gpu.rs no Shell); falhou, volta sozinho ao de sempre
    let mut gpu = toggle("Vidro pela GPU (DirectX)", is1("vidro_gpu", "0"), flag_set_rb("vidro_gpu"), "Desenha o vidro real com um shader do Direct3D: a lente é calculada em cada ponto da borda, as cores se separam na beirada e o brilho ganha reflexo. Se a placa de vídeo recusar, volta sozinho ao vidro de sempre.");
    gpu.enabled = liquid && setting("vidro_fosco", "0") != "1" && !reduce && !leve_on && setting("vidro_real", "1") == "1";
    // vidro_lente: o material do rust-glass no shader (arco-íris contínuo, borda escura com a cor do corpo, fio com a cor do conteúdo)
    let mut lente = toggle("Lente líquida", is1("vidro_lente", "1"), flag_set_rb("vidro_lente"), "Vidro pela GPU com a ótica do rust-glass: a borda separa as cores num arco-íris contínuo, a linha escura do contorno pega a cor do que está atrás e o fio de luz ganha a cor do conteúdo. Liga o vidro pela GPU junto.");
    lente.enabled = gpu.enabled;
    // vidro_animacoes: as interações do rust-glass (molas, lente nos botões, luz do toque, gotas, menus que crescem)
    let mut liquidas = toggle("Animações líquidas", is1("vidro_animacoes", "1"), |v| {
        set_setting("vidro_animacoes", if v { "1" } else { "0" });
        comum::liquido::set_ligado(v);
        rebuild();
    }, "Molas, o botão dos controles que vira lente e estica, a luz do toque, gotas que se fundem e menus que crescem de onde foram abertos, como no rust-glass. Desligado, as animações de antes.");
    liquidas.enabled = liquid;
    let sem_liq = crate::sem_liquido::linha(liquid && is1("vidro_animacoes", "1")());
    // "Onde usar" (vidro_animacoes_escopo): como no macOS 26 (padrão) ou em tudo (janelas, Dock, Mission Control,
    // notificações, barra de menus, Launchpad, Spotlight e alertas também em molas)
    let mut onde_liq = popup("Onde usar", &["Como no macOS", "Em tudo"], || if setting("vidro_animacoes_escopo", "mac") == "tudo" { 1 } else { 0 }, |i| {
        set_setting("vidro_animacoes_escopo", if i == 1 { "tudo" } else { "mac" });
        comum::liquido::recarregar();
    });
    onde_liq.enabled = liquid && is1("vidro_animacoes", "1")();
    let vel_anim = crate::paginas3::velocidade_animacoes();
    let mut frosted = toggle("Vidro fosco", is1("vidro_fosco", "0"), flag_set_rb("vidro_fosco"), "Desfoque mais suave e ajuste de saturação e brilho nos modos Claro e Escuro. Desligado, usa o Liquid Glass padrão.");
    frosted.enabled = liquid;
    let mut refr = slider("Refração nas bordas", 0.0, 1.0, || num("liquid_refracao", "0.6"), set_num2("liquid_refracao"), "Nenhum", "Forte");
    refr.enabled = liquid && !reduce;
    refr.has_def = true;
    refr.def = 0.6;
    // GitHub #3: a força do contorno (aro de luz) do Liquid Glass, 0 a 200 % (vidro_contorno; 100 = o original)
    let mut fio = slider("Contorno do vidro", 0.0, 2.0, || num("vidro_contorno", "100") / 100.0, |v| {
        let t = format!("{}", (v * 100.0).round() as i32);
        set_setting("vidro_contorno", &t);
        comum::vidro::set_contorno(&t); // os ícones de vidro deste app também
    }, "Nenhum", "Forte");
    fio.enabled = liquid && !reduce;
    fio.has_def = true;
    fio.def = 1.0;
    let mut redo = button("Se o vidro ficar fosco, preto ou parado, refaz o Liquid Glass sem reiniciar o Shell.", "Reiniciar o Liquid Glass", || {
        let msg = reg_msg("ShellReiniciarVidro");
        if let Some(sh) = shell_msg_window() {
            unsafe {
                let _ = PostMessageW(sh, msg, WPARAM(0), LPARAM(0));
            }
        }
    }, "");
    redo.enabled = liquid && !reduce;
    let sub = "Vale para o Dock, a barra de menus, os menus, a Central de Controle, o Spotlight e os painéis do Shell.";
    // issues #138 e #140: "Efeitos de transparência" do Windows desligado deixa o desfoque do Windows sólido, e com ele o
    // vidro fosco do Nova (Dock, barra, notificações, segundo monitor). Diz isso aqui e liga com um clique.
    {
        use comum::windows::Win32::System::Registry::*;
        let (mut v, mut n) = (1u32, 4u32);
        let sem_transp = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, comum::windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), comum::windows::core::w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n)).is_ok() && v == 0
        };
        if sem_transp && !reduce {
            let liga = button(
                "\"Efeitos de transparência\" está desligado nas Configurações do Windows (Personalização > Cores). Com ele desligado, o vidro fosco fica sólido.",
                "Ligar",
                || unsafe {
                    let um = 1u32;
                    let _ = RegSetKeyValueW(HKEY_CURRENT_USER, comum::windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), comum::windows::core::w!("EnableTransparency"), REG_DWORD.0, Some(&um as *const _ as *const _), 4);
                    let mut r = 0usize;
                    let _ = comum::windows::Win32::UI::WindowsAndMessaging::SendMessageTimeoutW(
                        comum::windows::Win32::UI::WindowsAndMessaging::HWND_BROADCAST,
                        comum::windows::Win32::UI::WindowsAndMessaging::WM_SETTINGCHANGE,
                        comum::windows::Win32::Foundation::WPARAM(0),
                        comum::windows::Win32::Foundation::LPARAM(comum::windows::core::w!("ImmersiveColorSet").as_ptr() as isize),
                        comum::windows::Win32::UI::WindowsAndMessaging::SMTO_ABORTIFHUNG,
                        500,
                        Some(&mut r),
                    );
                    rebuild();
                },
                "",
            );
            p.groups.push(g(vec![liga], "Transparência do Windows", ""));
        }
        // issue #174: a Economia de energia do Windows também desliga o desfoque do Windows (sem mexer no ajuste acima)
        let mut ps = comum::windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
        if !sem_transp && !reduce && unsafe { comum::windows::Win32::System::Power::GetSystemPowerStatus(&mut ps) }.is_ok() && ps.SystemStatusFlag == 1 {
            p.groups.push(g(
                vec![note("A Economia de energia do Windows está ligada e desliga a transparência do Windows: o vidro fosco fica sólido até ela desligar (Configurações do Windows > Sistema > Energia e bateria).")],
                "Transparência do Windows",
                "",
            ));
        }
    }
    if liquid && !reduce && leve_on {
        p.groups.push(g(vec![mat, lg, real, gpu, lente, liquidas, onde_liq.clone(), sem_liq.clone(), vel_anim.clone(), note("O Modo leve está ligado e deixa o vidro fosco. Para usar o vidro real, mude o Modo leve para Desligado, em Desempenho, mais abaixo."), frosted, refr, fio, redo], "Vidro", sub));
    } else if reduce {
        // issue #140: as opções de vidro ficam cinza; aqui diz por quê
        p.groups.push(g(vec![mat, lg, note("\"Reduzir transparência\" está ligado, mais abaixo: ele deixa o vidro quase opaco e trava o Liquid Glass e o vidro real. Desligue para mudar estas opções."), real, gpu, lente, liquidas, onde_liq.clone(), sem_liq.clone(), vel_anim.clone(), frosted, refr, fio, redo], "Vidro", sub));
    } else {
        p.groups.push(g(vec![mat, lg, real, gpu, lente, liquidas, onde_liq.clone(), sem_liq.clone(), vel_anim.clone(), frosted, refr, fio, redo], "Vidro", sub));
    }
    let red = toggle("Reduzir transparência", is1("reduzir_transparencia", "0"), flag_set_rb("reduzir_transparencia"), "Deixa o vidro quase opaco (e desliga o Liquid Glass).");
    let mut tint = slider("Transparência do vidro", 0.0, 1.0, || num("vidro_tinta", "0.5"), set_num2("vidro_tinta"), "Transparente", "Opaco");
    tint.enabled = !reduce;
    tint.has_def = true;
    tint.def = 0.5;
    let mut bar = toggle("Mostrar fundo da barra de menus", not0("barra_fundo", "1"), flag_set("barra_fundo"), "Desligado, a barra fica sem fundo, só com o papel de parede atrás (como no Tahoe).");
    bar.enabled = !reduce && !liquid; // no Tahoe a barra nunca tem fundo, como no macOS 26
    let mut bar_glass = toggle("Barra de menus de vidro (Liquid Glass)", is1("barra_vidro", "0"), flag_set("barra_vidro"), "O vidro do Dock atrás da barra de menus: as letras ficam legíveis em qualquer papel de parede.");
    bar_glass.enabled = !reduce && liquid;
    let mut menu_glass = toggle("Menus de vidro (Liquid Glass)", is1("menu_vidro", "0"), flag_set("menu_vidro"), "Os menus (clique direito, barra de menus e Dock) ficam com o vidro claro do Dock, com refração na borda.");
    menu_glass.enabled = !reduce && liquid;
    // macOS 26: "Permitir tingir janelas com o papel de parede"
    let wtint = toggle("Permitir tingir janelas com o papel de parede", not0("tingir_janelas", "1"), flag_set("tingir_janelas"), "A barra lateral dos apps (Lembretes, Calendário, Contatos, Fotos, Música) ganha um pouco da cor do papel de parede. Vale ao abrir o app de novo.");
    p.groups.push(g(vec![red, tint, bar, bar_glass, menu_glass, wtint], "Transparência", ""));
    let genie = toggle("Efeito gênio ao minimizar", is1("genio", "1"), flag_set("genio"), "");
    let anim = toggle("Animar aplicativos ao abrir", is1("animar_abertura", "1"), flag_set("animar_abertura"), "");
    p.groups.push(g(vec![genie, anim], "Efeitos", ""));
    // Modo leve (src/shell/leve.cpp): PC fraco ou notebook na bateria
    let leve = popup("Modo leve", &["Automático", "Ligado", "Desligado"], || match setting("modo_leve", "auto").as_str() {
        "1" => 1,
        "0" => 2,
        _ => 0,
    }, |i| {
        set_setting("modo_leve", match i {
            1 => "1",
            2 => "0",
            _ => "auto",
        });
        rebuild();
    });
    // issue #541: o vidro some na Economia de Energia do Windows; o vidro real do Liquid Glass pode continuar
    let mut eco = toggle("Manter o vidro na Economia de Energia", is1("vidro_economia", "0"), flag_set("vidro_economia"), "Com o Liquid Glass, o vidro continua transparente na bateria e com a Economia de Energia do Windows ligada, em vez da cor sólida. Gasta um pouco mais de bateria.");
    eco.enabled = liquid && !reduce;
    p.groups.push(g(vec![leve, note("Menos vidro e animações a 60 quadros por segundo, para PCs com vídeo integrado ou pouca memória. No Automático, liga na bateria e em PCs com até 8 GB de memória ou 4 núcleos."), eco], "Desempenho", ""));
    p
}
pub fn shell_msg_window() -> Option<HWND> {
    unsafe { FindWindowExW(HWND_MESSAGE, None, comum::windows::core::w!("ShellMensagens"), comum::windows::core::PCWSTR::null()).ok().or_else(|| find_window("ShellMensagens")) }
}

// ================= Apple Intelligence e Siri → Copilot e Fala
// Siri com a chave do próprio usuário (issue #39). A chave e um modelo fora da lista entram pela área de transferência.
fn texto_copiado() -> String {
    clipboard_get_text(HWND::default()).unwrap_or_default().trim().to_string()
}
static SIRI_BUSCANDO: AtomicUsize = AtomicUsize::new(0);
static SIRI_ERRO: Global<String> = Global::new(String::new());
static MIC_NIVEL: Global<String> = Global::new(String::new());
static MIC_TESTANDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn siri_busca_modelos(prov: usize) {
    if SIRI_BUSCANDO.swap(prov, Ordering::SeqCst) != 0 {
        return;
    }
    rebuild();
    std::thread::spawn(move || {
        let mut erro = String::new();
        let l = siri::lista_modelos(prov, &mut erro);
        // o resultado vale na thread da interface (Setting/SetSetting não são para duas threads)
        na_interface(Box::new(move || {
            if !l.is_empty() {
                set_setting(&format!("siri_modelos_{prov}"), &l.join("|"));
                let atual = setting("siri_modelo", "");
                if setting("siri_provedor", "0").trim().parse::<usize>().unwrap_or(0) == prov && !l.contains(&atual) {
                    set_setting("siri_modelo", &l[0]);
                }
                SIRI_ERRO.get().clear();
            } else {
                *SIRI_ERRO.get() = erro.clone();
            }
            SIRI_BUSCANDO.store(0, Ordering::SeqCst);
            rebuild();
        }));
    });
}
pub fn inteligencia() -> Page {
    let mut p = Page::default();
    p.groups.push(plain(hero(0xE720, C_PURPLE, "Siri", "Pergunte pelo Spotlight: digite a pergunta e escolha \"Perguntar à Siri\". A Siri usa um serviço de IA com a sua própria chave, um modelo no próprio PC ou um app de IA que já está instalado.")));
    let provs = &siri::PROVEDORES;
    let prov = setting("siri_provedor", "0").trim().parse::<usize>().unwrap_or(0).min(provs.len() - 1);
    let nomes: Vec<String> = provs.iter().map(|pv| pv.nome.to_string()).collect();
    let rp = popup_v("AI 服务商（Siri 与 Jarvis 共用）", nomes, move || prov as i32, |i| {
        set_setting("siri_provedor", &i.to_string());
        let v = &siri::PROVEDORES;
        if i <= 0 || i as usize >= v.len() {
            rebuild();
            return;
        }
        let i = i as usize;
        // o modelo: o primeiro da última lista que o serviço deu, ou a sugestão
        let lista = setting(&format!("siri_modelos_{i}"), "");
        let primeiro = lista.split('|').next().unwrap_or("").to_string();
        set_setting("siri_modelo", &if !primeiro.is_empty() { primeiro } else { v[i].modelos.first().map(|s| s.to_string()).unwrap_or_default() });
        // sem chave a pedir (local) ou com a chave já colada: busca a lista atual
        if !v[i].caminho_modelos.is_empty() && (!v[i].precisa_chave || !siri::le_chave(i).is_empty()) {
            siri_busca_modelos(i);
        }
        rebuild();
    });
    let mut rows = vec![rp];
    let mut nota = String::new();
    if prov == 0 && crate::golden() {
        // macOS 27: sem a Siri, o Spotlight volta à cápsula do macOS 26 (shell/src/spotlight.rs, mod liquid)
        nota = tr("Com a Siri desligada, o Spotlight volta ao estilo do macOS Tahoe: a cápsula com a lupa, sem o microfone e sem perguntas à Siri.");
    }
    if prov > 0 {
        let pv = &provs[prov];
        if pv.fmt == siri::Formato::Cli {
            nota = format!("{} {}", tr("Usa o app instalado neste PC, com a conta que já está entrada nele (sem chave aqui). As respostas demoram um pouco mais."), pv.site);
        } else {
            // a lista do serviço (a última que veio) ou as sugestões
            let lista = setting(&format!("siri_modelos_{prov}"), "");
            let mut ms: Vec<String> = lista.split('|').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
            if ms.is_empty() {
                ms = pv.modelos.iter().map(|s| s.to_string()).collect();
            }
            // o OpenRouter tem centenas: só os que cabem na tela (issue #503, 02/12/2026: 60 itens passavam da tela e o
            // menu não rola); o preferido vem antes, e "Colar nome" abaixo usa qualquer outro
            let cabem = unsafe {
                let mut wa = RECT::default();
                let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut RECT as *mut core::ffi::c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
                let alt = (wa.bottom - wa.top) as f32 / (comum::windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0);
                ((alt * 0.45 / 22.0) as usize).clamp(8, 60)
            };
            ms.truncate(cabem);
            let atual = setting("siri_modelo", ms.first().map(|s| s.as_str()).unwrap_or(""));
            if !atual.is_empty() && !ms.contains(&atual) {
                ms.insert(0, atual.clone());
            }
            if !ms.is_empty() {
                let sel = ms.iter().position(|m| *m == atual).unwrap_or(0) as i32;
                let ms2 = ms.clone();
                rows.push(popup_v("模型", ms, move || sel, move |i| {
                    if let Some(m) = ms2.get(i as usize) {
                        set_setting("siri_modelo", m);
                    }
                    rebuild();
                }));
            }
            let det = if SIRI_BUSCANDO.load(Ordering::SeqCst) != 0 {
                tr("正在获取模型列表…")
            } else if !SIRI_ERRO.get().is_empty() {
                format!("{} {}", tr("获取失败："), SIRI_ERRO.get())
            } else {
                tr("从服务商获取当前账号可用的模型列表。")
            };
            rows.push(button("模型列表", "刷新", move || siri_busca_modelos(prov), &det));
            if pv.fmt == siri::Formato::Gemini {
                // issue #42: respostas com a pesquisa do Google
                rows.push(toggle("联网搜索（Google）", not0("siri_web", "1"), flag_set("siri_web"), "遇到新闻、天气或最新信息时，让 Gemini 先用 Google 搜索再回答。"));
            }
            rows.push(button("使用其他模型", "粘贴名称", || {
                let t = texto_copiado();
                if !t.is_empty() && t.chars().count() < 120 && !t.contains([' ', '\r', '\n', '\t', '"']) {
                    set_setting("siri_modelo", &t);
                }
                rebuild();
            }, "复制服务商网站上的模型名称后粘贴到这里。"));
            if pv.precisa_chave {
                let k = siri::le_chave(prov);
                rows.push(button("API Key", "粘贴 Key", move || {
                    let t = texto_copiado();
                    if !t.is_empty() && t.len() < 400 && !t.contains([' ', '\r', '\n', '\t']) && siri::grava_chave(prov, &t) {
                        siri_busca_modelos(prov);
                    }
                    rebuild();
                }, &if k.is_empty() { "还没有 Key：复制 Key 后点击「粘贴 Key」。".to_string() } else { siri::chave_mascarada(&k) }));
                if !k.is_empty() {
                    rows.push(button("删除本机保存的 Key", "删除", move || {
                        siri::grava_chave(prov, "");
                        rebuild();
                    }, ""));
                }
                nota = format!("在服务商网站获取 Key 后点击「粘贴 Key」。Key 会加密保存在当前 Windows 账户中，提问由本机直接发送给服务商。{}", pv.site);
            } else {
                nota = format!("在本机运行，提问不会离开电脑；提问前请先打开对应应用。{}", pv.site);
            }
        }
    }
    p.groups.push(g(rows, "Siri", &nota));
    {
        // 实时全双工会话（Siri 与 Jarvis 共用）：开启后，两者的语音输入、语音输出与打字追问都走这里配置的实时模型。
        // Gemini Live、通义千问 Qwen-Omni-Realtime（阿里云百炼）、豆包实时（火山引擎）— 后两者国内直连、各自独立 Key。
        let prov = setting("ilha_live_provedor", "gemini").to_lowercase();
        let chave = siri::le_chave_live_de(&prov);
        let mut r = Vec::new();
        r.push(toggle(
            "实时全双工会话总开关（Siri 与 Jarvis 共用）",
            is1("ilha_live", "0"),
            flag_set_rb("ilha_live"),
            "开启后：Siri 和 Jarvis 无论语音还是打字都走本组的实时模型。Jarvis 直接播放模型返回的音频并同步显示流式字幕；Siri 不播放音频，只显示流式文字。关闭后：语音输入走下方单独配置的语音识别（Whisper/Groq），Jarvis 的语音输出走单独配置的语音引擎/音色/语速/音调。",
        ));
        // 只在开启时才展示实时模式的全部子选项；关闭时折叠为一句提示，避免占满页面
        let vivo = setting("ilha_live", "0") == "1";
        if vivo {
        r.push(popup(
            "实时服务商",
            &["Gemini Live（Google · 需要代理）", "通义千问 Qwen-Omni-Realtime（阿里云百炼 · 国内直连）", "豆包实时（火山引擎 · 国内直连）", "OpenAI Realtime（需外网）"],
            move || match setting("ilha_live_provedor", "gemini").to_lowercase().as_str() {
                "qwen" | "dashscope" | "aliyun" | "bailian" => 1,
                "doubao" | "volc" | "volcengine" | "seeduplex" => 2,
                "openai" => 3,
                _ => 0,
            },
            |i| {
                let codigos = ["gemini", "qwen", "doubao", "openai"];
                let i = (i.max(0) as usize).min(3);
                set_setting("ilha_live_provedor", codigos[i]);
                // 模型与音色按服务商分别保存（ilha_live_modelo_<prov> / ilha_live_voz_<prov>），切换服务商不会改动另一家
                rebuild();
            },
        ));
        let desc_chave = match prov.as_str() {
            "qwen" | "dashscope" | "aliyun" | "bailian" => "百炼 API Key：阿里云百炼控制台 → API-KEY 管理（bailian.console.aliyun.com）",
            "doubao" | "volc" | "volcengine" | "seeduplex" => "豆包语音 API Key：火山引擎「豆包语音控制台」→ API Key 管理（console.volcengine.com/speech/new/setting/apikeys）。注意：不是火山方舟（ark- 开头）的密钥，两者不通用。",
            _ => "Gemini API Key（aistudio.google.com）",
        };
        let p1 = prov.clone();
        r.push(button("API Key", "粘贴 Key", move || {
            let t = texto_copiado();
            let t = t.trim();
            if !t.is_empty() && t.len() < 400 && !t.contains(char::is_whitespace) {
                siri::grava_chave_live_de(&p1, t);
            }
            rebuild();
        }, &if chave.is_empty() { "还没有 Key：复制 Key 后点击「粘贴 Key」。".to_string() } else { siri::chave_mascarada(&chave) }));
        if !chave.is_empty() {
            let p2 = prov.clone();
            r.push(button("删除本机保存的 Key", "删除", move || {
                siri::grava_chave_live_de(&p2, "");
                rebuild();
            }, ""));
        }
        r.push(note(desc_chave));
        let (modelo_def, voz_def) = match prov.as_str() {
            "qwen" | "dashscope" | "aliyun" | "bailian" => ("qwen3.5-omni-flash-realtime", "Tina"),
            "doubao" | "volc" | "volcengine" | "seeduplex" => ("Doubao-Seed-Realtime-1.0", "zh_female_vv_uranus_bigtts"),
            "openai" => ("gpt-4o-realtime-preview", "alloy"),
            _ => ("gemini-2.0-flash-exp", "Puck"),
        };
        let cod = live_cod(&prov);
        let chave_modelo = format!("ilha_live_modelo_{cod}");
        let chave_voz = format!("ilha_live_voz_{cod}");
        let modelo_mostrado = live_modelo_mostrar(&prov, modelo_def);
        let voz_mostrada = live_voz_mostrar(&prov, voz_def);
        r.push(button("实时模型", "粘贴名称", move || {
            let t = texto_copiado();
            let t = t.trim();
            if !t.is_empty() && t.chars().count() < 80 && !t.contains([' ', '\r', '\n', '\t', '"']) {
                set_setting(&chave_modelo, t);
            }
            rebuild();
        }, &modelo_mostrado));
        r.push(button("实时音色", "粘贴名称", move || {
            let t = texto_copiado();
            let t = t.trim();
            if !t.is_empty() && t.chars().count() < 80 && !t.contains([' ', '\r', '\n', '\t', '"']) {
                set_setting(&chave_voz, t);
            }
            rebuild();
        }, &voz_mostrada));
        if prov == "qwen" || prov == "dashscope" || prov == "aliyun" || prov == "bailian" {
            r.push(button("百炼业务空间 ID", "粘贴 ID", || {
                let t = texto_copiado();
                let t = t.trim();
                if !t.is_empty() && t.chars().count() < 80 && !t.contains(char::is_whitespace) {
                    set_setting("ilha_live_workspace", t);
                }
                rebuild();
            }, &setting("ilha_live_workspace", "留空则使用 dashscope.aliyuncs.com；qwen3.8-omni-flash-realtime 需填业务空间 ID")));
            r.push(note("Qwen-Omni-Realtime：实时音频输入，语音 + 文字流式输出，支持 Function Calling 控制电脑。默认 qwen3.5-omni-flash-realtime 走 dashscope.aliyuncs.com；qwen3.8-omni-flash-realtime 必须填业务空间 ID。每个服务商的模型与音色分别保存，可安全切换对比。"));
        } else if prov == "doubao" || prov == "volc" || prov == "volcengine" || prov == "seeduplex" {
            r.push(note("豆包实时：Doubao-Seed-Realtime-1.0 支持音频 + 文字流式输出、Function Calling；想只用语音时把模型改为 1.2.6.1（Seeduplex）。若提示 requested resource not granted，说明火山引擎账号还未开通对应语音服务，请到豆包语音控制台开通/授权。"));
        }
        r.push(toggle(
            "实时模式可插话打断（实验性）",
            is1("ilha_live_barge_in", "1"),
            flag_set("ilha_live_barge_in"),
            "开启后 Jarvis 播报时你提高音量说话会立即打断它并听你说；用自适应回声门限区分人声和扬声器回声，外放音量很大时可能误触发。关闭后播报期间完全静音麦克风（半双工防回声）。",
        ));
        r.push(slider(
            "实时单次会话最长时长（分钟，0 = 不限）",
            0.0,
            120.0,
            || num("ilha_live_max_min", "30"),
            |v| set_setting("ilha_live_max_min", &format!("{v:.0}")),
            "0",
            "120",
        ));
        r.push(note("开启总开关后，实时模型同时接管 Siri 与 Jarvis：Jarvis 播放模型音频 + 字幕，Siri 只显示文字（静音）。关闭总开关后，两者语音输入用各自 ASR，Jarvis 用下方独立的 TTS 引擎与音色。"));
        r.push(button("测试实时连接", "开始测试", || {
            let exe = comum::install_dir().join("bin").join("NovaShell.exe");
            let arq = std::env::temp_dir().join(format!("nova-live-teste-{}.txt", std::process::id()));
            let _ = std::fs::remove_file(&arq);
            let arq_c = arq.clone();
            std::thread::spawn(move || {
                use std::os::windows::process::CommandExt;
                let mut cmd = std::process::Command::new(&exe);
                cmd.arg(format!("--teste-live={}", arq_c.to_string_lossy())).creation_flags(0x0800_0000);
                let texto = match cmd.spawn() {
                    Ok(mut filho) => {
                        let inicio = std::time::Instant::now();
                        loop {
                            match filho.try_wait() {
                                Ok(Some(_)) => break,
                                Ok(None) => {
                                    if inicio.elapsed().as_secs() > 30 {
                                        let _ = filho.kill();
                                        break;
                                    }
                                    std::thread::sleep(std::time::Duration::from_millis(150));
                                }
                                Err(_) => break,
                            }
                        }
                        std::fs::read_to_string(&arq_c).unwrap_or_else(|_| "测试没有返回结果（可能超时或被系统拦截）。".into())
                    }
                    Err(e) => format!("无法启动测试：{e}"),
                };
                let _ = std::fs::remove_file(&arq_c);
                crate::na_interface(Box::new(move || {
                    let t = wz(&texto);
                    let c = wz("实时连接测试");
                    unsafe {
                        MessageBoxW(None, pc(&t), pc(&c), MB_OK | MB_ICONINFORMATION | MB_TOPMOST);
                    }
                }));
            });
        }, "用当前服务商、模型与 Key 测试一次实时握手（约 8 秒），结果以弹窗显示，不会打开终端窗口。"));
        } else {
            r.push(note("实时全双工已关闭：当前走上方「大脑服务与模型」与下方「Jarvis 专属」里的语音识别（Whisper / Groq）和语音引擎。打开上面的总开关后，这里会展开实时服务商、API Key、实时模型、音色、插话打断、会话时长与连接测试等选项；同时非实时专用的语音输出与识别选项会自动收起。"));
        }
        p.groups.push(g(r, "实时全双工会话（Realtime · 全双工多模态）", if vivo { "麦克风和屏幕会持续发送到所选服务商。Key 加密保存在当前 Windows 账户中，不会上传到任何仓库；缺 Key 时会提示并保持原模式。" } else { "当前为关闭状态，仅显示总开关；开启后才有实时模型相关选项。" }));
    }
    {
        // 麦克风选择 + 电平检测（SayHand mic 思路，设置即时生效）
        let devs = comum::microfone::dispositivos();
        let n_devs = devs.len();
        let mut opts = vec!["系统默认麦克风".to_string()];
        opts.extend(devs);
        let atual_i = setting("ilha_mic", "").trim().parse::<usize>().ok().and_then(|i| if i < n_devs { Some(i as i32 + 1) } else { None }).unwrap_or(0);
        let mut r = Vec::new();
        r.push(popup_v(
            "语音输入麦克风（Siri 与 Jarvis 共用）",
            opts,
            move || {
                setting("ilha_mic", "").trim().parse::<usize>().ok().and_then(|i| if i < n_devs { Some(i as i32 + 1) } else { None }).unwrap_or(0)
            },
            move |i| {
                if i <= 0 {
                    set_setting("ilha_mic", "");
                } else {
                    set_setting("ilha_mic", &(i - 1).to_string());
                }
                rebuild();
            },
        ));
        let _ = atual_i;
        let nivel_txt = MIC_NIVEL.get().clone();
        r.push(button(
            "麦克风电平检测",
            "开始检测",
            || {
                if MIC_TESTANDO.swap(true, Ordering::SeqCst) {
                    return;
                }
                *MIC_NIVEL.get() = "正在检测麦克风电平（约 2 秒，请对着麦克风正常说话）…".into();
                na_interface(Box::new(rebuild));
                std::thread::spawn(|| {
                    let txt = match comum::microfone::medir_nivel(2000) {
                        Ok((pico, med)) => {
                            let estado = if pico < 0.008 {
                                "几乎没有信号：请检查麦克风连接或 Windows 隐私权限"
                            } else if pico < 0.04 {
                                "声音偏小，可以靠近一些或更换麦克风"
                            } else {
                                "信号正常"
                            };
                            format!("最大电平 {:.1}% / 平均 {:.1}%（{}）", pico * 100.0, med * 100.0, estado)
                        }
                        Err(e) => format!("检测失败：{e}"),
                    };
                    *MIC_NIVEL.get() = txt;
                    MIC_TESTANDO.store(false, Ordering::SeqCst);
                    na_interface(Box::new(rebuild));
                });
            },
            &nivel_txt,
        ));
        r.push(note("选择后立即写入 ilha_mic，下一次语音输入/实时会话生效（无需重启 Nova）。电平检测会用当前选择的麦克风采样约 2 秒，最大电平接近 0 时请检查 Windows 隐私权限或换一个麦克风；声纹录入也使用这里的麦克风。"));
        p.groups.push(g(r, "麦克风（Siri 与 Jarvis 共用）", "语音识别、实时会话、声纹录入和名字唤醒都使用这里选择的麦克风。"));
    }
    {
        // issue #38: instruções personalizadas (o que a Siri sabe sobre você e como responder), num .txt editável
        let ins = siri::instrucoes();
        let det = if ins.is_empty() {
            "还没有自定义指令，点击编辑填写你希望 Siri / Jarvis 知道的信息和回答风格。".to_string()
        } else if ins.chars().count() > 90 {
            format!("{}…", ins.chars().take(90).collect::<String>())
        } else {
            ins
        }
        .replace(['\r', '\n'], " ");
        p.groups.push(g(vec![button("自定义指令（Siri 与 Jarvis 共用）", "编辑…", || {
            let f = siri::arquivo_instrucoes();
            if !f.exists() {
                let _ = std::fs::write(&f, format!("# Siri / Jarvis 自定义指令：在下方写你希望它知道的个人信息、称呼、偏好与回答方式。\n# 以 # 开头的行会被忽略；保存文件后，下一次提问立即生效。\n\n"));
            }
            shell_open(&f.to_string_lossy(), None);
        }, &det)], "自定义指令（Siri 与 Jarvis 共用）", "这些指令会随每次提问一起发送给所选服务商（包括本地模型和实时会话）。"));
    }
    p
}

// ================= Central de Controle (a nossa barra de menus)
fn show_hide(label: &str, key: &'static str, def: &'static str, icon: u16, color: u32) -> Row {
    let mut r = popup(label, &["Mostrar na Barra de Menus", "Não Mostrar na Barra de Menus"], move || if setting(key, def) == "1" { 0 } else { 1 }, move |i| set_setting(key, if i == 0 { "1" } else { "0" }));
    r.icon = icon;
    r.icon_color = color;
    r
}
/// o Foco na barra, como no Mac: sempre, só quando ativo ou nunca
fn foco_na_barra() -> Row {
    const V: [&str; 3] = ["1", "ativo", "0"];
    let mut r = popup(
        "Foco",
        &["Mostrar na Barra de Menus", "Mostrar Quando Ativo", "Não Mostrar na Barra de Menus"],
        || V.iter().position(|v| *v == setting("barra_foco", "1")).unwrap_or(0) as i32,
        |i| set_setting("barra_foco", V[(i as usize).min(2)]),
    );
    r.icon = 0xE708;
    r.icon_color = C_PURPLE;
    r
}
fn with_icon(mut r: Row, icon: u16, color: u32) -> Row {
    r.icon = icon;
    r.icon_color = color;
    r
}
pub(crate) fn estilo_bateria() -> Row {
    use comum::ajustes::{EstiloBateria, BARRA_BATERIA_ESTILO};

    popup(
        "Estilo da bateria na barra de menus",
        &["Ícone com porcentagem dentro", "Ícone com porcentagem ao lado", "Só o ícone"],
        || EstiloBateria::ler(&setting(BARRA_BATERIA_ESTILO, ""), crate::golden()).indice(),
        |i| {
            if let Some(estilo) = EstiloBateria::OPCOES.get(i as usize) {
                set_setting(BARRA_BATERIA_ESTILO, estilo.valor());
            }
        },
    )
}
pub fn central_controle() -> Page {
    let mut p = Page::default();
    // som e Bluetooth: fora da barra por padrão, como no Mac; a Siri no canto da barra
    p.groups.push(g(vec![
        show_hide("Wi\u{2011}Fi", "barra_wifi", "1", 0xE701, C_BLUE),
        show_hide("Bluetooth", "barra_bluetooth", "0", 0xE702, C_BLUE),
        show_hide("Som", "barra_som", "0", 0xE767, C_PURPLE),
        show_hide("Spotlight", "barra_spotlight", "1", 0xE721, C_GRAY),
        show_hide("Siri", "barra_siri", "1", 0xE720, C_PURPLE),
        foco_na_barra(),
        // a sigla do idioma do teclado (TR, EN...) na barra: o Shell já lia barra_teclado, só faltava a opção aqui
        show_hide("Teclado", "barra_teclado", "1", 0xE765, C_GRAY),
        show_hide("Teclado de toque do Windows", "barra_teclado_toque", "0", 0xE765, C_GRAY),
    ], "Módulos da Central de Controle", "Estes módulos ficam na Central de Controle. Você pode escolher quando eles também aparecem na barra de menus."));
    // pedido do Discord (alipp): um controle de brilho para cada tela no detalhe da Tela; desligado por padrão
    p.groups.push(g(vec![with_icon(toggle("Brilho de cada tela", is1("cc_brilho_por_monitor", "0"), flag_set("cc_brilho_por_monitor"), "Com mais de uma tela, o módulo Tela da Central de Controle mostra um controle de brilho para cada uma (as que aceitam DDC/CI e a tela do notebook)."), 0xE706, C_BLUE)], "Tela", ""));
    p.groups.extend(barra_menus().groups);
    p
}

// ================= Barra de Menus (os grupos dela, embaixo dos módulos da Central de Controle)
fn barra_menus() -> Page {
    let mut p = Page::default();
    // issue #179 (PR #187): a barra pode sair de vez (para usar outra, como a YASB). Como na Ilha Dinâmica, o resto
    // da página só aparece com ela ligada
    let on = setting("barra_desligada", "0") != "1";
    let mut barra = vec![toggle("Barra de Menus", || setting("barra_desligada", "0") != "1", |v| {
        set_setting("barra_desligada", if v { "0" } else { "1" });
        rebuild();
    }, "Desligada, a barra de menus não aparece e as janelas usam o topo da tela.")];
    if !on {
        p.groups.push(g(barra, "Barra de Menus", ""));
        return p;
    }
    p.groups.push(g(vec![
        show_hide("Bateria", "barra_bateria", "1", 0xE83F, C_GREEN),
        estilo_bateria(),
    ], "Bateria", ""));
    let clock = with_icon(popup("Relógio", &["Dia, data e hora", "Só a hora"], || (setting("relogio_curto", "0") == "1") as i32, |i| set_setting("relogio_curto", if i == 1 { "1" } else { "0" })), 0xE787, C_GRAY);
    // issue #43: 24 horas ou 12 horas (AM/PM); Automático segue o formato de hora do Windows
    let formato = with_icon(popup("Formato da hora", &["Automático", "24 horas", "12 horas (AM/PM)"], || match setting("relogio_formato", "auto").as_str() {
        "24" => 1,
        "12" => 2,
        _ => 0,
    }, |i| set_setting("relogio_formato", match i {
        1 => "24",
        2 => "12",
        _ => "auto",
    })), 0xE916, C_GRAY);
    // issues #247 e #264: Celsius ou Fahrenheit (widgets, app Tempo); Automático segue a região do Windows
    let temp = with_icon(popup("Temperatura", &["Automático", "Celsius (°C)", "Fahrenheit (°F)"], || match setting("temperatura", "auto").as_str() {
        "c" => 1,
        "f" => 2,
        _ => 0,
    }, |i| set_setting("temperatura", match i {
        1 => "c",
        2 => "f",
        _ => "auto",
    })), 0xE9CA, C_GRAY);
    let segundos = with_icon(toggle("Mostrar os segundos", is1("relogio_segundos", "0"), flag_set("relogio_segundos"), ""), 0xE916, C_GRAY);
    let todos = with_icon(toggle("Mostrar a barra de menus em todos os monitores", not0("barra_todos_monitores", "1"), flag_set("barra_todos_monitores"), "Desligado, a barra de menus fica só no monitor principal e os outros usam a tela inteira."), 0xE7F4, C_GRAY);
    let priv_ = with_icon(toggle("Mostrar o uso do microfone e da câmera", not0("barra_privacidade", "1"), flag_set("barra_privacidade"), "Uma bolinha laranja (microfone) ou verde (câmera) aparece ao lado da data enquanto um app usa um deles."), 0xE720, C_ORANGE);
    let baixo = with_icon(toggle("Barra de menus embaixo, junto do Dock", is1("barra_embaixo", "0"), flag_set("barra_embaixo"), "Os menus ficam à esquerda do Dock e os ícones e o relógio à direita. Precisa do Dock embaixo, no monitor principal; não vale no tema Leopard."), 0xE90E, C_GRAY);
    let ocultar = with_icon(toggle("Ocultar e mostrar a barra de menus automaticamente", is1("barra_ocultar", "0"), flag_set("barra_ocultar"), "As janelas usam a tela inteira. Leve o ponteiro até o topo da tela para a barra aparecer."), 0xE8A7, C_GRAY);
    // Discord: modo imersivo, a barra some com uma janela maximizada na frente
    let imersivo = with_icon(toggle("Ocultar a barra de menus com uma janela maximizada", is1("barra_ocultar_maximizada", "0"), flag_set("barra_ocultar_maximizada"), "Modo imersivo: a janela maximizada usa a tela inteira. Leve o ponteiro até o topo da tela para a barra aparecer."), 0xE740, C_GRAY);
    let tela_cheia = with_icon(toggle("Mostrar a barra de menus em tela cheia", is1("barra_tela_cheia", "1"), flag_set("barra_tela_cheia"), "Com um app em tela cheia, leve o ponteiro até o topo da tela para a barra aparecer. Nunca em jogos."), 0xE740, C_GRAY);
    // issue #68: a altura da barra (a do tema, menos 3 ou mais 6 pt)
    let altura = with_icon(
        popup(
            "Altura da barra de menus",
            &["Menor", "Padrão", "Maior"],
            || {
                let a = setting("barra_altura", "padrao");
                if a == "menor" {
                    0
                } else if a == "maior" {
                    2
                } else {
                    1
                }
            },
            |i| set_setting("barra_altura", if i == 0 { "menor" } else if i == 2 { "maior" } else { "padrao" }),
        ),
        0xE8A7,
        C_GRAY,
    );
    // issue #150: o logo do Windows no lugar da maçã, no canto da barra
    let logo = with_icon(
        popup("Logo da barra de menus", &["Maçã", "Windows"], || (setting("logo_barra", "apple") == "windows") as i32, |i| set_setting("logo_barra", if i == 1 { "windows" } else { "apple" })),
        0xE80F, // o E782 não existe na Segoe MDL2 Assets do Windows 10 (o ícone saía quebrado)
        C_GRAY,
    );
    // Discord (12951, 05/12/2026): a escuta do nome do assistente (o próprio Nova) não acende a bolinha laranja
    let priv_nova = with_icon(toggle("Não mostrar a escuta do assistente", is1("privacidade_sem_nova", "0"), flag_set("privacidade_sem_nova"), "Enquanto o assistente da Ilha só espera ouvir o nome dele, a bolinha laranja não aparece. Ao ouvir um comando, ela acende, como no Mac."), 0xE720, C_ORANGE);
    // ícones da bandeja: guardados, na setinha » ou todos na barra
    let tray = with_icon(popup("Ícones dos aplicativos", &["Guardados (botão direito na Central de Controle)", "Agrupados no menu »", "Sempre na barra de menus"], || {
        if setting("barra_icones_todos", "0") == "1" {
            2
        } else if setting("barra_seta", "0") == "1" {
            1
        } else {
            0
        }
    }, |i| {
        set_setting("barra_icones_todos", if i == 2 { "1" } else { "0" });
        set_setting("barra_seta", if i == 1 { "1" } else { "0" });
    }), 0xE71D, C_GRAY);
    let mut bar_glass = with_icon(toggle("Barra de menus de vidro (Liquid Glass)", is1("barra_vidro", "0"), flag_set("barra_vidro"), "O vidro do Dock atrás da barra de menus: as letras ficam legíveis em qualquer papel de parede."), 0xE790, C_BLUE);
    bar_glass.enabled = setting("liquid_glass", "0") == "1" && setting("reduzir_transparencia", "0") != "1" && setting("leopard", "0") != "1";
    // PR #358: os ícones mínimos embutidos (por app compatível) e o filtro cinza dos originais
    let tray_style = with_icon(popup("Estilo dos ícones da barra de menus", &["Original", "Minimal"], || if setting("barra_icone_estilo", "minimal") == "original" { 0 } else { 1 }, |i| set_setting("barra_icone_estilo", if i == 0 { "original" } else { "minimal" })), 0xE790, C_GRAY);
    let tray_gray = with_icon(toggle("Filtro em tons de cinza para ícones originais", || setting("barra_icone_cinza", "1") != "0", |v| set_setting("barra_icone_cinza", if v { "1" } else { "0" }), "Aplica um filtro monocromático aos ícones originais na barra de menus. O estilo Minimal usa ícones macOS integrados apenas para aplicativos compatíveis."), 0xE771, C_GRAY);
    // texto e ícones da barra: automático (segue o papel de parede), sempre branco ou sempre preto
    let bar_color = with_icon(popup("Cor do texto da barra de menus", &["Automático", "Branco", "Preto"], || match setting("barra_cor", "auto").as_str() {
        "branco" => 1,
        "preto" => 2,
        _ => 0,
    }, |i| set_setting("barra_cor", match i {
        1 => "branco",
        2 => "preto",
        _ => "auto",
    })), 0xE790, C_GRAY);
    // EN/AR (idioma) em vez de A/SA (país do layout)
    let kb_label = with_icon(popup("Sigla do teclado na barra de menus", &["País (A, BR…)", "Idioma (EN, AR…)"], || (setting("barra_sigla_teclado", "pais") == "idioma") as i32, |i| set_setting("barra_sigla_teclado", if i == 1 { "idioma" } else { "pais" })), 0xE765, C_GRAY);
    // issue #44: uso do sistema na barra (como o Stats e o iStat Menus no Mac)
    let uso = |rotulo: &str, chave: &'static str, icone: u16| with_icon(toggle(rotulo, is1(chave, "0"), flag_set(chave), ""), icone, C_GRAY);
    barra.extend([ocultar, imersivo, tela_cheia, altura, logo, baixo, todos, priv_, priv_nova]);
    p.groups.push(g(barra, "Barra de Menus", ""));
    p.groups.push(g0(vec![clock, formato, segundos, temp]));
    p.groups.push(g(vec![tray, tray_style, tray_gray, bar_color, kb_label, bar_glass], "", "Ícones que os aplicativos põem na área de notificação do Windows."));
    p.groups.push(g(vec![uso("CPU", "barra_cpu", 0xE950), uso("GPU", "barra_gpu", 0xE7F4), uso("Memória", "barra_memoria", 0xE964), uso("Disco", "barra_disco", 0xEDA2), uso("Rede", "barra_rede", 0xE968)], "Uso do Sistema", "Mostra o uso em porcentagem na barra de menus, atualizado a cada segundo. O disco é o tempo em que o disco está ocupado, como no Gerenciador de Tarefas. A rede mostra a velocidade de entrada (↓) e de saída (↑). Clique para abrir o Monitor de Atividade."));
    // o tempo na barra de menus (pedido do Discord; desligado por padrão), com os dados do widget Tempo
    p.groups.push(g(vec![with_icon(toggle("Tempo", is1("barra_clima", "0"), flag_set("barra_clima"), ""), 0xE753, C_BLUE), with_icon(toggle("Ícones coloridos no painel", not0("clima_painel_cor", "1"), flag_set("clima_painel_cor"), ""), 0xE790, C_GRAY)], "Tempo na Barra de Menus", "Mostra o tempo e a temperatura de agora na barra de menus, no local do app Tempo. Clique para abrir o Tempo."));
    // uso do Claude Code e do Codex, lido dos logs deles no PC; desligado por padrão. As outras opções só valem com ele
    let ia_on = setting("barra_ia", "0") == "1";
    let ia_estilo = with_icon(popup("Modo de exibição", &["Texto completo", "Texto em porcentagem", "Texto compacto", "Anel de progresso", "Barra de progresso"], || match setting("barra_ia_estilo", "nomes").as_str() {
        "porcentagens" => 1,
        "texto" => 2,
        "anel" => 3,
        "barra" => 4,
        _ => 0,
    }, |i| set_setting("barra_ia_estilo", match i {
        1 => "porcentagens",
        2 => "texto",
        3 => "anel",
        4 => "barra",
        _ => "nomes",
    })), 0xE8C1, C_GRAY);
    let ia_5h = with_icon(toggle("Mostrar a cota de 5 horas", not0("barra_ia_5h", "1"), flag_set("barra_ia_5h"), ""), 0xE916, C_GRAY);
    let ia_semana = with_icon(toggle("Mostrar a cota semanal", not0("barra_ia_semana", "1"), flag_set("barra_ia_semana"), ""), 0xE787, C_GRAY);
    let mut ia_rows = vec![with_icon(toggle("Uso de IA", is1("barra_ia", "0"), flag_set_rb("barra_ia"), ""), 0xE945, C_PURPLE), ia_estilo, ia_5h, ia_semana];
    for r in ia_rows.iter_mut().skip(1) {
        r.enabled = ia_on;
    }
    p.groups.push(g(ia_rows, "Uso de IA na Barra de Menus", "Mostra quanto o Claude Code, o Codex e o Antigravity estão gastando: tokens por segundo, as últimas 24 horas, as sessões e os limites. Lido só dos arquivos deles neste PC; nada é enviado pela rede. O Codex informa os próprios limites; Claude Code e Antigravity não, então aparecem só com os tokens."));
    p
}

// ================= Ilha Dinâmica (issue #8: página própria)
pub fn ilha_dinamica() -> Page {
    let mut p = Page::default();
    let mut ilha = vec![toggle("Ilha Dinâmica", is1("ilha", "0"), flag_set_rb("ilha"), "Mostra no topo da tela a música tocando, timers, notificações, downloads, o volume e uma estante de arquivos. Passe o ponteiro sobre ela para abrir.")];
    let on = setting("ilha", "0") == "1";
    if on {
        // estilo: notch (entalhe grudado no topo), ilha (pílula sempre na barra) ou só quando acontece algo
        ilha.push(popup("Estilo", &["Notch", "Ilha", "Só quando houver algo"], || match setting("ilha_estilo", "notch").as_str() {
            "ilha" => 1,
            "notificacao" => 2,
            _ => 0,
        }, |i| set_setting("ilha_estilo", match i {
            1 => "ilha",
            2 => "notificacao",
            _ => "notch",
        })));
        // o tamanho da ilha aberta (normal, compacto com visualizador integrado, médio com painel compacto, ou grande)
        ilha.push(popup("Tamanho ao abrir", &["Normal", "Compacto (visualizador)", "Médio (painel compacto)", "Grande (painel com barra lateral)"], || match setting("ilha_tamanho", "normal").as_str() {
            "compacto" => 1,
            "medio" => 2,
            "grande" => 3,
            _ => 0,
        }, |i| {
            set_setting("ilha_tamanho", match i { 1 => "compacto", 2 => "medio", 3 => "grande", _ => "normal" })
        }));
        ilha.push(toggle("Abrir ao passar o ponteiro", is1("ilha_passar", "1"), flag_set_rb("ilha_passar"), ""));
        // Discord (Grizzly, 04/12/2026): a ilha ficava escondida atrás da barra do monitor; desce a ilha (0 = no topo)
        ilha.push(slider("Distância do topo", 0.0, 120.0, || num("ilha_desvio_y", "0"), |v| set_setting("ilha_desvio_y", &format!("{}", v.round() as i32)), "No topo", "Mais abaixo"));
        // Discord (3mk, 05/12/2026): o tamanho da ilha (100 % = o de sempre), um fio claro em volta e em qual monitor
        ilha.push(slider("Tamanho da ilha", 70.0, 150.0, || num("ilha_escala", "100"), |v| set_setting("ilha_escala", &format!("{}", (v / 5.0).round() as i32 * 5)), "Menor", "Maior"));
        ilha.push(toggle("Contorno claro", is1("ilha_contorno", "0"), flag_set_rb("ilha_contorno"), "Um fio branco fino em volta da ilha, para ela não sumir em papéis de parede escuros."));
        ilha.push(popup("Monitor", &["Principal", "Todos (segue o ponteiro)"], || if setting("ilha_monitor", "principal") == "todos" { 1 } else { 0 }, |i| {
            set_setting("ilha_monitor", if i == 1 { "todos" } else { "principal" })
        }));
        // Discord (Hades, 04/12/2026): no estilo "Só quando houver algo" com a barra de menus oculta, aparece com a barra
        if setting("ilha_estilo", "notch") == "notificacao" {
            ilha.push(toggle("Mostrar com a barra de menus oculta", is1("ilha_no_topo", "0"), flag_set_rb("ilha_no_topo"), "Com a barra de menus oculta (em Central de Controle), leve o ponteiro ao topo da tela: a ilha aparece junto com a barra, e some quando ela some."));
        }
        // issue #468: o fundo de vidro (já existia no Nova em C++)
        ilha.push(toggle("Fundo de vidro", is1("ilha_vidro", "0"), flag_set_rb("ilha_vidro"), "O fundo da ilha fica translúcido, com o desfoque do que está atrás, em vez de preto."));
        ilha.push(toggle("Mostrar notificações na ilha", is1("ilha_notificacoes", "1"), flag_set_rb("ilha_notificacoes"), ""));
        ilha.push(toggle("Sons da Ilha", is1("ilha_sons", "1"), flag_set_rb("ilha_sons"), "Um tique ao girar as rodas do timer, um som quando o assistente responde e nas notificações da ilha."));
        ilha.push(toggle("Mostrar o volume na ilha", is1("ilha_volume", "1"), flag_set_rb("ilha_volume"), ""));
        // a capa pela internet (01/12/2026: o Spotify às vezes não manda a capa para o Windows)
        ilha.push(toggle("Buscar a capa na internet", is1("ilha_capa_busca", "1"), flag_set_rb("ilha_capa_busca"), "Quando o app não manda a capa da música, a ilha procura pelo nome da faixa e do artista na busca do iTunes."));
        ilha.push(toggle("Avisar “Copiado” ao copiar", is1("ilha_copiado", "1"), flag_set_rb("ilha_copiado"), "Um aviso rápido na ilha quando você copia um texto, uma imagem ou arquivos."));
        // o Claude Code trabalhando e o uso dele (tokens e custo estimado), lidos só dos arquivos locais do Claude Code
        ilha.push(toggle("Mostrar o Claude na ilha", is1("ilha_claude", "0"), flag_set_rb("ilha_claude"), "Enquanto o Claude Code (no terminal ou no app Claude) trabalha, a ilha mostra a estrela do Claude girando. Aberta, a aba Claude mostra os tokens da sessão, da janela de 5 horas e do dia, com o custo estimado pelo preço da API. Só lê os arquivos do Claude Code neste PC; nada sai daqui."));
        ilha.push(toggle("Mascote na ilha", is1("ilha_mascote", "0"), flag_set_rb("ilha_mascote"), "Um bichinho que mora na ilha: pisca e olha em volta quando ela está parada e, com o assistente de voz, ouve, pensa e fala junto com a resposta."));
        ilha.push(toggle("Integrar com iSla (Live Activities)", is1("ilha_isla_ponte", "0"), flag_set_rb("ilha_isla_ponte"), "Envia timers, downloads e notificações da ilha para o iSla via IPC local (127.0.0.1:47821, protocolo aberto MIT). Desligado por padrão."));
        if setting("ilha_isla_ponte", "0") == "1" {
            ilha.push(toggle("Ceder o topo quando o iSla estiver ativo", is1("ilha_isla_ceder", "0"), flag_set_rb("ilha_isla_ceder"), "Oculta a Ilha Dinâmica do Nova automaticamente enquanto o iSla estiver respondendo, evitando sobreposição."));
        }
    }
    // issue #40: com a ilha desligada (ou "Só quando houver algo"), aparece na Estante ao arrastar um arquivo até o topo
    if !on || setting("ilha_estilo", "notch") == "notificacao" {
        ilha.push(toggle("Mostrar ao arrastar arquivos", is1("ilha_arrastar", "1"), flag_set_rb("ilha_arrastar"), "Arraste um arquivo até o topo da tela e a ilha aparece aberta na Estante, mesmo quando ela não fica à mostra."));
    }
    p.groups.push(g(ilha, "Ilha Dinâmica", ""));
    // a aparência do mascote (também em Personalizar, no painel da ilha): as mudanças aparecem na hora no topo da tela
    if setting("ilha_mascote", "0") == "1" && (on || setting("ilha_ia", "0") == "1") {
        const TIPOS: [&str; 10] = ["feijao", "jarvis", "gato", "cachorro", "coelho", "panda", "raposa", "crocodilo", "peixe", "sapo"];
        const CORES: [&str; 9] = ["destaque", "azul", "verde", "rosa", "laranja", "roxo", "amarelo", "branco", "grafite"];
        const OLHOS: [&str; 5] = ["redondos", "ovais", "pixel", "grandes", "tracinho"];
        const ACESS: [&str; 13] = ["broto", "nenhum", "festa", "coroa", "fones", "laco", "gorro", "bone", "oculos", "aureola", "chifrinhos", "flor", "natal"];
        fn escolha(chave: &'static str, v: &'static [&'static str], titulo: &str, nomes: &[&str]) -> Row {
            popup(titulo, nomes, move || {
                let x = setting(chave, v[0]);
                v.iter().position(|y| *y == x).unwrap_or(0) as i32
            }, move |i| set_setting(chave, v[(i.max(0) as usize).min(v.len() - 1)]))
        }
        let m = vec![
            escolha("ilha_mascote_tipo", &TIPOS, "Personagem", &["Feijãozinho", "Robô (Jarvis)", "Gato", "Cachorro", "Coelho", "Panda", "Raposa", "Crocodilo", "Peixe", "Sapo"]),
            escolha("ilha_mascote_cor", &CORES, "Cor", &["Natural (ou a de destaque)", "Azul", "Verde", "Rosa", "Laranja", "Roxo", "Amarelo", "Branco", "Grafite"]),
            escolha("ilha_mascote_olhos", &OLHOS, "Olhos", &["Redondos", "Ovais", "Pixel", "Grandões", "Tracinho"]),
            escolha("ilha_mascote_acessorio", &ACESS, "Acessório", &["Broto", "Nenhum", "Chapéu de festa", "Coroa", "Fones", "Laço", "Gorro", "Boné", "Óculos", "Auréola", "Chifrinhos", "Florzinha", "Gorro de Natal"]),
            note("Com a ilha no tamanho Grande, o painel tem a seção Personalizar: o mascote grande com as expressões (rindo, carinho, surpreso, bravo, dormindo...) e as mesmas escolhas."),
        ];
        p.groups.push(g(m, "Mascote", ""));
    }
    // a IA da Ilha (shell/src/ilha.rs, pedido de 01/12/2026): Win+J, ouve, responde em voz alta e faz ações simples.
    // Funciona mesmo com a ilha desligada (aparece só enquanto conversa). O serviço de IA é o da Siri.
    {
        // 27/12/2026: as opções do assistente foram para a página própria "Siri 与 Jarvis"; aqui fica só o interruptor.
        let ia = vec![toggle("Assistente de voz", is1("ilha_ia", "0"), flag_set_rb("ilha_ia"), "打开或关闭语音助手（Jarvis 与 Siri）。大脑服务、模型、语音、语音识别、Agent 与后台任务等所有其他选项都在「系统设置 > Siri 与 Jarvis」。")];
        p.groups.push(g(ia, "Assistente de voz", ""));
    }
    if on {
        p.groups.push(g0(vec![note("Na ilha também ficam a bolinha laranja (microfone) ou verde (câmera) em uso, o timer (aba Timer: pausar, parar, ±1 minuto) e o histórico do que você copiou (aba Transferência).")]));
    }
    p
}
#[allow(unused)]
fn _uso(_: &ID2D1RenderTarget, _: Rc<()>) {}

/// as vozes de fala do Windows ("Nome (pt-BR)"), para a voz da IA da Ilha; lidas uma vez, numa thread MTA
fn vozes_do_windows() -> Vec<String> {
    static V: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        std::thread::spawn(|| {
            unsafe {
                let _ = comum::windows::Win32::System::Com::CoInitializeEx(None, comum::windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let mut v = Vec::new();
            if let Ok(l) = comum::windows::Media::SpeechSynthesis::SpeechSynthesizer::AllVoices() {
                for x in l {
                    if let (Ok(n), Ok(g)) = (x.DisplayName(), x.Language()) {
                        v.push(format!("{n} ({g})"));
                    }
                }
            }
            v
        })
        .join()
        .unwrap_or_default()
    })
    .clone()
}

// ---- a voz local (Piper, pedido de 01/12/2026: "essa voz está muito feia, tem algum TTS para instalar localmente?"):
// o motor de voz neural Piper (MIT) e um modelo de voz, baixados só quando a pessoa pede (curl.exe e tar.exe do Windows),
// para %LOCALAPPDATA%\Nova\voz-local (piper\piper.exe e vozes\<voz>.onnx). O Shell (voz.rs) toca o áudio do piper.exe.
/// (id, nome, caminho no Hugging Face, MB)
const VOZES_LOCAIS: [(&str, &str, &str, u32); 8] = [
    ("zh_CN-huayan-medium", "Huayan 华燕 (中文普通话，女声)", "zh/zh_CN/huayan/medium/", 63),
    ("en_US-amy-medium", "Amy (English US, female)", "en/en_US/amy/medium/", 63),
    ("pt_BR-faber-medium", "Faber (português, masculina)", "pt/pt_BR/faber/medium/", 63),
    ("pt_BR-cadu-medium", "Cadu (português, masculina)", "pt/pt_BR/cadu/medium/", 63),
    ("pt_BR-jeff-medium", "Jeff (português, masculina)", "pt/pt_BR/jeff/medium/", 63),
    ("en_US-lessac-high", "Lessac (inglês, feminina)", "en/en_US/lessac/high/", 114),
    ("en_US-ryan-high", "Ryan (inglês, masculina)", "en/en_US/ryan/high/", 121),
    ("es_MX-claude-high", "Claude (espanhol, masculina)", "es/es_MX/claude/high/", 63),
];
/// 1 = baixando; 2 = falhou
static BAIXANDO: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
fn pasta_voz_local() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("voz-local")
}
fn voz_local_instalada(id: &str) -> bool {
    let d = pasta_voz_local();
    d.join("piper").join("piper.exe").exists() && d.join("vozes").join(format!("{id}.onnx")).exists() && d.join("vozes").join(format!("{id}.onnx.json")).exists()
}
/// roda sem janela e espera; true = saiu com 0
fn roda_escondido(exe: &str, args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    std::process::Command::new(format!("{sys}\\System32\\{exe}")).args(args).creation_flags(0x0800_0000).status().map(|s| s.success()).unwrap_or(false)
}
fn baixa_voz_local(id: &str) {
    let Some(vz) = VOZES_LOCAIS.iter().find(|x| x.0 == id) else { return };
    if BAIXANDO.swap(1, std::sync::atomic::Ordering::SeqCst) == 1 {
        return;
    }
    let (id, base) = (id.to_string(), format!("https://huggingface.co/rhasspy/piper-voices/resolve/main/{}{}", vz.2, id));
    std::thread::spawn(move || {
        let d = pasta_voz_local();
        let _ = std::fs::create_dir_all(d.join("vozes"));
        let mut ok = true;
        if !d.join("piper").join("piper.exe").exists() {
            // o zip traz a pasta piper\ (piper.exe, espeak-ng-data)
            let zip = d.join("piper.zip");
            let z = zip.to_string_lossy().to_string();
            ok = roda_escondido("curl.exe", &["-L", "-f", "-s", "-o", &z, "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip"])
                && roda_escondido("tar.exe", &["-xf", &z, "-C", &d.to_string_lossy()]);
            let _ = std::fs::remove_file(&zip);
        }
        for ext in [".onnx.json", ".onnx"] {
            if !ok {
                break;
            }
            let dest = d.join("vozes").join(format!("{id}{ext}"));
            let tmp = d.join("vozes").join(format!("{id}{ext}.baixando"));
            ok = roda_escondido("curl.exe", &["-L", "-f", "-s", "-o", &tmp.to_string_lossy(), &format!("{base}{ext}")]) && std::fs::rename(&tmp, &dest).is_ok();
            if !ok {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        ok = ok && voz_local_instalada(&id);
        BAIXANDO.store(if ok { 0 } else { 2 }, std::sync::atomic::Ordering::SeqCst);
        crate::rebuild();
    });
}

// ---- Fish Audio e ElevenLabs (02/12/2026): a chave colada (cifrada, 102 e 103), a voz (as da conta, buscadas ao colar
// a chave, ou um ID colado) e, no ElevenLabs, o modelo. O Shell (voz_fish_eleven.rs) fala com elas
fn voz_api_ajustes(ia: &mut Vec<Row>, fish: bool) {
    let (idx, ch_vozes, ch_voz) = if fish { (102usize, "ilha_ia_fish_vozes", "ilha_ia_voz_fish") } else { (103usize, "ilha_ia_eleven_vozes", "ilha_ia_voz_eleven") };
    let k = comum::siri::le_chave(idx);
    let rot = if k.is_empty() { "还没有 Key".to_string() } else { comum::siri::chave_mascarada(&k) };
    ia.push(button(if fish { "Fish Audio Key" } else { "ElevenLabs Key" }, "粘贴 Key", move || {
        let t = texto_copiado();
        if !t.is_empty() && t.len() < 200 && !t.contains(char::is_whitespace) {
            comum::siri::grava_chave(idx, t.trim());
            busca_vozes_api(fish);
        }
        rebuild();
    }, &rot));
    // (02/12/2026: antes buscava de novo a cada vez que a página era montada, e a busca refazia a página: com a lista
    // vazia virava um laço que deixava tudo lento) uma busca por abertura dos Ajustes; colar a chave busca de novo
    static BUSCOU: [std::sync::atomic::AtomicBool; 2] = [std::sync::atomic::AtomicBool::new(false), std::sync::atomic::AtomicBool::new(false)];
    if !k.is_empty() && setting(ch_vozes, "").is_empty() && !BUSCOU[fish as usize].swap(true, std::sync::atomic::Ordering::SeqCst) {
        busca_vozes_api(fish);
    }
    drop(k);
    // a voz: a padrão (Fish), as da conta e a colada
    let lista: Vec<(String, String)> = setting(ch_vozes, "").split(';').filter_map(|x| x.split_once('|')).map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let mut ids: Vec<String> = Vec::new();
    let mut nomes: Vec<String> = Vec::new();
    if fish {
        ids.push(String::new());
        nomes.push("Fish Audio 默认音色".to_string());
    }
    for (id, nome) in &lista {
        ids.push(id.clone());
        nomes.push(nome.clone());
    }
    let atual = setting(ch_voz, "");
    if !atual.is_empty() && !ids.contains(&atual) {
        ids.push(atual.clone());
        nomes.push(format!("已粘贴的 ID：{}", atual.chars().take(10).collect::<String>()));
    }
    if !nomes.is_empty() {
        let ids2 = ids.clone();
        let ids3 = ids.clone();
        ia.push(popup_v(if fish { "Fish Audio 音色" } else { "ElevenLabs 音色" }, nomes, move || {
            let a = setting(ch_voz, "");
            ids2.iter().position(|x| *x == a).unwrap_or(0) as i32
        }, move |i| set_setting(ch_voz, &ids3[(i.max(0) as usize).min(ids3.len() - 1)])));
    }
    ia.push(button("其他音色", "粘贴音色 ID", move || {
        // o ID sozinho ou o endereço da página da voz (o ID é o último pedaço alfanumérico longo)
        let t = texto_copiado();
        let id = t.trim().split(|c: char| !c.is_ascii_alphanumeric()).filter(|p| p.len() >= 16).last().unwrap_or("").to_string();
        if !id.is_empty() {
            set_setting(ch_voz, &id);
        }
        rebuild();
    }, "粘贴音色 ID"));
    if !fish {
        const MODELOS: [(&str, &str); 3] = [("eleven_flash_v2_5", "Flash v2.5（更快）"), ("eleven_multilingual_v2", "Multilingual v2（更自然）"), ("eleven_v3", "v3（更有表现力）")];
        ia.push(popup_v("ElevenLabs 模型", MODELOS.iter().map(|m| m.1.to_string()).collect(), || {
            let v = setting("ilha_ia_eleven_modelo", MODELOS[0].0);
            MODELOS.iter().position(|m| m.0 == v).unwrap_or(0) as i32
        }, |i| set_setting("ilha_ia_eleven_modelo", MODELOS[(i.max(0) as usize).min(2)].0)));
    }
    ia.push(note(if fish {
        "在 fish.audio/app/api-keys 创建 Key 并点击「粘贴 Key」（加密保存在本机）。要使用音色库里的音色：在 fish.audio 打开该音色，复制页面地址，再点「粘贴音色 ID」。Fish Audio API 按用量计费。"
    } else {
        "在 elevenlabs.io（Developers > API Keys）创建 Key 并点击「粘贴 Key」（加密保存在本机）；账号里的音色会出现在列表中。免费套餐每月 1 万字符。要使用其他音色，复制其 ID 后点「粘贴音色 ID」。"
    }));
}
/// busca as vozes da conta (ElevenLabs: /v2/voices; Fish: os modelos da própria conta) e guarda "id|nome;..."
fn busca_vozes_api(fish: bool) {
    std::thread::spawn(move || {
        let idx = if fish { 102 } else { 103 };
        let chave = comum::siri::le_chave(idx);
        if chave.is_empty() {
            return;
        }
        // o cabeçalho com a chave vai num arquivo (não na linha de comando)
        let cab = std::env::temp_dir().join(format!("nova-cab-{}.txt", std::process::id()));
        let linha = if fish { format!("Authorization: Bearer {chave}") } else { format!("xi-api-key: {chave}") };
        drop(chave);
        if std::fs::write(&cab, linha).is_err() {
            return;
        }
        let url = if fish { "https://api.fish.audio/model?self=true&page_size=50" } else { "https://api.elevenlabs.io/v2/voices?page_size=100" };
        let saida = {
            use std::os::windows::process::CommandExt;
            let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
            std::process::Command::new(format!("{sys}\\System32\\curl.exe")).args(["-s", "-f", "--max-time", "15", "-H", &format!("@{}", cab.display()), url]).creation_flags(0x0800_0000).output()
        };
        let _ = std::fs::remove_file(&cab);
        let Ok(o) = saida else { return };
        let j = String::from_utf8_lossy(&o.stdout).to_string();
        let (k_id, k_nome) = if fish { ("\"_id\":\"", "\"title\":\"") } else { ("\"voice_id\":\"", "\"name\":\"") };
        let mut v: Vec<String> = Vec::new();
        let mut resto = j.as_str();
        while let Some(a) = resto.find(k_id) {
            resto = &resto[a + k_id.len()..];
            let id: String = resto.chars().take_while(|c| *c != '"').collect();
            // no Fish, o "_id" do autor também aparece: o do modelo vem seguido de "type":"tts"
            if fish && !resto[id.len()..].starts_with("\",\"type\":\"tts\"") {
                continue;
            }
            let nome = resto.find(k_nome).map(|b| resto[b + k_nome.len()..].chars().take_while(|c| *c != '"').collect::<String>()).unwrap_or_default();
            let nome: String = nome.replace(['|', ';'], " ").chars().take(40).collect();
            if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()) && !v.iter().any(|x| x.starts_with(&id)) {
                v.push(format!("{id}|{}", if nome.is_empty() { id.clone() } else { nome }));
            }
        }
        let ch = if fish { "ilha_ia_fish_vozes" } else { "ilha_ia_eleven_vozes" };
        let val = v.join(";");
        // só grava e remonta a página quando a lista mudou
        crate::na_interface(Box::new(move || {
            if setting(ch, "") != val {
                set_setting(ch, &val);
                rebuild();
            }
        }));
    });
}

/// o bloco completo do assistente de voz (Jarvis): usado so na pagina propria "Siri 涓?Jarvis"
pub fn assistente_voz_rows() -> Vec<Row> {
        let mut ia = vec![toggle("启用语音助手（总开关，与灵动岛同步）", is1("ilha_ia", "0"), flag_set_rb("ilha_ia"), "打开或关闭语音助手 Jarvis 与 Siri。按 Win+J 或点击麦克风说话：会聆听、语音回答，并打开应用/网站、搜索、控制音乐、音量与计时器。实时全双工开关打开时，语音与打字都走上方的实时模型；关闭时语音输入用下方单独配置的识别。")];
        if setting("ilha_ia", "0") == "1" {
            // 实时全双工开启时，语音输出与语音识别都由实时模型接管：非实时专用的子选项折叠隐藏
            let vivo = setting("ilha_live", "0") == "1";
            if !vivo {
            ia.push(toggle("朗读回复", is1("ilha_ia_voz", "1"), flag_set_rb("ilha_ia_voz"), "关闭实时全双工开关时，Jarvis 的语音输出使用这里的语音引擎、音色、语速与音调。"));
            if setting("ilha_ia_voz", "1") == "1" {
                // 语音引擎：Windows 本地、Edge Neural（免费）、Gemini/OpenAI/Azure/Fish/ElevenLabs 云端、Piper 本地
                const MOTORES: [&str; 9] = ["windows", "edge", "qwen", "gemini", "openai", "piper", "azure", "fish", "eleven"];
                ia.push(popup("语音引擎", &["Windows 本地语音（免费）", "Edge Neural（自然，免费）", "Qwen3 TTS（阿里云百炼，自然中文）", "Gemini（真人感）", "OpenAI（真人感）", "Piper 本地自然语音（免费）", "Azure 微软神经语音", "Fish Audio（真人感）", "ElevenLabs（真人感）"], || {
                    let v = setting("ilha_ia_motor", "windows");
                    MOTORES.iter().position(|x| *x == v).unwrap_or(0) as i32
                }, |i| {
                    set_setting("ilha_ia_motor", MOTORES[(i.max(0) as usize).min(MOTORES.len() - 1)]);
                    rebuild();
                }));
                let motor = setting("ilha_ia_motor", "windows");
                if motor == "qwen" {
                    const VOZES_QWEN: [(&str, &str); 8] = [
                        ("Cherry", "Cherry · 温柔自然女声（推荐）"),
                        ("Serena", "Serena · 亲和女声"),
                        ("Ethan", "Ethan · 阳光男声"),
                        ("Chelsie", "Chelsie · 甜美女声"),
                        ("Tina", "Tina · 清晰女声"),
                        ("Dylan", "Dylan · 北京男声"),
                        ("Jada", "Jada · 活力女声"),
                        ("Sunny", "Sunny · 四川女声"),
                    ];
                    ia.push(popup_v("Qwen TTS 音色", VOZES_QWEN.iter().map(|v| v.1.to_string()).collect(), move || {
                        let n = setting("ilha_ia_voz_qwen", "Cherry");
                        VOZES_QWEN.iter().position(|v| v.0 == n).unwrap_or(0) as i32
                    }, |i| set_setting("ilha_ia_voz_qwen", VOZES_QWEN[(i.max(0) as usize).min(VOZES_QWEN.len() - 1)].0)));
                    let tem = !comum::siri::le_chave_live_de("qwen").trim().is_empty();
                    ia.push(note(if tem {
                        "Qwen3 TTS：使用上方「实时全双工会话」里填写的 Qwen（DashScope）Key 与百炼业务空间 ID，国内直连、延迟低、中文自然。按输入字符数计费（很便宜）。"
                    } else {
                        "Qwen3 TTS 还没有 Key：请到上方「实时全双工会话」选择 Qwen-Omni-Realtime 并粘贴百炼 API Key（填好业务空间 ID 后效果最佳）。没有 Key 时会自动退回 Windows 本地语音。"
                    }));
                } else if motor == "edge" {
                    // as vozes neurais do Edge Read Aloud (grátis, sem chave; precisa de internet)
                    const VOZES_EDGE: [(&str, &str); 10] = [
                        ("zh-CN-YunxiNeural", "云希 · 中文男声，自然（推荐 Jarvis）"),
                        ("zh-CN-YunyangNeural", "云扬 · 中文男声，沉稳"),
                        ("zh-CN-YunjianNeural", "云健 · 中文男声，有力"),
                        ("zh-CN-XiaoxiaoNeural", "晓晓 · 中文女声，自然"),
                        ("zh-CN-XiaoyiNeural", "晓伊 · 中文女声，活泼"),
                        ("en-GB-OliverNeural", "Oliver · English (British male)"),
                        ("en-GB-HollieNeural", "Hollie · English (British female)"),
                        ("en-US-GuyNeural", "Guy · English (US male)"),
                        ("ja-JP-KeitaNeural", "圭太 · 日本語 男性"),
                        ("pt-BR-AntonioNeural", "Antonio · Português (Brasil)"),
                    ];
                    ia.push(popup_v("Edge Neural 音色", VOZES_EDGE.iter().map(|v| v.1.to_string()).collect(), || {
                        let n = setting("ilha_ia_voz_edge", "zh-CN-YunxiNeural");
                        VOZES_EDGE.iter().position(|v| v.0 == n).unwrap_or(0) as i32
                    }, |i| set_setting("ilha_ia_voz_edge", VOZES_EDGE[(i.max(0) as usize).min(VOZES_EDGE.len() - 1)].0)));
                    ia.push(note("微软 Edge 神经网络语音：免费、无需 Key，但需要联网。连接失败时会自动改用 Windows 本地语音。"));
                } else if motor == "azure" {
                    // 01/12/2026: as vozes neurais da Microsoft pela API oficial (Azure Speech); o plano F0 é grátis
                    const VOZES_AZ: [(&str, &str); 8] = [
                        ("pt-BR-FranciscaNeural", "Francisca (português)"),
                        ("pt-BR-AntonioNeural", "Antonio (português)"),
                        ("pt-BR-ThalitaMultilingualNeural", "Thalita (português, multilíngue)"),
                        ("pt-BR-MacerioMultilingualNeural", "Macerio (português, multilíngue)"),
                        ("en-US-AvaMultilingualNeural", "Ava (inglês, multilíngue)"),
                        ("en-US-AndrewMultilingualNeural", "Andrew (inglês, multilíngue)"),
                        ("es-ES-ElviraNeural", "Elvira (espanhol)"),
                        ("fr-FR-DeniseNeural", "Denise (francês)"),
                    ];
                    ia.push(popup_v("Azure 音色", VOZES_AZ.iter().map(|v| tr(v.1)).collect(), || {
                        let n = setting("ilha_ia_voz_azure", VOZES_AZ[0].0);
                        VOZES_AZ.iter().position(|v| v.0 == n).unwrap_or(0) as i32
                    }, |i| set_setting("ilha_ia_voz_azure", VOZES_AZ[(i.max(0) as usize).min(VOZES_AZ.len() - 1)].0)));
                    const REGIOES: [&str; 10] = ["eastus", "eastus2", "westus2", "centralus", "southcentralus", "brazilsouth", "westeurope", "northeurope", "uksouth", "southeastasia"];
                    ia.push(popup("Azure 资源区域", &REGIOES, || {
                        let r = setting("ilha_ia_azure_regiao", "eastus");
                        REGIOES.iter().position(|x| *x == r).unwrap_or(0) as i32
                    }, |i| set_setting("ilha_ia_azure_regiao", REGIOES[(i.max(0) as usize).min(REGIOES.len() - 1)])));
                    let k = comum::siri::le_chave(100);
                    let rot = if k.is_empty() { tr("Nenhuma chave") } else { comum::siri::chave_mascarada(&k) };
                    ia.push(button("Azure Key", "粘贴 Key", || {
                        let t = texto_copiado();
                        if !t.is_empty() && t.len() < 200 && !t.contains(char::is_whitespace) {
                            comum::siri::grava_chave(100, &t);
                        }
                        rebuild();
                    }, &rot));
                    ia.push(note("在 portal.azure.com 免费创建「语音服务 (Speech)」资源，F0 套餐每月 50 万字符免费。复制密钥 1 并在此选择相同区域，然后点击「粘贴 Key」；Key 会加密保存在本机。"));
                } else if motor == "fish" || motor == "eleven" {
                    voz_api_ajustes(&mut ia, motor == "fish");
                } else if motor == "piper" {
                    // 02/12/2026: as vozes do Piper agora se escolhem na própria Ilha (página Vozes do painel): o catálogo
                    // inteiro, com amostra, download conferido e remoção. Aqui fica só a voz em uso e o caminho
                    let loc = comum::idioma::locale().to_lowercase();
                    let padrao = if loc.starts_with("zh") { "zh_CN-huayan-medium" } else if loc.starts_with("pt") { "pt_BR-faber-medium" } else { "en_US-amy-medium" };
                    let id = setting("ilha_ia_voz_piper", padrao);
                    ia.push(note(&format!("当前使用的音色：{id}")));
                    ia.push(note("piper 的 190 多种音色可在灵动岛面板的「语音库」中试听、下载与切换；全部在本机运行，无需联网、免费。"));
                } else if motor == "gemini" || motor == "openai" {
                    let gem = motor == "gemini";
                    // as vozes prontas de cada serviço (a primeira é a padrão)
                    let vozes: Vec<String> = if gem {
                        ["Kore", "Aoede", "Leda", "Zephyr", "Sulafat", "Puck", "Charon", "Fenrir", "Orus", "Enceladus"].iter().map(|s| s.to_string()).collect()
                    } else {
                        ["marin", "cedar", "coral", "sage", "shimmer", "alloy", "ash", "ballad", "echo", "verse", "nova", "onyx", "fable"].iter().map(|s| s.to_string()).collect()
                    };
                    let chave_aj: &'static str = if gem { "ilha_ia_voz_gemini" } else { "ilha_ia_voz_openai" };
                    let (v1, v2) = (vozes.clone(), vozes.clone());
                    ia.push(popup_v(
                        if gem { "Gemini 音色" } else { "OpenAI 音色" },
                        vozes,
                        move || {
                            let n = setting(chave_aj, "");
                            v1.iter().position(|v| *v == n).unwrap_or(0) as i32
                        },
                        move |i| set_setting(chave_aj, &v2[(i.max(0) as usize).min(v2.len() - 1)]),
                    ));
                    let tem_chave = !comum::siri::le_chave(if gem { 1 } else { 3 }).is_empty();
                    ia.push(note(match (gem, tem_chave) {
                        (true, false) => "还缺 Google Gemini 的 Key：请到上方「AI 服务商」选择 Gemini 并粘贴 Key。没有 Key 时会退回 Windows 本地语音。",
                        (false, false) => "还缺 OpenAI 的 Key：请到上方「AI 服务商」选择 OpenAI 并粘贴 Key。没有 Key 时会退回 Windows 本地语音。",
                        (true, true) => "语音由 Gemini 使用你的 Key 生成。AI Studio 免费套餐有每日请求上限，超出后会退回 Windows 本地语音；第一句会边生成边播放。",
                        (false, true) => "语音由 OpenAI（gpt-4o-mini-tts）使用你的 Key 生成，按用量计费（每次回答几分钱）；第一句会边生成边播放。",
                    }));
                } else {
                    let vozes = vozes_do_windows();
                    let mut opts = vec![tr("Automática")];
                    opts.extend(vozes.iter().cloned());
                    let nome_de = |v: &str| -> String { v.rsplit_once(" (").map(|(a, _)| a.to_string()).unwrap_or_else(|| v.to_string()) };
                    let (v1, v2) = (vozes.clone(), vozes);
                    ia.push(popup_v(
                        "Windows 本地音色",
                        opts,
                        move || {
                            let n = setting("ilha_ia_voz_nome", "");
                            v1.iter().position(|v| nome_de(v) == n).map(|i| i as i32 + 1).unwrap_or(0)
                        },
                        move |i| set_setting("ilha_ia_voz_nome", &if i <= 0 || i as usize > v2.len() { String::new() } else { nome_de(&v2[i as usize - 1]) }),
                    ));
                }
                // ajustes finos de voz (24/12/2026): velocidade e tom para todas as vozes (Edge SSML, Windows SAPI e
                // o ritmo das vozes em nuvem), e o modo expressivo que usa a pontuação para dar ênfase e pausas
                const VELS: [(&str, &str); 7] = [("-20", "更慢（-20%）"), ("-10", "稍慢（-10%）"), ("0", "正常"), ("10", "稍快（+10%）"), ("20", "较快（+20%）"), ("30", "很快（+30%）"), ("40", "最快（+40%）")];
                ia.push(popup("语速", &VELS.iter().map(|x| x.1).collect::<Vec<_>>(), || {
                    let v = setting("ilha_ia_voz_velocidade", "0");
                    VELS.iter().position(|x| x.0 == v).unwrap_or(2) as i32
                }, |i| set_setting("ilha_ia_voz_velocidade", VELS[(i.max(0) as usize).min(VELS.len() - 1)].0)));
                const TONS: [(&str, &str); 5] = [("-6", "更低沉（-6 Hz）"), ("-3", "低沉（-3 Hz）"), ("0", "正常"), ("3", "明亮（+3 Hz）"), ("6", "高亢（+6 Hz）")];
                ia.push(popup("音调", &TONS.iter().map(|x| x.1).collect::<Vec<_>>(), || {
                    let v = setting("ilha_ia_voz_tom", "0");
                    TONS.iter().position(|x| x.0 == v).unwrap_or(2) as i32
                }, |i| set_setting("ilha_ia_voz_tom", TONS[(i.max(0) as usize).min(TONS.len() - 1)].0)));
                ia.push(toggle("表现力语调", || setting("ilha_ia_voz_expressivo", "1") != "0", flag_set_rb("ilha_ia_voz_expressivo"), "根据标点与句式变化语气：逗号、句号处停顿，感叹句与疑问句加强语气；云端语音模型还会使用更自然温暖的风格。建议开启。"));
            }
            } else {
                ia.push(note("实时全双工会话已开启：Jarvis 的语音输出由实时模型直接生成并播放，音色在「实时全双工会话」分组里设置；关闭实时总开关后，这里会重新显示「朗读回复」、语音引擎、音色、语速与音调等非实时选项。"));
            }
            // o nome é livre (pedido de 01/12/2026): é o que aparece na ilha, o que ela escuta e como a IA se apresenta
            let nome_ia = setting("ilha_ia_nome", "Hey Siri");
            let n2 = nome_ia.clone();
            ia.push(button("助手名字", "修改", move || {
                crate::ask_text(
                    &tr("助手名字"),
                    &tr("你想怎么称呼你的 AI（例如 Jarvis、Hey Siri、星期五）。开启「叫名字唤醒」后，它会听这个名字。"),
                    "保存",
                    false,
                    Rc::new(|t: String| {
                        let n = t.trim();
                        set_setting("ilha_ia_nome", if (2..=40).contains(&n.chars().count()) { n } else { "Hey Siri" });
                        rebuild();
                    }),
                    &n2,
                );
            }, &nome_ia));
            // como entender o que a pessoa fala (01/12/2026: o reconhecimento do Windows voltava vazio no PC do usuário;
            // 02/12/2026, build-63: a OpenAI sem crédito. Agora o padrão é grátis: o Whisper no PC e o Groq de reserva)
            // 语音识别：统一走本地 Whisper（或 Groq 云端）；不再提供会弹出 Windows 语音访问悬浮条的「Windows 语音识别」
            if !vivo {
            const OUVIR: [&str; 6] = ["auto", "whisper", "groq", "qwen", "openai", "gemini"];
            ia.push(popup("语音识别（关闭实时全双工时使用）", &["自动（优先本机 Whisper，其次 Groq/Qwen）", "Whisper（本机，免费）", "Groq（云端，免费）", "Qwen3-ASR（阿里云百炼，中文更准）", "OpenAI", "Gemini"], || {
                let v = setting("ilha_ia_ouvir", "auto");
                OUVIR.iter().position(|x| *x == v).unwrap_or(0) as i32
            }, |i| {
                set_setting("ilha_ia_ouvir", OUVIR[(i.max(0) as usize).min(OUVIR.len() - 1)]);
                rebuild();
            }));
            let ouvir = setting("ilha_ia_ouvir", "auto");
            if ouvir == "qwen" {
                ia.push(note("Qwen3-ASR 使用上方「实时全双工会话」里填写的 Qwen（DashScope）Key 与百炼业务空间 ID，中文口语、口音、较快语速和嘈杂环境下的准确率明显优于本机 Base 模型；语音会发送到阿里云百炼。若希望完全本机识别，可在下方把 Whisper 模型换成 Small（更准）或 Turbo（显卡）。"));
            }
            if ouvir != "windows" {
                // o Whisper no PC: o modelo, o download e o estado
                use comum::whisper as wh;
                let padrao = wh::modelo_padrao();
                let salvo = setting("ilha_whisper_modelo", padrao);
                let efetivo = wh::modelo_efetivo(&salvo);
                let efetivo_c = efetivo.clone();
                ia.push(popup_v("Whisper 模型", wh::MODELOS.iter().map(|m| format!("{} · {:.1} GB", tr(m.nome), m.bytes as f64 / 1e9)).collect(), move || {
                    wh::MODELOS.iter().position(|m| m.id == efetivo_c).unwrap_or(0) as i32
                }, |i| {
                    set_setting("ilha_whisper_modelo", wh::MODELOS[(i.max(0) as usize).min(wh::MODELOS.len() - 1)].id);
                    rebuild();
                }));
                let mid = efetivo.clone();
                if efetivo != salvo && !salvo.is_empty() {
                    ia.push(note(&format!("当前没有 NVIDIA 显卡：已保存的 {salvo} 在处理器上太慢，实际自动使用较轻的「{}」。", tr(wh::modelo(&efetivo).nome))));
                } else if efetivo == "base" && !wh::tem_nvidia() {
                    ia.push(note("当前没有 NVIDIA 显卡：Whisper 在处理器上运行，Base 模型最轻最快（约 1–2 秒/句）。"));
                }
                let fase = wh::FASE.load(std::sync::atomic::Ordering::SeqCst);
                if fase == 1 || fase == 2 {
                    let (f, t) = (wh::FEITO.load(std::sync::atomic::Ordering::Relaxed), wh::TOTAL.load(std::sync::atomic::Ordering::Relaxed).max(1));
                    let pct = (f as f64 * 100.0 / t as f64).round();
                    let txt = if fase == 2 { "正在校验下载的文件…".to_string() } else { format!("正在下载 Whisper… {pct}% ({:.0} / {:.0} MB)", f as f64 / 1e6, t as f64 / 1e6) };
                    ia.push(button(&txt, "取消", || {
                        wh::CANCELA.store(true, std::sync::atomic::Ordering::SeqCst);
                    }, "取消"));
                } else if wh::pronto(&mid) {
                    let gpu = if wh::motores().iter().any(|m| m.0 == "cuda") { "在显卡上（CUDA）" } else { "在处理器上" };
                    ia.push(note(&format!("Whisper 已安装，运行{gpu}。一句话约 1 秒返回，无需联网、免费。")));
                    let mid2 = mid.clone();
                    ia.push(button("已下载的 Whisper 模型", "移除", move || {
                        wh::remove_modelo(&mid2);
                        rebuild();
                    }, "移除"));
                } else {
                    if fase == 3 {
                        ia.push(note(&format!("下载中断：{}", tr(&wh::ERRO.lock().unwrap().clone()))));
                    }
                    let falta = wh::falta_baixar(&mid);
                    let rot = format!("下载（{:.0} MB）", falta as f64 / 1e6);
                    let mid2 = mid.clone();
                    ia.push(button("Whisper 尚未安装", "下载", move || {
                        wh::baixa(&mid2, rebuild);
                        // 下载期间刷新进度
                        std::thread::spawn(|| {
                            while matches!(wh::FASE.load(std::sync::atomic::Ordering::SeqCst), 1 | 2) {
                                std::thread::sleep(std::time::Duration::from_millis(700));
                                rebuild();
                            }
                        });
                        rebuild();
                    }, &rot));
                    ia.push(note(if wh::tem_nvidia() {
                        "从项目 GitHub 下载官方 whisper.cpp（含 NVIDIA 显卡引擎与处理器备用引擎）以及 Hugging Face 的模型；全部在通过已发布的 SHA-256 校验后才生效。"
                    } else {
                        "从项目 GitHub 下载官方 whisper.cpp 与 Hugging Face 的模型；全部通过 SHA-256 校验后才生效。没有 NVIDIA 显卡时在处理器运行：Base 模型最轻量，速度最快。"
                    }));
                }
                // Groq 云端备用（免费账号）
                let k = comum::siri::le_chave(101);
                let rot = if k.is_empty() { "还没有 Key".to_string() } else { comum::siri::chave_mascarada(&k) };
                ia.push(button("Groq Key（云端备用识别）", "粘贴 Key", || {
                    let t = texto_copiado();
                    if !t.is_empty() && t.len() < 200 && !t.contains(char::is_whitespace) {
                        comum::siri::grava_chave(101, t.trim());
                    }
                    rebuild();
                }, &rot));
                ia.push(note("Groq 使用云端 Whisper 转写，在 console.groq.com（API Keys）注册即可免费使用。复制 Key 后点击「粘贴 Key」，会加密保存在本机。若所选识别方式失败（没额度、限流或断网），会自动切到下一个免费方式并提示。"));
            }
            } else {
                ia.push(note("实时全双工会话已开启：语音识别由实时模型处理，无需在此选择 Whisper / Groq / Qwen3-ASR；关闭实时总开关后，这里会重新显示语音识别引擎、Whisper 模型与云端备用 Key 等选项。"));
            }
            // 本地声纹识别与白名单：只有录入的声音能触发 Jarvis/Siri（房间里的其他人、电视、音乐会被过滤）
            ia.push(toggle("声纹白名单（本地声纹）", is1("ilha_voz_whitelist", "0"), flag_set_rb("ilha_voz_whitelist"), "开启后只有已录入声纹的声音才会被识别：房间里的其他人说话、电视或音乐声会在本机被过滤掉（实时模式与非实时模式都生效；不足 1 秒的短指令如“在吗”不做声纹拦截以免误杀；叫名字唤醒本身也不做声纹拦截）。声纹只保存在本机 %APPDATA%\\Shell\\vozprint.txt，不上传。未录入声纹或关闭开关时不过滤。"));
            const LIMIARES: [(&str, &str); 3] = [("0.62", "严格（0.62 · 只认本人，误识最少）"), ("0.50", "标准（0.50 · 推荐，本人稳定通过）"), ("0.45", "宽松（0.45 · 感冒/换麦克风/环境嘈杂时更稳）")];
            ia.push(popup("声纹相似度阈值", &LIMIARES.iter().map(|x| x.1).collect::<Vec<_>>(), || {
                let v = setting("ilha_voz_whitelist_limiar", "0.50");
                LIMIARES.iter().position(|x| x.0 == v).unwrap_or(1) as i32
            }, |i| set_setting("ilha_voz_whitelist_limiar", LIMIARES[(i.max(0) as usize).min(LIMIARES.len() - 1)].0)));
            let nomes = comum::vozprint::nomes();
            if comum::vozprint::versao_legada() {
                ia.push(note("检测到旧版声纹档案：新版已改用神经网络声纹（3D-Speaker CAM++，更准更稳），旧档案与新版不兼容。在删除并重新录入之前不会过滤声音（避免误拦本人）。请点下方声纹后面的「删除」，再重新「录入新声纹」（说 4 秒左右平时说话的内容即可）。"));
            }
            if nomes.is_empty() {
                ia.push(note("还没有录入声纹。点击下方「录入新声纹」，按提示先平常语调说 4 秒、再换一种语调/语速说 4 秒；可以为本人、家人分别录入。"));
            } else {
                let mostrar: Vec<String> = nomes.iter().map(|n| format!("{n}（{} 个模板）", comum::vozprint::total_do_nome(n))).collect();
                ia.push(note(&format!("已录入声纹：{}。再次录入同名会追加不同语调/语速的模板，不会覆盖旧样本。", mostrar.join("、"))));
                for nome in nomes {
                    let nome2 = nome.clone();
                    ia.push(button(&format!("声纹「{nome}」"), "删除", move || {
                        comum::vozprint::remove(&nome2);
                        rebuild();
                    }, ""));
                }
            }
            ia.push(button("录入新声纹", "录入…", || {
                crate::ask_text(
                    "添加声纹",
                    "输入这个声音的名字（例如：主人、女朋友）。点击「开始录音」后连续说 8 秒：前 4 秒用平时语调，后 4 秒换一种语调或语速（更低沉/更明亮、更快/更慢均可），系统会自动提取多语调声纹模板；同名再次录入会追加样本。",
                    "开始录音",
                    false,
                    Rc::new(|t: String| {
                        let nome = t.trim().to_string();
                        if nome.is_empty() {
                            return;
                        }
                        let exe = comum::install_dir().join("bin").join("NovaShell.exe");
                        let arq = std::env::temp_dir().join(format!("nova-vozprint-{}.txt", std::process::id()));
                        let arq_c = arq.clone();
                        std::thread::spawn(move || {
                            unsafe {
                                MessageBoxW(None, pc(&wz("点击「确定」后开始录音（共 8 秒）：先按平时语调和音量说 4 秒（例如：你好，我是……），再换一种语调或语速（更低更沉/更轻更快）说 4 秒。系统会自动生成多语调声纹模板，之后按同样方式再次录入同名可继续追加样本。")), pc(&wz("添加声纹")), MB_OK | MB_ICONINFORMATION | MB_TOPMOST);
                            }
                            let _ = std::fs::remove_file(&arq_c);
                            use std::os::windows::process::CommandExt;
                            let mut cmd = std::process::Command::new(&exe);
                            cmd.arg(format!("--vozprint={}|{}", nome, arq_c.to_string_lossy())).creation_flags(0x0800_0000);
                            let texto = match cmd.spawn() {
                                Ok(mut filho) => {
                                    let inicio = std::time::Instant::now();
                                    loop {
                                        match filho.try_wait() {
                                            Ok(Some(_)) => break,
                                            Ok(None) => {
                                                if inicio.elapsed().as_secs() > 25 {
                                                    let _ = filho.kill();
                                                    break;
                                                }
                                                std::thread::sleep(std::time::Duration::from_millis(120));
                                            }
                                            Err(_) => break,
                                        }
                                    }
                                    std::fs::read_to_string(&arq_c).unwrap_or_else(|_| "录音没有返回结果（可能超时或被系统拦截）。".into())
                                }
                                Err(e) => format!("无法启动录音：{e}"),
                            };
                            let _ = std::fs::remove_file(&arq_c);
                            crate::na_interface(Box::new(move || {
                                let t = wz(&texto);
                                let c = wz("添加声纹");
                                unsafe {
                                    MessageBoxW(None, pc(&t), pc(&c), MB_OK | MB_ICONINFORMATION | MB_TOPMOST);
                                }
                                rebuild();
                            }));
                        });
                    }),
                    "",
                );
            }, "按提示录 8 秒人声（平常语调 + 另一种语调/语速），自动提取多语调声纹模板；只保存在本机。"));
            if !comum::vozprint::perfis().is_empty() {
                ia.push(button("删除全部声纹", "清空", || {
                    comum::vozprint::limpa();
                    rebuild();
                }, ""));
            }
            ia.push(note("声纹识别完全在本机运行（3D-Speaker CAM++ 预训练神经网络声纹，ONNX Runtime 推理；找不到模型文件时退回本地 MFCC），不会上传录音。它比旧版 MFCC 精准得多，能明显区分本人与其他人；用于区分“是不是白名单里的人”，不是安全级身份认证。录入时会自动过滤平稳噪声，并生成 0.92x/1.08x 音高与语速增强模板，覆盖同一人变粗、变细、变沉、变快、变慢时的声音；建议在不同的语调/语速下多次录入同名追加样本。实时模式首次说话约增加 0.8–1.6 秒判定延迟；不足 0.8 秒的短指令直接放行；只有明显不像白名单里的声音才会在实时会话中被替换为静音。若之前录入过旧版声纹，请删除后重新录入一次。实时模式下 Jarvis 播报时麦克风会自动静音（半双工防回声），因此它说话时不会重复回答，也不能插话——等它说完再说。录入或删除声纹后，已经开着的实时会话需要重新打开才生效（非实时模式立即生效）。"));
            if !vivo {
                ia.push(toggle("连续对话", is1("ilha_ia_continuo", "0"), flag_set_rb("ilha_ia_continuo"), "回答结束后自动继续聆听，可以连续对话而不用再次唤醒。沉默、说“停一下”“再见”或关闭灵动岛时结束。"));
                ia.push(toggle("说话打断", is1("ilha_ia_interromper", "1"), flag_set_rb("ilha_ia_interromper"), "Jarvis 朗读时你开口说话，它会立刻停下并听你说的内容。外放音量较大时建议戴耳机，避免它被自己的声音打断。"));
            }
            ia.push(toggle("Agent 模式（代理执行）", is1("ilha_ia_agente", "0"), flag_set_rb("ilha_ia_agente"), "AI 可以在本机执行命令、打开程序、创建或修改文件来完成你的请求；后台长任务可委托本机的 DSH（DeepSeek Harness）或 Trae CN 智能体执行。删除、卸载、发送、购买等不可逆操作会先描述并请求确认。请只在信任所提请求时开启：它会使用你的 Windows 账户操作。"));
            if setting("ilha_ia_agente", "0") == "1" {
                ia.push(toggle("API 服务也启用 Agent 模式", is1("ilha_ia_agente_api", "0"), flag_set_rb("ilha_ia_agente_api"), "选择 Groq、OpenAI、OpenRouter、Mistral、DeepSeek、xAI 或 LM Studio（不含 Gemini）时，AI 也可以在本机运行 PowerShell 命令。删除、覆盖、卸载或修改系统等命令只有在你于对话中确认后才会执行。小模型更容易出错，请只在信任所提请求时开启。"));
            }
            // 电脑控制权限（原来在灵动岛面板里，搬到本页并明确约束 Jarvis 与 Siri）
            const PERMS: [(&str, &str); 3] = [("completo", "完全控制（可点击、输入、运行脚本）"), ("limitado", "受限（可操作界面，但不能运行脚本）"), ("leitura", "只读（只能看屏幕，不能操作）")];
            ia.push(popup_v("电脑控制权限（Jarvis 与 Siri 共用）", PERMS.iter().map(|x| x.1.to_string()).collect(), || {
                let v = setting("ilha_ia_perm", "completo");
                PERMS.iter().position(|x| x.0 == v).unwrap_or(0) as i32
            }, |i| set_setting("ilha_ia_perm", PERMS[(i.max(0) as usize).min(PERMS.len() - 1)].0)));
            ia.push(toggle("叫名字唤醒", is1("ilha_ia_palavra", "0"), flag_set_rb("ilha_ia_palavra"), "说出助手名字和请求，可以连在一起说（“Jarvis，现在几点？”、“贾维斯，现在几点？”）或分开说。麦克风会持续开启（橙色指示点亮起）；识别优先使用已配置的 Qwen3-ASR（对中英文名字和口音更准），未配置时用本机 Whisper。名字支持 Jarvis、贾维斯、贾瑞斯等常见音译。"));
            if setting("ilha", "0") != "1" {
                // 灵动岛开启时，该选项在灵动岛分组里
                ia.push(toggle("灵动岛宠物", is1("ilha_mascote", "0"), flag_set_rb("ilha_mascote"), "住在灵动岛里的小宠物：静止时眨眼、东张西望；配合语音助手会一起聆听、思考和说话。"));
            }
            ia.push(note("打开灵动岛面板的「助手」页可以看到对话、后台任务、提醒、习惯以及 AI 记住的个人信息（含自动化规则）。可以用语音说：“记一下买面包”、“15 点提醒我给小王打电话”、“打卡读书习惯”、“记住我是素食者”、“当我说早安时播放我的歌单”。点击圆圈标记完成，右键删除。"));
            ia.push(note("关闭实时全双工时，你的语音由本机 Whisper（或配置的 Groq）转成文字，再发送给上方选择的 AI 服务商。旧版 Windows 语音识别已移除，因为它会弹出悬浮辅助条遮挡菜单栏和灵动岛。"));
            ia.push(note("电脑控制权限会同时约束 Jarvis 与 Siri 的界面点击、键盘输入与脚本调用（Nova Drive / 终端工具）；所有实际操作都会写入本地审计日志。"));
        }
        ia
}

/// 把 Jarvis 的选项按用途分成三组：输出与身份 / 输入与识别 / 电脑控制与安全
fn reparte_voz(ia: Vec<Row>) -> (Vec<Row>, Vec<Row>, Vec<Row>) {
    let mut saida = Vec::new();
    let mut entrada = Vec::new();
    let mut controle = Vec::new();
    let mut atual = 0u8;
    for r in ia {
        match r.label.as_str() {
            "启用语音助手（总开关，与灵动岛同步）" => {
                saida.push(r);
                continue;
            }
            "朗读回复" => atual = 0,
            "助手名字" => atual = 1,
            "声纹白名单（本地声纹）" => atual = 1,
            "语音识别（关闭实时全双工时使用）" => atual = 1,
            "Agent 模式（代理执行）" => atual = 2,
            "叫名字唤醒" => atual = 1,
            _ => {}
        }
        match atual {
            0 => saida.push(r),
            1 => entrada.push(r),
            _ => controle.push(r),
        }
    }
    (saida, entrada, controle)
}

fn anot_cor_row(label: &'static str, key: &'static str, def_hex: &'static str) -> Row {
    let atual = setting(key, def_hex);
    let detalhe = format!("当前：{}（点击选择颜色；留空/默认跟随主题）", if atual.trim().is_empty() { def_hex.to_string() } else { atual.clone() });
    button(label, "选择…", move || {
        let aplica = move |c: u32| {
            set_setting(key, &comum::cursor::format_hex_rgb(c));
            rebuild();
        };
        let cur = comum::cursor::parse_hex_rgb(&setting(key, def_hex)).unwrap_or_else(|| comum::cursor::parse_hex_rgb(def_hex).unwrap_or(0));
        if !crate::cor_mac::escolher(cur, Box::new(aplica)) {
            let prefill = setting(key, def_hex);
            crate::ask_text(
                label,
                "输入十六进制颜色（例如 #0A84FF），留空恢复默认。",
                "保存",
                false,
                Rc::new(move |t: String| {
                    let t = t.trim();
                    if t.is_empty() {
                        set_setting(key, "");
                    } else if let Some(rgb) = comum::cursor::parse_hex_rgb(t) {
                        set_setting(key, &comum::cursor::format_hex_rgb(rgb));
                    }
                    rebuild();
                }),
                &prefill,
            );
        }
    }, &detalhe)
}

fn anotacoes_rows() -> Vec<Row> {
    const TEMAS: [&str; 6] = ["nova", "siri", "jarvis", "sunset", "emerald", "mono"];
    const FORMAS: [&str; 5] = ["vidro", "neon", "solido", "contorno", "minimal"];
    const POS: [&str; 9] = ["center", "top", "bottom", "top_left", "top_right", "bottom_left", "bottom_right", "left", "right"];
    let mut r = Vec::new();
    r.push(popup(
        "标注主题",
        &["Nova 蓝（默认玻璃质感）", "Siri 紫粉", "Jarvis 青蓝", "日落橙", "翡翠绿", "黑白极简"],
        || {
            let v = setting("anot_tema", "nova");
            TEMAS.iter().position(|x| *x == v).unwrap_or(0) as i32
        },
        |i| {
            set_setting("anot_tema", TEMAS[(i.max(0) as usize).min(TEMAS.len() - 1)]);
            rebuild();
        },
    ));
    r.push(popup(
        "标注样式",
        &["玻璃胶囊（Nova 毛玻璃）", "霓虹发光", "纯色填充", "仅描边", "极简文字"],
        || {
            let v = setting("anot_estilo_forma", "vidro");
            FORMAS.iter().position(|x| *x == v).unwrap_or(0) as i32
        },
        |i| {
            set_setting("anot_estilo_forma", FORMAS[(i.max(0) as usize).min(FORMAS.len() - 1)]);
            rebuild();
        },
    ));
    r.push(popup(
        "默认位置（文字/未指定坐标时）",
        &["屏幕居中", "顶部居中", "底部居中", "左上角", "右上角", "左下角", "右下角", "左侧居中", "右侧居中"],
        || {
            let v = setting("anot_posicao", "center");
            POS.iter().position(|x| *x == v).unwrap_or(0) as i32
        },
        |i| {
            set_setting("anot_posicao", POS[(i.max(0) as usize).min(POS.len() - 1)]);
            rebuild();
        },
    ));
    {
        let fonte_atual = setting("anot_fonte", "");
        let det = if fonte_atual.trim().is_empty() { "当前：跟随 Nova 默认字体".to_string() } else { format!("当前：{fonte_atual}") };
        r.push(button("标注字体（字体名称）", "选择…", || {
            let prefill = setting("anot_fonte", "");
            crate::ask_text(
                "标注字体",
                "输入 Windows 已安装的字体名称（例如 Microsoft YaHei UI、Segoe UI、SimHei）；留空跟随 Nova 默认字体。",
                "保存",
                false,
                Rc::new(move |t: String| {
                    set_setting("anot_fonte", t.trim());
                    rebuild();
                }),
                &prefill,
            );
        }, &det));
    }
    r.push(anot_cor_row("标注主色（描边/箭头/高亮）", "anot_cor", "#0A84FF"));
    r.push(anot_cor_row("标注辅色（霓虹/发光）", "anot_cor2", "#64D2FF"));
    r.push(anot_cor_row("文字标签背景色", "anot_fundo", "#1C1C1E"));
    r.push(anot_cor_row("文字颜色", "anot_texto_cor", "#FFFFFF"));
    r.push(slider(
        "标注整体大小（%）",
        40.0,
        240.0,
        || num("anot_escala", "100"),
        |v| set_setting("anot_escala", &format!("{v:.0}")),
        "40%",
        "240%",
    ));
    r.push(slider(
        "字体大小（pt）",
        9.0,
        96.0,
        || num("anot_fonte_tamanho", "18"),
        |v| set_setting("anot_fonte_tamanho", &format!("{v:.0}")),
        "9",
        "96",
    ));
    r.push(slider(
        "线条粗细",
        1.0,
        14.0,
        || num("anot_espessura", "3.5"),
        |v| set_setting("anot_espessura", &format!("{v:.1}")),
        "细",
        "粗",
    ));
    r.push(slider(
        "圆角大小",
        0.0,
        48.0,
        || num("anot_raio", "14"),
        |v| set_setting("anot_raio", &format!("{v:.0}")),
        "直角",
        "很圆",
    ));
    r.push(slider(
        "形状填充不透明度（%）",
        0.0,
        100.0,
        || num("anot_preenchimento", "22"),
        |v| set_setting("anot_preenchimento", &format!("{v:.0}")),
        "透明",
        "实心",
    ));
    r.push(slider(
        "整体不透明度（%）",
        20.0,
        100.0,
        || num("anot_opacidade", "100"),
        |v| set_setting("anot_opacidade", &format!("{v:.0}")),
        "淡",
        "实",
    ));
    r.push(slider(
        "文字标签背景不透明度（%）",
        0.0,
        100.0,
        || num("anot_fundo_opacidade", "88"),
        |v| set_setting("anot_fundo_opacidade", &format!("{v:.0}")),
        "透明",
        "不透明",
    ));
    r.push(slider(
        "显示时长（秒，0 = 一直显示到清除）",
        0.0,
        120.0,
        || num("anot_duracao", "25"),
        |v| set_setting("anot_duracao", &format!("{v:.0}")),
        "0",
        "120",
    ));
    r.push(slider(
        "目标框留边（像素）",
        0.0,
        60.0,
        || num("anot_margem", "10"),
        |v| set_setting("anot_margem", &format!("{v:.0}")),
        "紧贴",
        "宽松",
    ));
    r.push(toggle("文字标签阴影", is1("anot_sombra", "1"), flag_set("anot_sombra"), "给标签和气泡增加柔和阴影，更接近 Nova 的层次感。"));
    r.push(anot_cor_row("操作指针光环颜色", "anot_ponteiro_cor", "#64D2FF"));
    r.push(slider(
        "操作指针光环大小",
        8.0,
        40.0,
        || num("anot_ponteiro_tamanho", "18"),
        |v| set_setting("anot_ponteiro_tamanho", &format!("{v:.0}")),
        "小",
        "大",
    ));
    r.push(slider(
        "操作指针光环显示时长（秒）",
        0.5,
        10.0,
        || num("anot_ponteiro_duracao", "2.5"),
        |v| set_setting("anot_ponteiro_duracao", &format!("{v:.1}")),
        "0.5",
        "10",
    ));
    r.push(button("恢复标注默认样式", "恢复默认", || {
        for k in [
            "anot_tema", "anot_estilo_forma", "anot_posicao", "anot_cor", "anot_cor2", "anot_fundo", "anot_texto_cor",
            "anot_escala", "anot_fonte_tamanho", "anot_espessura", "anot_raio", "anot_preenchimento", "anot_opacidade",
            "anot_fundo_opacidade", "anot_duracao", "anot_margem", "anot_sombra", "anot_ponteiro_cor", "anot_ponteiro_tamanho",
            "anot_ponteiro_duracao", "anot_fonte",
        ] {
            set_setting(k, "");
        }
        rebuild();
    }, "恢复为 Nova 蓝色玻璃胶囊、18pt 字体、3.5 线宽、14 圆角、显示 25 秒。"));
    r.push(note("以上是默认样式，修改后立即生效。也可以在对话里临时调整（例如“把字标大一点、换成紫色、放到右上角、显示 8 秒、加个背景”）；Jarvis/Siri 会在本次 mark 调用里传入临时参数，只对本次标注生效，不会改动这里保存的默认值。支持主题、颜色、背景、字体大小、整体缩放、线宽、圆角、填充/背景/整体透明度、显示时长、阴影、默认位置，以及文字/圈选/方框/下划线/箭头/指示线/徽章等类型。"));
    r
}

fn registro_rows() -> Vec<Row> {
    let mut r = Vec::new();
    let on = setting("ilha_registro", "1") != "0";
    r.push(toggle(
        "记录 Jarvis 与 Siri 的对话与调用",
        is1("ilha_registro", "1"),
        flag_set_rb("ilha_registro"),
        "关掉后不再写入新记录（已有记录保留，仍可在「记录」里查看与删除）。",
    ));
    if on {
        r.push(slider(
            "保留天数（0 = 永久保留）",
            0.0,
            365.0,
            || num("ilha_registro_dias", "90"),
            |v| set_setting("ilha_registro_dias", &format!("{v:.0}")),
            "0",
            "365",
        ));
        r.push(toggle(
            "记录工具参数与 PowerShell 命令（原样）",
            is1("ilha_registro_cmd", "1"),
            flag_set("ilha_registro_cmd"),
            "开着时完整记录工具入参与命令，便于复盘；关掉只记工具名与返回，命令内容不落盘。",
        ));
        r.push(toggle(
            "记录截图文件路径",
            is1("ilha_registro_shot", "1"),
            flag_set("ilha_registro_shot"),
            "只记路径，不复制图片；在「记录」里点路径即可用图片查看器打开。",
        ));
    } else {
        r.push(note("记录已关闭：不再写入新记录，已有记录仍可在「记录」面板中查看、删除或导出。重新打开上面的开关后，这里会出现保留天数、命令与截图记录等选项。"));
    }
    r.push(button("打开「记录」", "打开", || {
        let exe = format!("{}\\NovaRegistro.exe", bin_dir());
        if !shell_open(&exe, None) {
            app2d::message_box("找不到 NovaRegistro.exe（请重新安装或更新 Nova）。", "Nova", MB_OK | MB_ICONERROR);
        }
    }, "查看全部记录：可筛选、搜索、勾选单条/多条删除、清空、导出 Markdown；默认快捷键 Ctrl+Alt+R。"));
    r.push(button("清空全部记录", "清空…", || {
        if app2d::message_box("清空所有对话与调用记录？此操作无法撤销。", "清空记录", MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES {
            let _ = comum::registro::limpa();
            rebuild();
        }
    }, "相当于在「记录」面板里点“清空”，立即删除 registro-ia.jsonl。"));
    r.push(note("记录保存在 %APPDATA%\\Shell\\registro-ia.jsonl（一轮一行，追加写）。默认保留 90 天，启动时与每 6 小时自动清理一次过期记录。面板会盯着这个文件，Jarvis / Siri 那边一有新记录就自动刷新。默认按 Ctrl+Alt+R 可直接打开记录面板（可在「键盘 > 快捷键」中修改）。"));
    r
}

/// a página própria "Siri 与 Jarvis": cérebro/modelo/realtime (comuns) + Jarvis (voz, ASR, wake, agente) + Siri
pub fn siri_jarvis() -> Page {
    let mut p = Page::default();
    p.groups.push(plain(hero(0xE720, C_PURPLE, "Siri 与 Jarvis", "同一个大脑、同一份持久记忆、同一套能力。上方是两者共用的服务、模型、实时全双工会话与自定义指令；下方是 Jarvis 与 Siri 各自专属的设置。")));
    let mut comum = inteligencia();
    if !comum.groups.is_empty() {
        comum.groups.remove(0); // tira o hero antigo da página "Siri"
    }
    for gr in comum.groups.iter_mut() {
        if gr.title == "Siri" {
            gr.title = "大脑服务与模型（Siri 与 Jarvis 共用）".into();
        }
    }
    p.groups.extend(comum.groups);
    let (saida, entrada, controle) = reparte_voz(assistente_voz_rows());
    let vivo = setting("ilha_live", "0") == "1";
    if !saida.is_empty() {
        p.groups.push(g(saida, "Jarvis 专属 · 总开关与语音输出", if vivo { "总开关与灵动岛里的「语音助手」是同一项。实时全双工会话已开启：Jarvis 的语音输出由实时模型直接生成并播放，非实时的语音引擎、音色、语速与音调选项已折叠隐藏；关闭实时总开关后会重新显示。" } else { "总开关与灵动岛里的「语音助手」是同一项。关闭实时全双工总开关时，Jarvis 的朗读使用这里的语音引擎、音色、语速与音调；开启后由实时模型直接输出音频。" }));
    }
    if !entrada.is_empty() {
        p.groups.push(g(entrada, "Jarvis 专属 · 语音输入与识别", if vivo { "实时全双工会话已开启：语音识别由实时模型处理，Whisper / Groq / Qwen3-ASR 相关选项已折叠隐藏；声纹白名单、助手名字与叫名字唤醒在实时模式下仍然生效。" } else { "关闭实时全双工总开关时，语音输入使用这里的语音识别（本机 Whisper 或云端 Groq）；声纹白名单（本地声纹）在实时与非实时模式下都生效，只识别已录入的声音；下方还有连续对话、说话打断与叫名字唤醒。" }));
    }
    if !controle.is_empty() {
        p.groups.push(g(controle, "电脑控制与安全（Siri 与 Jarvis 共用）", "Agent 模式、API 代理执行与电脑控制权限（只读 / 受限 / 完全控制）。权限同时约束 Jarvis 与 Siri。"));
    }
    // 后台任务（tarefas.rs）
    const CLI: [&str; 4] = ["auto", "dsh", "trae", "interno"];
    let dir_padrao = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("tarefas");
    let dir_custom = setting("ilha_tarefas_dir", "");
    let dir_atual = if dir_custom.trim().is_empty() { dir_padrao.clone() } else { std::path::PathBuf::from(dir_custom.trim()) };
    let dir_mostrado = dir_atual.to_string_lossy().to_string();
    let dir_para_editar = dir_mostrado.clone();
    let tarefas = vec![
        toggle("后台任务完成时通知我", is1("ilha_tarefas_aviso", "1"), flag_set("ilha_tarefas_aviso"), "长任务完成后在灵动岛弹出通知；Jarvis 还会语音播报摘要。关闭后仍会完成并保存结果，只是不打扰你。"),
        popup("长任务委托方式", &["自动（优先 DSH，其次 Trae CN，最后内置代理）", "DSH · DeepSeek Harness（命令行自动完成）", "Trae CN（在 Trae 智能体窗口打开任务）", "仅内置代理（当前 AI 服务）"], || {
            let v = setting("ilha_tarefas_cli", "auto");
            // 旧设置里的 codex/claude 归到「自动」
            CLI.iter().position(|x| *x == v).unwrap_or(0) as i32
        }, |i| set_setting("ilha_tarefas_cli", CLI[(i.max(0) as usize).min(CLI.len() - 1)])),
        button("后台任务文件夹", "打开", move || {
            let _ = std::fs::create_dir_all(&dir_atual);
            shell_open(&dir_atual.to_string_lossy(), None);
        }, &format!("当前位置：{dir_mostrado}")),
        button("修改后台任务文件夹", "修改…", move || {
            crate::ask_text(
                "后台任务文件夹",
                "输入新的文件夹完整路径（例如 D:\\NovaTasks）；留空则恢复默认位置。修改后新任务会保存到这里，已有任务仍留在原位置。",
                "保存",
                false,
                Rc::new(|t: String| {
                    let p = t.trim().to_string();
                    if p.is_empty() {
                        set_setting("ilha_tarefas_dir", "");
                    } else {
                        let _ = std::fs::create_dir_all(&p);
                        set_setting("ilha_tarefas_dir", &p);
                    }
                    rebuild();
                }),
                &dir_para_editar,
            );
        }, "所有后台任务的请求、结果与产出文件（PDF / HTML / 文档等）都保存在这里，可以改成任意文件夹。"),
        button("恢复默认后台任务文件夹", "恢复", || {
            set_setting("ilha_tarefas_dir", "");
            rebuild();
        }, "恢复为默认位置：%LOCALAPPDATA%\\Nova\\tarefas"),
        note("书稿总结、生成 PDF / HTML、编写项目等耗时长的请求会自动转入后台队列：Jarvis / Siri 先立即回复“已转到后台”，你可以继续聊天或做别的事；完成后通知你。也可以直接说“帮我……完成后通知我”。"),
    ];
    p.groups.push(g(tarefas, "后台任务（分身任务）", "长任务在后台由 DSH（DeepSeek Harness）、Trae CN 或内置代理执行，产出文件保存在任务文件夹中（位置可修改）。"));
    p.groups.push(g(anotacoes_rows(), "标注（屏幕圈画 / 文字提示）", "自定义 Jarvis 与 Siri 在屏幕上画圈、方框、箭头、下划线和文字标签的外观；对话中可临时覆盖，只对本次标注生效。"));
    p.groups.push(g(registro_rows(), "记录（对话与调用）", "把 Jarvis 与 Siri 每一轮的问句、回答、工具调用（参数与返回）、截图路径和后台任务记到本地文件，随时在「记录」里查看、筛选、删除或导出。"));
    // 浏览器与扩展（DOM/CDP · MCP · 本地插件）
    {
        let ad = std::env::var("APPDATA").unwrap_or_default();
        let mcp_p = format!("{ad}\\Shell\\mcp.json");
        let plug_d = format!("{ad}\\Shell\\plugins");
        let ad1 = ad.clone();
        let mcp1 = mcp_p.clone();
        let plug1 = plug_d.clone();
        let mcp2 = mcp_p.clone();
        let cdp_on = setting("ilha_browser_cdp", "1") != "0";
        let mcp_on = setting("ilha_mcp", "1") != "0";
        let mut ext = vec![
            toggle(
                "浏览器 DOM/CDP 深度接入（实验性）",
                is1("ilha_browser_cdp", "1"),
                flag_set_rb("ilha_browser_cdp"),
                "允许 Jarvis / Siri 通过 Chrome DevTools Protocol 读取网页 DOM、点击元素、填写表单与导航。会自动连接已开启调试端口的 Edge/Chrome；没有时由 browser_act action=open 启动独立配置目录 %LOCALAPPDATA%\\Nova\\browser-profile 的浏览器，不碰你日常浏览器的资料。",
            ),
            toggle(
                "允许 MCP / 本地插件工具",
                is1("ilha_mcp", "1"),
                flag_set_rb("ilha_mcp"),
                "开启后 AI 可以用 mcp_list / mcp_call 调用 mcp.json 里配置的 MCP 服务器，用 plugin_list / plugin_call 调用本地脚本插件；调用受电脑控制权限等级限制并写入审计日志。",
            ),
        ];
        if cdp_on {
            ext.push(note("浏览器工具：browser_state（连接/标签页状态）、browser_read（读取网页文本与编号 b1..bN 的 DOM 元素）、browser_act（open/navigate/click/type/press/select/scroll/back/forward/reload/eval/wait/screenshot）。优先用 browser_read 得到 target_id=bN 再点击，比在浏览器里猜像素坐标准确得多。"));
        } else {
            ext.push(note("浏览器 DOM/CDP 已关闭：browser_* 工具当前不可用，打开上面的开关后显示使用说明。"));
        }
        if mcp_on {
            ext.push(button("MCP 配置文件（mcp.json）", "打开 / 编辑", move || {
                let _ = std::fs::create_dir_all(format!("{ad1}\\Shell"));
                if !std::path::Path::new(&mcp1).exists() {
                    let _ = std::fs::write(&mcp1, comum::mcp_modelo::MODELO_MCP);
                }
                let _ = shell_open(&mcp1, None);
            }, "编辑 %APPDATA%\\Shell\\mcp.json 配置 MCP 服务器（stdio 命令、参数、环境变量、enabled）。"));
            // 模板预置：把两个官方 MCP 增量写进现有配置（已存在的同名项不动），默认 enabled=false
            ext.push(button("推荐 MCP 服务器（Playwright / Chrome DevTools）", "添加…", move || {
                let dir = format!("{}\\Shell", std::env::var("APPDATA").unwrap_or_default());
                let _ = std::fs::create_dir_all(&dir);
                let atual = std::fs::read_to_string(&mcp2).unwrap_or_default();
                let mut raiz: serde_json::Value = serde_json::from_str(&atual).unwrap_or_else(|_| serde_json::json!({}));
                if !raiz.is_object() {
                    raiz = serde_json::json!({});
                }
                let obj = raiz.as_object_mut().unwrap();
                if !obj.contains_key("servers") || !obj.get("servers").map(|s| s.is_object()).unwrap_or(false) {
                    obj.insert("servers".into(), serde_json::json!({}));
                }
                let mut novos: Vec<String> = Vec::new();
                if let Some(srvs) = obj.get_mut("servers").and_then(|s| s.as_object_mut()) {
                    let presets: [(&str, serde_json::Value); 2] = [
                        ("playwright", serde_json::json!({"command":"npx","args":["-y","@playwright/mcp@latest"],"env":{},"enabled":false})),
                        ("chrome-devtools", serde_json::json!({"command":"npx","args":["-y","chrome-devtools-mcp@latest"],"env":{},"enabled":false})),
                    ];
                    for (nome, cfg) in presets {
                        if !srvs.contains_key(nome) {
                            srvs.insert(nome.to_string(), cfg);
                            novos.push(nome.to_string());
                        }
                    }
                }
                let texto = serde_json::to_string_pretty(&raiz).unwrap_or_else(|_| comum::mcp_modelo::MODELO_MCP.to_string());
                let _ = std::fs::write(&mcp2, format!("{texto}\n"));
                let msg = if novos.is_empty() {
                    "推荐服务器已经存在，配置没有改动。".to_string()
                } else {
                    format!("已添加：{}。默认 enabled=false（不下载、不启动）；把 enabled 改成 true 后 AI 才能调用。", novos.join("、"))
                };
                app2d::message_box(&msg, "Nova", MB_OK | MB_ICONINFORMATION);
                rebuild();
            }, "把 Playwright 与 Chrome DevTools 两个官方 MCP 服务器增量写入 mcp.json（默认关闭，需要 Node.js / npx）。"));
            ext.push(button("本地插件目录", "打开", move || {
                let _ = std::fs::create_dir_all(&plug1);
                let _ = shell_open(&plug1, None);
            }, "在 %APPDATA%\\Shell\\plugins\\ 放入 *.json 插件清单即可被 AI 发现与调用。"));
            ext.push(note("mcp.json 模板已预置 Playwright（@playwright/mcp）与 Chrome DevTools（chrome-devtools-mcp）两个官方服务器，默认 enabled=false：不会下载、不会启动，改 true 才生效。也可以用上面的「添加…」把这两项补进已有配置（同名项不会被覆盖）。"));
            ext.push(note("MCP 配置示例：{\"servers\":{\"filesystem\":{\"command\":\"npx\",\"args\":[\"-y\",\"@modelcontextprotocol/server-filesystem\",\"C:\\\\Users\\\\你的用户名\"],\"env\":{},\"enabled\":true}}}；支持标准 MCP stdio JSON-RPC（initialize / tools/list / tools/call）。"));
            ext.push(note("本地插件清单示例（%APPDATA%\\Shell\\plugins\\hello.json）：{\"name\":\"hello\",\"description\":\"Say hello\",\"command\":\"powershell\",\"args\":[\"-NoProfile\",\"-File\",\"hello.ps1\"],\"timeout_sec\":30,\"enabled\":true}。调用时参数 JSON 通过环境变量 NOVA_PLUGIN_ARGS 和标准输入传入，标准输出作为结果返回。"));
        } else {
            ext.push(note("MCP / 本地插件已关闭：mcp_list、mcp_call、plugin_list、plugin_call 当前不可用，打开上面的开关后显示配置入口与说明。"));
        }
        p.groups.push(g(ext, "浏览器与扩展（DOM/CDP · MCP · 插件）", "把 AI 的手从屏幕像素延伸到网页 DOM 与外部工具生态：CDP 浏览器深度接入、MCP 标准协议服务器、本地脚本插件。"));
    }
    // Siri 专属
    let siri_rows = vec![
        toggle("Siri 与聚焦的声音", is1("siri_sons", "0"), flag_set("siri_sons"), "打开或使用 Siri、聚焦搜索时播放提示音（存在 sons\\siri\\*.wav 时使用）。"),
        note("Siri 与 Jarvis 共用上方的大脑服务、模型、实时全双工会话、自定义指令、电脑控制权限与后台任务。"),
        note("开启实时全双工会话总开关后，Siri 的语音输入与文字提问也走实时模型；Siri 只显示流式文字，不播放音频。关闭开关后，Siri 的语音输入使用「Jarvis 专属 · 语音输入与识别」里配置的那套识别（Whisper / Groq）。"),
        note("Siri 面板外观与快捷键在「聚焦 / 中央控制」相关设置中管理。"),
    ];
    p.groups.push(g(siri_rows, "Siri 专属", "Siri 只输出文字，不朗读；其余能力与 Jarvis 完全一致。"));
    p
}
