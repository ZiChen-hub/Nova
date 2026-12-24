// ---- "Entender a fala" nos Ajustes da própria Ilha (pedido de 02/12/2026: "colocar essa opção de ajustes na própria
// Ilha"): quem transcreve (o mesmo ajuste ilha_ia_ouvir do app Ajustes), o modelo do Whisper com baixar/cancelar/remover
// e o progresso, e colar a chave do Groq. Incluído no ilha_painel.rs.

const AJ_OUVIR: [(&str, &str); 5] = [("auto", "Automático"), ("whisper", "Whisper (no PC)"), ("groq", "Groq"), ("openai", "OpenAI"), ("windows", "Windows")];

/// desenha o bloco a partir de y; devolve o y do fim
unsafe fn aj_ouvir(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF, mut y: f32) -> f32 {
    use comum::whisper as wh;
    use std::sync::atomic::Ordering;
    let f = fonts();
    text(dc, br, &tr("Entender a fala"), &f.small, rf(ca.left + 2.0, y, ca.right, y + 14.0), GRAY);
    y += 20.0;
    // quem transcreve
    let (fh, fg) = (28.0, 8.0);
    let atual = shell::setting("ilha_ia_ouvir", "auto");
    let mut x = ca.left;
    for (i, (k, nome)) in AJ_OUVIR.iter().enumerate() {
        let nm = tr(nome);
        let w = largura_texto(&nm, &f.sub) + 42.0;
        if x + w > ca.right {
            x = ca.left;
            y += fh + fg;
        }
        let simb = ["sparkles", "desktopcomputer", "globe", "globe", "microphone.fill"][i];
        ficha(dc, br, rf(x, y, x + w, y + fh), simb, &nm, atual == *k, HitId::AjOuvir, i as i32, hexcor(0x0a84ff, 1.0));
        x += w + fg;
    }
    y += fh + 8.0;
    // a conversa contínua (02/12/2026): volta a ouvir depois de responder
    let cont = shell::setting("ilha_ia_continuo", "0") == "1";
    let nm = tr("Conversa contínua");
    let w = largura_texto(&nm, &f.sub) + 42.0;
    ficha(dc, br, rf(ca.left, y, ca.left + w, y + fh), "arrow.counterclockwise", &nm, cont, HitId::AjOuvir, 100, hexcor(0x34c759, 1.0));
    text(dc, br, &tr("Depois de responder, volta a ouvir. Para com um silêncio ou \"pode parar\"."), &f.small, rf(ca.left + w + 10.0, y, ca.right, y + fh), GRAY);
    y += fh + 8.0;
    // interromper falando por cima (ligado) e o modo agente (desligado, com aviso)
    for (arg, chave_, pad, nome, simb, nota, cor) in [
        (101, "ilha_ia_interromper", "1", "Interromper falando", "waveform", "Fale por cima da resposta e ela se cala e ouve você.", 0x0a84ff),
        (102, "ilha_ia_agente", "0", "Modo agente", "desktopcomputer", "Claude Code/Codex podem rodar comandos e mexer em arquivos no PC. Antes de algo destrutivo, perguntam.", 0xff9f0a),
    ] {
        let on = shell::setting(chave_, pad) == "1";
        let nm = tr(nome);
        let w = largura_texto(&nm, &f.sub) + 42.0;
        ficha(dc, br, rf(ca.left, y, ca.left + w, y + fh), simb, &nm, on, HitId::AjOuvir, arg, hexcor(cor, 1.0));
        text(dc, br, &tr(nota), &f.small, rf(ca.left + w + 10.0, y, ca.right, y + fh), if arg == 102 && on { ORANGE } else { GRAY });
        y += fh + 8.0;
    }
    y += 4.0;
    // o nível de permissão do assistente (completo → limitado → só leitura): vale na hora, para todas as ferramentas
    let perm = crate::permissoes::nivel();
    let nm = format!("{}: {}", tr("Permissões"), tr(perm.rotulo()));
    let w = largura_texto(&nm, &f.sub) + 42.0;
    let restrito = perm != crate::permissoes::Nivel::Completo;
    ficha(dc, br, rf(ca.left, y, ca.left + w, y + fh), "lock.shield", &nm, restrito, HitId::AjOuvir, 103, hexcor(if restrito { 0xff9f0a } else { 0x0a84ff }, 1.0));
    text(dc, br, &tr("Só leitura: apenas olha a tela. Limitado: age na tela, sem scripts nem comandos."), &f.small, rf(ca.left + w + 10.0, y, ca.right, y + fh), if restrito { ORANGE } else { GRAY });
    y += fh + 8.0;
    if atual == "windows" {
        return y;
    }
    // o Whisper: o modelo e o estado
    let mid = shell::setting("ilha_whisper_modelo", wh::modelo_padrao());
    let r = rf(ca.left, y, ca.right, y + 92.0);
    cartao(dc, br, r, 14.0, false);
    quadradinho(dc, br, rf(r.left + 12.0, r.top + 12.0, r.left + 34.0, r.top + 34.0), (0x34c759, 0x1fae5c), "waveform");
    text(dc, br, &tr("Whisper no PC"), &f.title, rf(r.left + 44.0, r.top + 10.0, r.right - 140.0, r.top + 28.0), WHITE);
    let fase = wh::FASE.load(Ordering::SeqCst);
    let baixando = matches!(fase, 1 | 2);
    let pronto = wh::pronto(&mid);
    let estado = if baixando {
        let (fe, to) = (wh::FEITO.load(Ordering::Relaxed), wh::TOTAL.load(Ordering::Relaxed).max(1));
        if fase == 2 { tr("Conferindo o arquivo baixado…") } else { format!("{} {}% · {:.0} / {:.0} MB", tr("Baixando o Whisper…"), fe * 100 / to, fe as f64 / 1e6, to as f64 / 1e6) }
    } else if pronto {
        let gpu = if wh::motores().iter().any(|m| m.0 == "cuda") { tr("na placa de vídeo (CUDA)") } else { tr("no processador") };
        format!("{} {gpu}", tr("Instalado · roda"))
    } else if fase == 3 {
        format!("{} {}", tr("O download parou:"), tr(&wh::ERRO.lock().unwrap().clone()))
    } else {
        format!("{} · {:.0} MB", tr("Não instalado"), wh::falta_baixar(&mid) as f64 / 1e6)
    };
    text(dc, br, &estado, &f.small, rf(r.left + 44.0, r.top + 28.0, r.right - 140.0, r.top + 44.0), if fase == 3 { col(1.0, 0.6, 0.45, 1.0) } else { GRAY });
    if baixando {
        let (fe, to) = (wh::FEITO.load(Ordering::Relaxed), wh::TOTAL.load(Ordering::Relaxed).max(1));
        let b = rf(r.left + 44.0, r.top + 47.0, r.right - 140.0, r.top + 50.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.12)));
        dc.FillRoundedRectangle(&comum::rr(b, 1.5, 1.5), br);
        br.SetColor(&acc());
        dc.FillRoundedRectangle(&comum::rr(rf(b.left, b.top, b.left + (b.right - b.left) * (fe as f32 / to as f32).clamp(0.0, 1.0), b.bottom), 1.5, 1.5), br);
        start_frames();
    }
    // o botão: Baixar / Cancelar / Remover
    let (rot, destaque) = if baixando { (tr("Cancelar"), false) } else if pronto { (tr("Remover"), false) } else { (tr("Baixar"), true) };
    let bw = largura_texto(&rot, &f.sub) + 28.0;
    let b = rf(r.right - 12.0 - bw, r.top + 12.0, r.right - 12.0, r.top + 38.0);
    let q = hq(HitId::AjWhisper, 0);
    br.SetColor(&if destaque { alfa(acc(), 0.9 + 0.1 * q.min(1.0)) } else { tinta(&col(1.0, 1.0, 1.0, 0.10 + 0.06 * q.min(1.0))) });
    dc.FillRoundedRectangle(&comum::rr(b, 13.0, 13.0), br);
    let antes = luz_pausa(LUZ.load(std::sync::atomic::Ordering::Relaxed) && !destaque);
    text(dc, br, &rot, &f.sub_c, b, WHITE);
    luz_pausa(antes);
    add_hit(HitId::AjWhisper, b, 0);
    // os modelos
    let mut x = r.left + 12.0;
    let my = r.top + 58.0;
    for (i, m) in wh::MODELOS.iter().enumerate() {
        let nm = format!("{} · {:.1} GB", tr(m.nome).split(" (").next().unwrap_or(""), m.bytes as f64 / 1e9);
        let w = largura_texto(&nm, &f.small) + 22.0;
        let mr = rf(x, my, x + w, my + 24.0);
        let on = m.id == mid;
        let qm = hq(HitId::AjWModelo, i as i32);
        br.SetColor(&if on { alfa(acc(), 0.85) } else { tinta(&col(1.0, 1.0, 1.0, 0.06 + 0.05 * qm.min(1.0))) });
        dc.FillRoundedRectangle(&comum::rr(mr, 12.0, 12.0), br);
        let antes = luz_pausa(LUZ.load(std::sync::atomic::Ordering::Relaxed) && !on);
        text(dc, br, &nm, &f.small_c, mr, if on { WHITE } else { GRAY });
        luz_pausa(antes);
        add_hit(HitId::AjWModelo, mr, i as i32);
        x += w + 6.0;
    }
    y = r.bottom + 10.0;
    // a chave do Groq
    let r = rf(ca.left, y, ca.right, y + 48.0);
    cartao(dc, br, r, 14.0, false);
    quadradinho(dc, br, rf(r.left + 12.0, r.top + 13.0, r.left + 34.0, r.top + 35.0), (0xff8a3d, 0xf55036), "globe");
    text(dc, br, &tr("Chave do Groq"), &f.title, rf(r.left + 44.0, r.top + 6.0, r.right - 140.0, r.top + 24.0), WHITE);
    let k = comum::siri::le_chave(crate::voz::CHAVE_GROQ);
    let sub = if k.is_empty() { tr("Grátis em console.groq.com (API Keys); copie e aperte Colar") } else { comum::siri::chave_mascarada(&k) };
    drop(k);
    text(dc, br, &sub, &f.small, rf(r.left + 44.0, r.top + 24.0, r.right - 140.0, r.top + 40.0), GRAY);
    let rot = tr("Colar chave");
    let bw = largura_texto(&rot, &f.sub) + 28.0;
    let b = rf(r.right - 12.0 - bw, r.top + 11.0, r.right - 12.0, r.top + 37.0);
    let q = hq(HitId::AjGroq, 0);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.10 + 0.06 * q.min(1.0))));
    dc.FillRoundedRectangle(&comum::rr(b, 13.0, 13.0), br);
    text(dc, br, &rot, &f.sub_c, b, WHITE);
    add_hit(HitId::AjGroq, b, 0);
    r.bottom + 10.0
}
fn aj_ouvir_clique(id: HitId, arg: i32) {
    use comum::whisper as wh;
    use std::sync::atomic::Ordering;
    if s().foto.is_some() {
        return;
    }
    match id {
        HitId::AjOuvir if arg == 101 || arg == 102 => {
            let (k, pad) = if arg == 101 { ("ilha_ia_interromper", "1") } else { ("ilha_ia_agente", "0") };
            let on = shell::setting(k, pad) == "1";
            shell::set_setting(k, if on { "0" } else { "1" });
            log!("ilha: {k} = {}", if on { "0" } else { "1" });
        }
        HitId::AjOuvir if arg == 103 => {
            let n = crate::permissoes::proximo();
            shell::set_setting("ilha_ia_perm", n.codigo());
            log!("ilha: permissões = {}", n.codigo());
        }
        HitId::AjOuvir if arg == 100 => {
            let on = shell::setting("ilha_ia_continuo", "0") == "1";
            shell::set_setting("ilha_ia_continuo", if on { "0" } else { "1" });
            log!("ilha: conversa contínua {}", if on { "desligada" } else { "ligada" });
        }
        HitId::AjOuvir => {
            if let Some((k, _)) = AJ_OUVIR.get(arg.max(0) as usize) {
                shell::set_setting("ilha_ia_ouvir", k);
                log!("ilha: entender a fala = {k}");
            }
        }
        HitId::AjWModelo => {
            if let Some(m) = wh::MODELOS.get(arg.max(0) as usize) {
                if !matches!(wh::FASE.load(Ordering::SeqCst), 1 | 2) {
                    shell::set_setting("ilha_whisper_modelo", m.id);
                }
            }
        }
        HitId::AjWhisper => {
            let mid = shell::setting("ilha_whisper_modelo", wh::modelo_padrao());
            if matches!(wh::FASE.load(Ordering::SeqCst), 1 | 2) {
                wh::CANCELA.store(true, Ordering::SeqCst);
            } else if wh::pronto(&mid) {
                crate::voz::whisper_fecha();
                wh::remove_modelo(&mid);
                log!("ilha: modelo do Whisper {mid} removido");
            } else {
                log!("ilha: baixando o Whisper ({mid})");
                wh::baixa(&mid, || {});
            }
        }
        HitId::AjGroq => {
            let t = ler_area_transf(s().wnd).trim().to_string();
            if !t.is_empty() && t.len() < 200 && !t.contains(char::is_whitespace) {
                comum::siri::grava_chave(crate::voz::CHAVE_GROQ, &t);
                log!("ilha: chave do Groq colada");
            }
        }
        _ => {}
    }
    start_frames();
}
