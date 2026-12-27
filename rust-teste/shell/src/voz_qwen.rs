// ---- Qwen3-TTS (阿里云百炼 qwen3-tts-flash): 国内直连、自然中文语音。复用「实时全双工会话」里填写的 Qwen Key
// 与业务空间 ID；SSE 流式返回 24 kHz PCM16 片段，边收边播（与 Azure/Fish 相同的 waveOut 路径）。
fn fala_qwen(texto: &str, voz: &str, gen: i32) -> bool {
    if gen != FALA_GEN.load(Ordering::SeqCst) {
        return true;
    }
    let chave = siri::le_chave_live_de("qwen");
    if chave.trim().is_empty() {
        log!("voz: qwen tts sem chave (cole a chave Qwen em Siri 与 Jarvis > 实时全双工会话)");
        return false;
    }
    let ws = shell::setting("ilha_live_workspace", "");
    let host = if ws.trim().is_empty() { "dashscope.aliyuncs.com".to_string() } else { format!("{}.cn-beijing.maas.aliyuncs.com", ws.trim()) };
    let voz: String = if voz.trim().is_empty() { "Cherry".to_string() } else { voz.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect() };
    let voz = if voz.is_empty() { "Cherry".to_string() } else { voz };
    let corpo = format!(
        "{{\"model\":\"qwen3-tts-flash\",\"input\":{{\"text\":{},\"voice\":\"{}\",\"language_type\":\"Auto\"}}}}",
        siri::jstr(texto),
        voz
    );
    let cab = format!("Authorization: Bearer {}\r\nContent-Type: application/json\r\nX-DashScope-SSE: enable\r\nUser-Agent: Nova\r\n", chave.trim());
    drop(chave);
    let t0 = agora();
    let mut sse: Vec<u8> = Vec::new();
    let mut tocou = false;
    let mut parar = false;
    let mut erro: Vec<u8> = Vec::new();
    let st = http_aos_pedacos_em(&host, 443, "/api/v1/services/aigc/multimodal-generation/generation", &cab, corpo.as_bytes(), &mut |d: &[u8]| {
        sse.extend_from_slice(d);
        loop {
            let pos = sse.windows(2).position(|w| w == b"\n\n");
            let Some(pos) = pos else { break };
            let evento: Vec<u8> = sse.drain(..pos + 2).collect();
            let txt = String::from_utf8_lossy(&evento);
            for linha in txt.lines() {
                let Some(js) = linha.trim().strip_prefix("data:") else { continue };
                let js = js.trim();
                if js.is_empty() {
                    continue;
                }
                if let Some((b64, _)) = siri::jle(js, "data", 0) {
                    if !b64.is_empty() {
                        let pcm = de_base64(&b64);
                        if gen == FALA_GEN.load(Ordering::SeqCst) && !pcm.is_empty() && wo_toca_taxa(&pcm[..pcm.len() & !1], gen, 24000) {
                            if !tocou {
                                log!("voz: qwen tts começou a falar em {} ms", agora() - t0);
                            }
                            tocou = true;
                            let fim_wo = WO.lock().unwrap().fim;
                            FALA_FIM.store(fim_wo.max(agora() + 30000), Ordering::SeqCst);
                        }
                    }
                } else if js.contains("\"code\"") && !js.contains("\"code\":\"\"") {
                    log!("voz: qwen tts erro: {}", js.chars().take(240).collect::<String>());
                }
            }
        }
        !parar && gen == FALA_GEN.load(Ordering::SeqCst)
    }, &mut erro);
    if gen != FALA_GEN.load(Ordering::SeqCst) {
        return true;
    }
    if !tocou {
        let e = String::from_utf8_lossy(&erro).chars().take(160).collect::<String>();
        let m = if st == 0 { tr("sem conexão") } else { format!("HTTP {st} {e}") };
        log!("voz: qwen tts não falou ({m})");
        nao_falou("qwen", &m);
        FALA_FIM.store(0, Ordering::SeqCst);
        return false;
    }
    parar = true;
    let _ = parar;
    FALA_FIM.store(WO.lock().unwrap().fim + 250, Ordering::SeqCst);
    log!("voz: qwen tts terminou de receber em {} ms", agora() - t0);
    true
}
