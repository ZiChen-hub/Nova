// ---- escolher a IA e o modelo direto na Ilha (pedido de 01/12/2026: "no Claude Code ele está usando só o Fable, tem que
// dar pra escolher os outros modelos e trocar de IA"). Incluído no ilha_painel.rs. Duas pílulas no alto da Conversa
// (a IA e o modelo); clicar abre uma lista por cima. Mudam os mesmos ajustes da Siri (siri_provedor, siri_modelo):
// a Siri passa a usar a mesma escolha. Só aparecem as IAs que funcionam neste PC: os apps de linha de comando
// instalados, os serviços com a chave colada e os locais (Ollama, LM Studio).

/// o menu aberto: 1 a lista de IAs, 2 a de modelos; e onde abre (na janela do painel, antes da escala)
#[derive(Default)]
struct MenuIa {
    qual: u8,
    ancora: RectF,
}
static MENU_IA: Global<Option<MenuIa>> = Global::new(None);
fn menu_ia() -> &'static mut MenuIa {
    MENU_IA.get().get_or_insert_with(MenuIa::default)
}

/// as IAs que funcionam aqui (índices de PROVEDORES), guardadas por 5 s (procurar os executáveis e ler as chaves)
fn ia_provedores() -> Vec<usize> {
    use comum::siri::{Formato, PROVEDORES};
    static CACHE: Global<Option<(f64, Vec<usize>)>> = Global::new(None);
    let agora = anim::now();
    if let Some((t, v)) = CACHE.get().as_ref() {
        if agora - t < 5000.0 {
            return v.clone();
        }
    }
    let v: Vec<usize> = (1..PROVEDORES.len())
        .filter(|&p| {
            let pv = &PROVEDORES[p];
            match pv.fmt {
                Formato::Cli => {
                    if pv.caminho.starts_with("codex") {
                        crate::siri::acha_codex().is_some()
                    } else {
                        crate::siri::tem_claude()
                    }
                }
                _ if pv.precisa_chave => !comum::siri::le_chave(p).is_empty(),
                _ => true,
            }
        })
        .collect();
    *CACHE.get() = Some((agora, v.clone()));
    v
}
/// os modelos da IA p: (id, nome curto); o id vazio é o padrão da conta do app
fn ia_modelos(p: usize) -> Vec<(String, String)> {
    use comum::siri::PROVEDORES;
    let pv = &PROVEDORES[p.min(PROVEDORES.len() - 1)];
    let lista: Vec<&str> = if pv.caminho.starts_with("claude ") {
        vec!["", "claude-fable-5-2", "claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
    } else if pv.caminho.starts_with("codex ") {
        // os da conta, que o próprio Codex guarda; o padrão é o do config.toml dele
        let mut v = vec![(String::new(), tr("Padrão"))];
        for (id, nome) in crate::siri::modelos_codex() {
            if !v.iter().any(|x| x.0 == id) {
                v.push((id, nome));
            }
        }
        return v;
    } else {
        Vec::new()
    };
    if !lista.is_empty() {
        return lista.iter().map(|m| (m.to_string(), nome_modelo(m))).collect();
    }
    // os serviços: a lista que os Ajustes já buscaram (siri_modelos_<p>) ou a de sempre
    let guardada = shell::setting(&format!("siri_modelos_{p}"), "");
    let mut v: Vec<String> = guardada.split('|').filter(|x| !x.is_empty()).map(|x| x.to_string()).collect();
    if v.is_empty() {
        v = pv.modelos.iter().map(|x| x.to_string()).collect();
    }
    v.truncate(12);
    v.into_iter().map(|m| (m.clone(), nome_modelo(&m))).collect()
}
/// o nome curto de um modelo ("claude-opus-5-5" -> "Opus 5.5")
fn nome_modelo(m: &str) -> String {
    if m.is_empty() {
        return tr("Padrão");
    }
    if let Some(r) = m.strip_prefix("claude-") {
        let mut partes = r.split('-');
        let familia = partes.next().unwrap_or("");
        let ver: Vec<&str> = partes.collect();
        let mut f = familia.to_string();
        if let Some(c) = f.get(..1) {
            f = c.to_uppercase() + &f[1..];
        }
        return if ver.is_empty() { f } else { format!("{f} {}", ver.join(".")) };
    }
    m.to_string()
}
/// o nome curto da IA ("Claude Code (local)" -> "Claude Code")
fn nome_ia(p: usize) -> String {
    use comum::siri::PROVEDORES;
    let n = PROVEDORES.get(p).map(|x| x.nome).unwrap_or("");
    n.split(" (").next().unwrap_or(n).to_string()
}
fn ia_atual() -> (usize, String) {
    let p = shell::setting("siri_provedor", "0").parse::<usize>().unwrap_or(0).min(comum::siri::PROVEDORES.len() - 1);
    (p, shell::setting("siri_modelo", ""))
}
/// as pílulas: "✦ Claude Code ▾"  "Opus 5.5 ▾"
unsafe fn px_seletor_ia(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF) {
    let f = fonts();
    let (p, m) = (ia_atual().0, ia_atual().1);
    let modelos = ia_modelos(p);
    // o modelo guardado que não é desta IA aparece como o padrão
    let nome_m = modelos.iter().find(|x| x.0 == m).map(|x| x.1.clone()).unwrap_or_else(|| if modelos.first().is_some_and(|x| x.0.is_empty()) { tr("Padrão") } else { modelos.first().map(|x| x.1.clone()).unwrap_or_default() });
    let rotulos = [(if p == 0 { tr("Nenhuma IA") } else { nome_ia(p) }, HitId::IaProvPill, "sparkles"), (nome_m, HitId::IaModPill, "cpu")];
    let mut x = r.right;
    for (i, (t, id, simb)) in rotulos.iter().enumerate().rev() {
        let w = largura_texto(t, &f.sub) + if i == 0 { 46.0 } else { 30.0 };
        let q = rf(x - w, r.top, x, r.bottom);
        let h = hq(*id, 0);
        let aberto = menu_ia().qual == i as u8 + 1;
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if aberto { 0.16 } else { 0.07 + 0.06 * h.min(1.0) })));
        dc.FillRoundedRectangle(&comum::rr(q, 12.0, 12.0), br);
        let mut tx = q.left + 12.0;
        if i == 0 {
            sym(dc, br, simb, around(q.left + 15.0, (q.top + q.bottom) / 2.0, 12.0, 12.0), acc());
            tx = q.left + 27.0;
        }
        text(dc, br, t, &f.sub, rf(tx, q.top, q.right - 18.0, q.bottom), WHITE);
        sym(dc, br, "chevron.down", around(q.right - 11.0, (q.top + q.bottom) / 2.0 + 0.5, 8.0, 5.0), GRAY);
        add_hit(*id, q, 0);
        if aberto {
            menu_ia().ancora = q;
        }
        x = q.left - 6.0;
    }
}
/// a lista aberta, por cima de tudo
unsafe fn px_menu_ia(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush) {
    let mi = menu_ia();
    if mi.qual == 0 {
        return;
    }
    let f = fonts();
    let (p, m) = ia_atual();
    let itens: Vec<(String, bool)> = if mi.qual == 1 {
        ia_provedores().into_iter().map(|q| (nome_ia(q), q == p)).collect()
    } else {
        let ms = ia_modelos(p);
        let m_ok = ms.iter().any(|x| x.0 == m);
        ms.iter().enumerate().map(|(i, x)| (x.1.clone(), x.0 == m || (!m_ok && i == 0))).collect()
    };
    let e = surge(K_BOLHA ^ 0x5E1E ^ mi.qual as u64);
    let a = mi.ancora;
    let w = itens.iter().map(|x| largura_texto(&x.0, &f.sub)).fold(120.0f32, f32::max) + 44.0;
    let (rh, pad) = (26.0, 6.0);
    let h = itens.len().max(1) as f32 * rh + 2.0 * pad;
    let caixa = rf(a.right - w, a.bottom + 6.0, a.right, a.bottom + 6.0 + h);
    let mut old = Default::default();
    dc.GetTransform(&mut old);
    let k = 0.9 + 0.1 * e;
    dc.SetTransform(&mat::mul(&mat::scale(k, k, caixa.right, caixa.top), &old));
    br.SetColor(&tinta(&col(0.11, 0.11, 0.14, 1.0)));
    dc.FillRoundedRectangle(&comum::rr(caixa, 12.0, 12.0), br);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.12)));
    dc.DrawRoundedRectangle(&comum::rr(caixa, 12.0, 12.0), br, 0.8, None);
    if itens.is_empty() {
        text(dc, br, &tr("Nenhuma IA configurada"), &f.small_c, rf(caixa.left, caixa.top, caixa.right, caixa.bottom), GRAY);
    }
    for (i, (t, on)) in itens.iter().enumerate() {
        let r = rf(caixa.left + 4.0, caixa.top + pad + i as f32 * rh, caixa.right - 4.0, caixa.top + pad + (i + 1) as f32 * rh);
        let q = hq(HitId::IaMenu, i as i32);
        if q > 0.01 {
            br.SetColor(&tinta(&alfa(acc(), 0.55 * q.min(1.0))));
            dc.FillRoundedRectangle(&comum::rr(r, 7.0, 7.0), br);
        }
        if *on {
            sym(dc, br, "checkmark", around(r.left + 13.0, (r.top + r.bottom) / 2.0, 10.0, 9.0), WHITE);
        }
        text(dc, br, t, &f.sub, rf(r.left + 26.0, r.top, r.right - 6.0, r.bottom), WHITE);
        add_hit(HitId::IaMenu, r, i as i32);
    }
    dc.SetTransform(&old);
}
/// clicou numa pílula (abre/fecha a lista) ou num item da lista
fn px_ia_clique(id: HitId, arg: i32) {
    let mi = menu_ia();
    match id {
        HitId::IaProvPill => mi.qual = if mi.qual == 1 { 0 } else { 1 },
        HitId::IaModPill => mi.qual = if mi.qual == 2 { 0 } else { 2 },
        HitId::IaMenu => {
            let i = arg.max(0) as usize;
            if s().foto.is_some() {
                mi.qual = 0;
                return;
            }
            if mi.qual == 1 {
                if let Some(&p) = ia_provedores().get(i) {
                    shell::set_setting("siri_provedor", &p.to_string());
                    // o modelo padrão da IA nova
                    let m = ia_modelos(p).first().map(|x| x.0.clone()).unwrap_or_default();
                    shell::set_setting("siri_modelo", &m);
                    log!("ilha: IA trocada para {} ({})", nome_ia(p), if m.is_empty() { "padrão".to_string() } else { m });
                }
            } else if let Some((m, _)) = ia_modelos(ia_atual().0).get(i) {
                shell::set_setting("siri_modelo", m);
                log!("ilha: modelo trocado para {}", if m.is_empty() { "o padrão" } else { m });
            }
            mi.qual = 0;
        }
        _ => mi.qual = 0,
    }
    start_frames();
}
/// fecha a lista (clique em qualquer outro lugar)
fn px_ia_fecha_menu() {
    MENU_IA.get().as_mut().map(|m| m.qual = 0);
}
