// ---- a voz do Edge Neural (Microsoft Edge "Read Aloud"), grátis e sem chave (v2, 2026-12):
// fala pelo WebSocket do serviço de leitura do Edge (vozes neurais como zh-CN-YunxiNeural/en-GB-OliverNeural), recebe o
// MP3 inteiro (24 kHz, 48 kbps) e toca pelo MCI. O token Sec-MS-GEC v2 é derivado do relógio e do token público do Edge
// (o mesmo algoritmo do edge-tts, em Python; ver drm.py: SHA-256 modificado + CS64). Falhou (sem internet, serviço
// mudou, token recusado): quem chamou cai na voz do Windows. Incluído no voz.rs.

const EDGE_TRUSTED: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const EDGE_VERSION: &str = "2-143.0.3650.75";
const EDGE_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0";

// ---- token Sec-MS-GEC v2 (tradução fiel do drm.py do edge-tts)
const E_INITIAL: [u32; 8] = [0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19];
const E_STATE: [u32; 8] = [0xFD9FBEA2, 0x91243CE7, 0xBE499094, 0xCD2E1E0A, 0x6C006F49, 0x04BD35AB, 0xFEB0A7E4, 0x03EFFBD2];
const E_SCHEDULE: [u32; 14] = [
    0xEB24BF9E, 0x1558691F, 0xA0C09EE2, 0x0CFA32BA, 0xA622EE8C, 0xD1DD9491, 0xC0DD25A0, 0xF9E70AB6, 0xF0C31573, 0x7058CE4E, 0x7188E606, 0x00E5AB33,
    0xD258B060, 0x72766564,
];
const E_ROUND: [u32; 64] = [
    0x428A2F98, 0x71374491, 0xB5C0FBCF, 0xE9B5DBA5, 0x3956C25B, 0x59F111F1, 0x923F82A4, 0xAB1C5ED5, 0xD807AA98, 0x12835B01, 0x243185BE, 0x550C7DC3, 0x72BE5D74, 0x80DEB1FE,
    0x9BDC06A7, 0xC19BF174, 0xE49B69C1, 0xEFBE4786, 0x0FC19DC6, 0x240CA1CC, 0x2DE92C6F, 0x4A7484AA, 0x5CB0A9DC, 0x76F988DA, 0x983E5152, 0xA831C66D, 0xB00327C8, 0xBF597FC7,
    0xC6E00BF3, 0xD5A79147, 0x06CA6351, 0x14292967, 0x27B70A85, 0x2E1B2138, 0x4D2C6DFC, 0x53380D13, 0x650A7354, 0x766A0ABB, 0x81C2C92E, 0x92722C85, 0xA2BFE8A1, 0xA81A664B,
    0xC24B8B70, 0xC76C51A3, 0xD192E819, 0xD6990624, 0xF40E3585, 0x106AA070, 0x19A4C116, 0x1E376C08, 0x2748774C, 0x34B0BCB5, 0x391C0CB3, 0x4ED8AA4A, 0x5B9CCA4F, 0x682E6FF3,
    0x748F82EE, 0x78A5636F, 0x84C87814, 0x8CC70208, 0x90BEFFFA, 0xA4506CEB, 0xBEF9A3F7, 0xC67178F2,
];
const E_ADJ: u32 = 0xC9DC06A7;
const E_SIGMA0_ADJ: u32 = 0x059C0B80;
const E_SIGMA1_ADJ: u32 = 0x000B92C0;
const E_COEFS: [(u32, u32); 14] = [
    (0xE82E91B1, 0xB32700D0),
    (0x44DE24C6, 0x88DFF51D),
    (0x3BEB65BC, 0x29514038),
    (0xC89C5933, 0xB328CBDF),
    (0x8D1EC211, 0xD405B4D5),
    (0x314EF5D5, 0x26E55F3C),
    (0xE92491B1, 0x607801C6),
    (0xF0A5B9D5, 0x82B2C1FB),
    (0x06064CF3, 0xFA51A3DA),
    (0xDA79FA60, 0x207CC464),
    (0xBED20560, 0x3C3C74F3),
    (0x89F9C9F8, 0xD2D14B61),
    (0x35FA38C6, 0xBB04A2C1),
    (0xCB49E3C6, 0xC5626167),
];
const E_FACTOR: u32 = 0x82893933;
const E_ADJ0: u32 = 0xF2F90B1A;
const E_ADJ1: u32 = 0x0B1A0000;

fn e_rol16(v: u32) -> u32 {
    v.rotate_left(16)
}
fn e_sigma0(v: u32) -> u32 {
    (v >> 7) ^ (v << 25) ^ (v >> 18) ^ (v << 14) ^ (v >> 3)
}
fn e_sigma1(v: u32) -> u32 {
    (v >> 17) ^ (v << 15) ^ (v >> 19) ^ (v << 13) ^ (v >> 10)
}
fn e_rounds(state: [u32; 8], words: &[u32], first_round: usize) -> [u32; 8] {
    let mut a = state[0];
    let mut b = state[1];
    let mut c = state[2];
    let mut d = state[3];
    let mut e = state[4];
    let mut f = state[5];
    let mut g = state[6];
    let mut h = state[7];
    let mut constants = E_ROUND;
    if first_round == 14 {
        constants[14] = E_ADJ;
    }
    for i in first_round..64 {
        let t1 = h
            .wrapping_add(e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25))
            .wrapping_add(g ^ (e & (f ^ g)))
            .wrapping_add(constants[i])
            .wrapping_add(words[i]);
        let t2 = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22)).wrapping_add((a & b) | (c & (a | b)));
        let na = t1.wrapping_add(t2);
        let ne = d.wrapping_add(t1);
        h = g;
        g = f;
        f = e;
        e = ne;
        d = c;
        c = b;
        b = a;
        a = na;
    }
    [a, b, c, d, e, f, g, h]
}
fn e_expand(words: &mut Vec<u32>, first: usize) {
    for i in first..64 {
        let x = words[i - 2];
        let y = words[i - 15];
        let s1 = (x >> 17) ^ (x << 15) ^ (x >> 19) ^ (x << 13) ^ (x >> 10);
        let s0 = (y >> 7) ^ (y << 25) ^ (y >> 18) ^ (y << 14) ^ (y >> 3);
        let v = s1.wrapping_add(words[i - 7]).wrapping_add(s0).wrapping_add(words[i - 16]);
        words.push(v);
    }
}
fn e_sha256_init(data: &[u8]) -> [u32; 8] {
    let mut w: Vec<u32> = vec![0; 14];
    w.push(u32::from_be_bytes([0, data[0], data[1], data[2]]));
    w.push(u32::from_be_bytes([data[3], data[4], data[5], data[6]]));
    for index in 16..30 {
        let mut value = E_SCHEDULE[index - 16];
        if index - 2 >= 14 {
            let s = e_sigma1(w[index - 2]);
            value = value.wrapping_add(if index == 16 { s ^ E_SIGMA1_ADJ } else { s });
        }
        if index - 7 >= 14 {
            value = value.wrapping_add(w[index - 7]);
        }
        if index - 15 >= 14 {
            let s = e_sigma0(w[index - 15]);
            value = value.wrapping_add(if index == 29 { s ^ E_SIGMA0_ADJ } else { s });
        }
        w.push(value);
    }
    let extra = e_sigma1(w[28])
        .wrapping_add(w[23])
        .wrapping_add(e_sigma0(w[15]))
        .wrapping_add(w[14])
        .wrapping_add(E_ADJ)
        .wrapping_sub(E_ROUND[14]);
    w.push(extra);
    e_expand(&mut w, 31);
    let working = e_rounds(E_STATE, &w, 14);
    let mut out = [0u32; 8];
    for i in 0..8 {
        out[i] = E_INITIAL[i].wrapping_add(working[i]);
    }
    out
}
fn e_sha256_digest(data: &[u8]) -> [u8; 32] {
    let length = 57usize + data.len();
    let mut padded: Vec<u8> = data[7..].to_vec();
    padded.push(0x80);
    let zeros = (55isize - length as isize).rem_euclid(64) as usize;
    padded.extend(std::iter::repeat(0u8).take(zeros));
    padded.extend_from_slice(&((length as u64) * 8).to_be_bytes());
    let mut state = e_sha256_init(&data[..7]);
    for chunk in padded.chunks_exact(64) {
        let mut w: Vec<u32> = chunk.chunks_exact(4).map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]])).collect();
        e_expand(&mut w, 16);
        let working = e_rounds(state, &w, 0);
        for i in 0..8 {
            state[i] = state[i].wrapping_add(working[i]);
        }
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i * 4..i * 4 + 4].copy_from_slice(&state[i].to_be_bytes());
    }
    out
}
fn e_cs64(data: &[u8], digest: &[u8; 32]) -> (u32, u32) {
    let key_a = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) | 1;
    let key_b = u32::from_le_bytes([digest[4], digest[5], digest[6], digest[7]]) | 1;
    let factors = [key_a.wrapping_mul(E_FACTOR), key_b.wrapping_mul(E_FACTOR)];
    let mut terms: Vec<u32> = E_COEFS.iter().enumerate().map(|(i, c)| c.0.wrapping_mul(factors[i % 2])).collect();
    let mut offsets: Vec<u32> = E_COEFS.iter().map(|c| c.1).collect();
    let mut bytes: Vec<u8> = Vec::with_capacity(data.len() + 1);
    bytes.push(0);
    bytes.extend_from_slice(data);
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
    let mut words: Vec<u32> = bytes.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if words.len() % 2 == 1 {
        words.push(0);
    }
    for (index, &word) in words.iter().enumerate() {
        let mut term = word.wrapping_mul(if index % 2 == 0 { key_a } else { key_b });
        let mut offset = e_rol16(word).wrapping_mul(if index % 2 == 0 { 0xEF0569FB } else { 0xC31713DB });
        if index == 0 {
            term = term.wrapping_add(E_ADJ0.wrapping_mul(factors[0]));
            offset = offset.wrapping_add(E_ADJ1);
        }
        terms.push(term);
        offsets.push(offset);
    }
    let (mut swap_acc, mut swap_last, mut state, mut acc) = (0u32, 0u32, 0u32, 0u32);
    let mut i = 0;
    while i < terms.len() {
        let (x, y) = (terms[i], terms[i + 1]);
        let t = e_rol16(offsets[i].wrapping_add(x));
        let q = t.wrapping_mul(0x76F50F34);
        swap_acc = swap_acc.wrapping_add(e_rol16(q).wrapping_mul(0xC3EFEA97).wrapping_add(q));
        let t = e_rol16(offsets[i + 1].wrapping_add(y));
        let q = t.wrapping_mul(0x1881CE3C);
        swap_last = e_rol16(q).wrapping_mul(0x35BD1EC9).wrapping_add(q);
        swap_acc = swap_acc.wrapping_add(swap_last);

        state = state.wrapping_mul(key_a).wrapping_add(x);
        state = e_rol16(state).wrapping_mul(0xCF98B111);
        state = e_rol16(state).wrapping_mul(0x87085B9F);
        state = e_rol16(state).wrapping_mul(0x12CEB96D);
        state = e_rol16(state).wrapping_mul(0x257E1D83);
        acc = acc.wrapping_add(state);
        let mut t = state.wrapping_mul(key_b).wrapping_add(y);
        t = e_rol16(t).wrapping_mul(0xA27416F5);
        t = e_rol16(t).wrapping_mul(0xD38396FF);
        state = e_rol16(e_rol16(t).wrapping_mul(0x7C932B89)).wrapping_mul(0xBFA49F69);
        acc = acc.wrapping_add(state);
        i += 2;
    }
    (swap_last ^ state, swap_acc ^ acc)
}
fn e_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02X}", b));
    }
    s
}
fn e_token_hash(data: &[u8]) -> (String, String) {
    let digest = e_sha256_digest(data);
    let (a, b) = e_cs64(data, &digest);
    let mut cs = Vec::with_capacity(8);
    cs.extend_from_slice(&a.to_le_bytes());
    cs.extend_from_slice(&b.to_le_bytes());
    (e_hex(&cs), e_hex(&digest))
}
/// o Sec-MS-GEC v2 para o instante Unix `unix` (segundos)
fn e_sec_ms_gec(unix: i64) -> String {
    let mut ticks = unix + 11644473600;
    ticks -= ticks.rem_euclid(300);
    let ticks = ticks * 10_000_000;
    let data = format!("{ticks}{EDGE_TRUSTED}");
    let (cs, sha) = e_token_hash(data.as_bytes());
    format!("{cs}-{sha}")
}
fn e_agora_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
/// confere o algoritmo contra um vetor conhecido (usado no --teste-falar=edge)
pub fn edge_token_autoteste() -> bool {
    e_sec_ms_gec(1798000000) == "E34A083DE9C21528-206EE26E9122C0E7BCAC71A0308AF76C228639BE8FC3CF947FB2F5A7D6D73292"
}

// ---- identificadores
fn e_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let x = t ^ N.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("{:016X}{:016X}", x, x.rotate_left(29) ^ 0xA5A5_A5A5_A5A5_A5A5)
}
/// "Tue Dec 23 2026 05:55:47 GMT+0000 (Coordinated Universal Time)"
fn e_data() -> String {
    let secs = e_agora_unix();
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    let (hh, mm, ss) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    let wd = (days + 4).rem_euclid(7) as usize;
    const WD: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MO: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {:02} {:04} {:02}:{:02}:{:02} GMT+0000 (Coordinated Universal Time)", WD[wd], MO[(m - 1).clamp(0, 11) as usize], d, y, hh, mm, ss)
}

// ---- WebSocket mínimo pelo WinHTTP (o mesmo do novalive/ws.rs, sem dependência nova)
struct EdgeWs {
    sock: *mut std::ffi::c_void,
}
unsafe impl Send for EdgeWs {}
fn e_wsz(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
impl EdgeWs {
    fn conectar(url: &str, cabecalhos: &str) -> std::result::Result<Self, String> {
        use comum::windows::Win32::Networking::WinHttp::*;
        let resto = url.strip_prefix("wss://").ok_or("endereço sem wss://")?;
        let (host, caminho) = match resto.find('/') {
            Some(i) => (&resto[..i], &resto[i..]),
            None => return Err("endereço sem caminho".into()),
        };
        unsafe {
            let sessao = WinHttpOpen(
                comum::windows::core::PCWSTR(e_wsz("Nova-Voz-Edge").as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                comum::windows::core::PCWSTR::null(),
                comum::windows::core::PCWSTR::null(),
                0,
            );
            if sessao.is_null() {
                return Err("WinHttpOpen falhou".into());
            }
            let _ = WinHttpSetTimeouts(sessao, 12000, 12000, 15000, 15000);
            let hw = e_wsz(host);
            let conexao = WinHttpConnect(sessao, comum::windows::core::PCWSTR(hw.as_ptr()), 443, 0);
            if conexao.is_null() {
                let _ = WinHttpCloseHandle(sessao);
                return Err(format!("não alcançou {host}"));
            }
            let cw = e_wsz(caminho);
            let pedido = WinHttpOpenRequest(
                conexao,
                comum::windows::core::PCWSTR(e_wsz("GET").as_ptr()),
                comum::windows::core::PCWSTR(cw.as_ptr()),
                comum::windows::core::PCWSTR::null(),
                comum::windows::core::PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            );
            if pedido.is_null() {
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                return Err("WinHttpOpenRequest falhou".into());
            }
            if WinHttpSetOption(Some(pedido as *const std::ffi::c_void), WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, None).is_err() {
                let _ = WinHttpCloseHandle(pedido);
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                return Err("este Windows não aceita WebSocket".into());
            }
            let cab = format!("{}\r\n", cabecalhos.trim_end());
            let cab_w: Vec<u16> = cab.encode_utf16().collect();
            if WinHttpSendRequest(pedido, Some(&cab_w), None, 0, 0, 0).is_err() {
                let _ = WinHttpCloseHandle(pedido);
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                return Err("falha ao abrir o pedido".into());
            }
            if WinHttpReceiveResponse(pedido, std::ptr::null_mut()).is_err() {
                let _ = WinHttpCloseHandle(pedido);
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                return Err("o serviço recusou a conexão".into());
            }
            let sock = WinHttpWebSocketCompleteUpgrade(pedido, 0);
            let _ = WinHttpCloseHandle(pedido);
            let _ = WinHttpCloseHandle(conexao);
            let _ = WinHttpCloseHandle(sessao);
            if sock.is_null() {
                return Err("o upgrade do WebSocket foi recusado".into());
            }
            let ms: u32 = 15;
            let _ = WinHttpSetOption(Some(sock as *const std::ffi::c_void), 118, Some(&ms.to_le_bytes()));
            Ok(EdgeWs { sock })
        }
    }
    fn enviar(&self, texto: &str) -> std::result::Result<(), String> {
        use comum::windows::Win32::Networking::WinHttp::*;
        let r = unsafe { WinHttpWebSocketSend(self.sock, WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE, Some(texto.as_bytes())) };
        if r != 0 {
            return Err(format!("envio WebSocket falhou ({r})"));
        }
        Ok(())
    }
    fn receber(&self, limite: std::time::Duration) -> std::result::Result<(Vec<u8>, bool), String> {
        use comum::windows::Win32::Networking::WinHttp::*;
        let fim = std::time::Instant::now() + limite;
        let mut total: Vec<u8> = Vec::new();
        loop {
            if std::time::Instant::now() > fim {
                return Err("tempo esgotado".into());
            }
            let mut buf = vec![0u8; 64 * 1024];
            let mut lido: u32 = 0;
            let mut tipo = WINHTTP_WEB_SOCKET_BUFFER_TYPE(0);
            let r = unsafe {
                WinHttpWebSocketReceive(
                    self.sock,
                    buf.as_mut_ptr() as *mut std::ffi::c_void,
                    buf.len() as u32,
                    &mut lido,
                    &mut tipo,
                )
            };
            if r != 0 {
                return Err(format!("recepção WebSocket falhou ({r})"));
            }
            buf.truncate(lido as usize);
            if tipo == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE {
                total.extend_from_slice(&buf);
                return Ok((total, false));
            }
            if tipo == WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE {
                total.extend_from_slice(&buf);
                continue;
            }
            if tipo == WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE {
                total.extend_from_slice(&buf);
                return Ok((total, true));
            }
            if tipo == WINHTTP_WEB_SOCKET_BINARY_FRAGMENT_BUFFER_TYPE {
                total.extend_from_slice(&buf);
                continue;
            }
            if tipo == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
                return Err("o serviço fechou a conexão".into());
            }
            return Ok((total, false));
        }
    }
    fn fechar(&self) {
        use comum::windows::Win32::Networking::WinHttp::*;
        unsafe {
            let _ = WinHttpWebSocketClose(self.sock, 1000u16, None, 0);
            let _ = WinHttpCloseHandle(self.sock);
        }
    }
}

// ---- texto, voz e SSML
fn edge_voz_padrao() -> &'static str {
    let l = comum::idioma::locale().to_lowercase();
    if l.starts_with("zh") {
        "zh-CN-YunxiNeural"
    } else if l.starts_with("pt") {
        "pt-BR-AntonioNeural"
    } else if l.starts_with("en") {
        "en-GB-OliverNeural"
    } else {
        "en-US-GuyNeural"
    }
}
fn edge_voz(nome_voz: &str) -> String {
    if nome_voz.trim().is_empty() {
        edge_voz_padrao().to_string()
    } else {
        nome_voz.trim().to_string()
    }
}
fn edge_nome_completo(short: &str) -> String {
    let p: Vec<&str> = short.splitn(3, '-').collect();
    if p.len() == 3 {
        let mut region = p[1].to_string();
        let mut nome = p[2].to_string();
        if let Some(pos) = nome.find('-') {
            region = format!("{}-{}", region, &nome[..pos]);
            nome = nome[pos + 1..].to_string();
        }
        return format!("Microsoft Server Speech Text to Speech Voice ({}-{}, {})", p[0], region, nome);
    }
    short.to_string()
}
fn edge_limpa(t: &str) -> String {
    let mut out = String::new();
    for l in t.lines() {
        let l = l.trim_end();
        if l.trim_start().starts_with('@') {
            continue; // comandos (@open, @volume...): não são falados
        }
        // marcas de Markdown/listas que ficariam estranhas na voz ("- item", "1. item", "# título", "> citação")
        let mut l = l.trim_start();
        while let Some(r) = l.strip_prefix(['#', '>']) {
            l = r.trim_start();
        }
        for p in ["- ", "* ", "+ "] {
            if let Some(r) = l.strip_prefix(p) {
                l = r;
                break;
            }
        }
        let sem_num = l.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['.', ')', '、']);
        if sem_num.len() + 3 < l.len() {
            l = sem_num.trim_start();
        }
        out.push_str(l);
        out.push(' ');
    }
    let mut s = out.replace("**", "").replace("__", "").replace('`', "").replace("~~", "");
    if s.contains('|') {
        s = s.replace('|', "，");
    }
    while s.contains("  ") {
        s = s.replace("  ", " ");
    }
    s.trim().to_string()
}
fn edge_xml(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}
/// partes de até ~2500 bytes, cortando em pontuação quando possível (o serviço aceita 4096 bytes por pedido)
fn edge_partes(t: &str) -> Vec<String> {
    if t.len() <= 2500 {
        return vec![t.to_string()];
    }
    let mut out = Vec::new();
    let mut atual = String::new();
    for c in t.chars() {
        atual.push(c);
        let pontua = matches!(c, '。' | '！' | '？' | '；' | '.' | '!' | '?' | ';' | '\n');
        if (atual.len() >= 1800 && pontua) || atual.len() >= 3200 {
            let p = atual.trim().to_string();
            if !p.is_empty() {
                out.push(p);
            }
            atual.clear();
        }
    }
    let p = atual.trim().to_string();
    if !p.is_empty() {
        out.push(p);
    }
    out
}
fn edge_sintetiza(texto: &str, voz_curta: &str, gen: i32) -> Option<Vec<u8>> {
    let tok = e_sec_ms_gec(e_agora_unix());
    let url = format!(
        "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1?TrustedClientToken={EDGE_TRUSTED}&ConnectionId={}&Sec-MS-GEC={tok}&Sec-MS-GEC-Version={EDGE_VERSION}",
        e_id()
    );
    let cab = format!(
        "Pragma: no-cache\r\nCache-Control: no-cache\r\nOrigin: chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold\r\nUser-Agent: {EDGE_UA}\r\nAccept-Language: en-US,en;q=0.9\r\nCookie: muid={};\r\n",
        e_id()
    );
    let ws = match EdgeWs::conectar(&url, &cab) {
        Ok(w) => w,
        Err(e) => {
            log!("voz: edge não conectou ({e})");
            return None;
        }
    };
    let ts = e_data();
    let cfg = format!(
        "X-Timestamp:{ts}\r\nContent-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n{{\"context\":{{\"synthesis\":{{\"audio\":{{\"metadataoptions\":{{\"sentenceBoundaryEnabled\":\"false\",\"wordBoundaryEnabled\":\"false\"}},\"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"}}}}}}}}\r\n"
    );
    if let Err(e) = ws.enviar(&cfg) {
        log!("voz: edge {e}");
        ws.fechar();
        return None;
    }
    // ajustes finos de voz: % de velocidade (-50..+100) e Hz de tom (-30..+30), somados ao tempero padrão do Jarvis
    let vel = crate::shell::setting("ilha_ia_voz_velocidade", "0").trim().parse::<i32>().unwrap_or(0).clamp(-50, 100);
    let tom = crate::shell::setting("ilha_ia_voz_tom", "0").trim().parse::<i32>().unwrap_or(0).clamp(-30, 30);
    // fala expressiva (ilha_ia_voz_expressivo, padrão ligado): quebra o texto em frases com <break> nas vírgulas e
    // nos pontos finais e varia tom/ritmo pelo tipo de frase (exclamação mais aguda e rápida, pergunta um pouco mais
    // aguda, ponto final calmo). Antes o texto inteiro ia num único <prosody> com os mesmos tom e ritmo.
    let expressivo = crate::shell::setting("ilha_ia_voz_expressivo", "1") != "0";
    let corpo = if expressivo {
        let mut out = String::new();
        let mut frase = String::new();
        let flush = |frase: &mut String, out: &mut String, fim: Option<char>| {
            if frase.trim().is_empty() {
                frase.clear();
                return;
            }
            let (pt, rt) = match fim {
                Some('!') | Some('！') => (-2 + tom + 4, 3 + vel + 6),
                Some('?') | Some('？') => (-2 + tom + 2, 3 + vel + 2),
                _ => (-2 + tom, 3 + vel),
            };
            out.push_str(&format!("<prosody pitch='{pt}Hz' rate='{rt}%' volume='+0%'>{}</prosody>", edge_xml(frase.trim())));
            frase.clear();
        };
        for c in texto.chars() {
            match c {
                '，' | ',' | '、' | ';' | '；' | ':' | '：' => {
                    frase.push(c);
                    flush(&mut frase, &mut out, None);
                    out.push_str("<break time='95ms'/>");
                }
                '。' | '.' | '！' | '!' | '？' | '?' | '…' => {
                    flush(&mut frase, &mut out, Some(c));
                    out.push_str("<break time='250ms'/>");
                }
                _ => frase.push(c),
            }
        }
        flush(&mut frase, &mut out, None);
        if out.is_empty() {
            format!("<prosody pitch='{}Hz' rate='{}%' volume='+0%'>{}</prosody>", -2 + tom, 3 + vel, edge_xml(texto))
        } else {
            out
        }
    } else {
        format!("<prosody pitch='{}Hz' rate='{}%' volume='+0%'>{}</prosody>", -2 + tom, 3 + vel, edge_xml(texto))
    };
    let ssml = format!(
        "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'><voice name='{}'>{}</voice></speak>",
        edge_xml(&edge_nome_completo(voz_curta)),
        corpo
    );
    let req = format!("X-RequestId:{}\r\nContent-Type:application/ssml+xml\r\nX-Timestamp:{ts}Z\r\nPath:ssml\r\n\r\n{ssml}", e_id());
    if let Err(e) = ws.enviar(&req) {
        log!("voz: edge {e}");
        ws.fechar();
        return None;
    }
    let mut audio: Vec<u8> = Vec::new();
    let fim = std::time::Instant::now() + std::time::Duration::from_secs(25);
    let mut terminou = false;
    while std::time::Instant::now() < fim {
        if gen != FALA_GEN.load(Ordering::SeqCst) {
            break;
        }
        let (msg, binario) = match ws.receber(std::time::Duration::from_secs(10)) {
            Ok(x) => x,
            Err(e) => {
                log!("voz: edge recebeu mal ({e})");
                break;
            }
        };
        if binario {
            if msg.len() >= 2 {
                let hl = ((msg[0] as usize) << 8) | msg[1] as usize;
                if 2 + hl <= msg.len() {
                    let hdr = String::from_utf8_lossy(&msg[2..2 + hl]);
                    if hdr.contains("Path:audio") {
                        audio.extend_from_slice(&msg[2 + hl..]);
                    }
                }
            }
        } else {
            let t = String::from_utf8_lossy(&msg);
            if t.contains("Path:turn.end") {
                terminou = true;
                break;
            }
        }
    }
    ws.fechar();
    if !terminou && audio.is_empty() {
        return None;
    }
    if audio.is_empty() {
        log!("voz: edge terminou sem áudio");
        return None;
    }
    Some(audio)
}

// ---- tocar o MP3 pelo MCI (o mesmo player das amostras de voz da Ilha). O MCI não carrega o driver mpegvideo numa
// thread qualquer (MCIERR 266): os comandos rodam na thread da interface (a principal), que tem a fila de mensagens.
static EDGE_ARQ: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);
fn edge_na_ui() -> bool {
    let h = crate::shell::msg_wnd();
    if h.0.is_null() {
        return true;
    }
    let tid = unsafe { comum::windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(h, None) };
    tid == unsafe { comum::windows::Win32::System::Threading::GetCurrentThreadId() }
}
fn edge_cmd_raw(cmd: &str, ret_len: bool) -> (i64, String) {
    let mut buf = [0u16; 128];
    let code: i64 = unsafe {
        let h = comum::windows::core::HSTRING::from(cmd);
        if ret_len {
            comum::windows::Win32::Media::Multimedia::mciSendStringW(&h, Some(&mut buf), None) as i64
        } else {
            comum::windows::Win32::Media::Multimedia::mciSendStringW(&h, None, None) as i64
        }
    };
    (code, String::from_utf16_lossy(&buf).trim_matches('\0').trim().to_string())
}
fn edge_cmd(cmd: String, ret_len: bool) -> (i64, String) {
    if edge_na_ui() {
        return edge_cmd_raw(&cmd, ret_len);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::shell::na_interface(Box::new(move || {
        let _ = tx.send(edge_cmd_raw(&cmd, ret_len));
    }));
    rx.recv_timeout(std::time::Duration::from_millis(2500)).unwrap_or((-1, String::new()))
}
pub fn edge_para() {
    let _ = edge_cmd("stop nova_voz_edge".into(), false);
    let _ = edge_cmd("close nova_voz_edge".into(), false);
    // o MP3 temporário sai junto (antes ficava em %TEMP% até a próxima fala)
    if let Ok(mut g) = EDGE_ARQ.lock() {
        if let Some(p) = g.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}
fn edge_toca(mp3: &[u8], voz: &str, gen: i32, t0: u64) -> bool {
    let dir = std::env::temp_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("nova-edge-voz-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let path = dir.join(format!("nova-edge-voz-{}-{}.mp3", std::process::id(), gen));
    if std::fs::write(&path, mp3).is_err() {
        log!("voz: edge não gravou o MP3 temporário");
        return false;
    }
    if let Ok(mut g) = EDGE_ARQ.lock() {
        *g = Some(path.clone());
    }
    let vol = (volume_voz() * 1000.0).round() as i32;
    let _ = edge_cmd("close nova_voz_edge".into(), false);
    let (code, _) = edge_cmd(format!("open \"{}\" type mpegvideo alias nova_voz_edge", path.display()), false);
    if code != 0 {
        log!("voz: edge não abriu o MP3 no MCI (código {code})");
        let _ = std::fs::remove_file(&path);
        return false;
    }
    let _ = edge_cmd(format!("setaudio nova_voz_edge volume to {vol}"), false);
    let (ok_len, s) = edge_cmd("status nova_voz_edge length".into(), true);
    let dur = if ok_len == 0 {
        s.parse::<u64>().ok().filter(|&x| x > 50).unwrap_or((mp3.len() as u64) / 6)
    } else {
        (mp3.len() as u64) / 6
    };
    let (code, _) = edge_cmd("play nova_voz_edge".into(), false);
    if code != 0 {
        log!("voz: edge não tocou o MP3 no MCI (código {code})");
        let _ = edge_cmd("close nova_voz_edge".into(), false);
        let _ = std::fs::remove_file(&path);
        return false;
    }
    if gen == FALA_GEN.load(Ordering::SeqCst) {
        FALA_FIM.store(agora() + dur + 250, Ordering::SeqCst);
    }
    log!("voz: edge ({voz}) falando {dur} ms ({} bytes, {} ms de espera)", mp3.len(), agora() - t0);
    // espera a duração antes de devolver: a frase seguinte do fluxo não pode fechar o alias e cortar esta
    let fim_tocar = agora() + dur + 120;
    while agora() < fim_tocar {
        if gen != FALA_GEN.load(Ordering::SeqCst) {
            let _ = edge_cmd("stop nova_voz_edge".into(), false);
            let _ = edge_cmd("close nova_voz_edge".into(), false);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(35));
    }
    true
}
/// sintetiza tentando uma segunda vez quando o serviço fecha a conexão no meio (falha transitória do Edge)
fn edge_sintetiza_ok(texto: &str, voz: &str, gen: i32) -> Option<Vec<u8>> {
    for tentativa in 0..2 {
        if gen != FALA_GEN.load(Ordering::SeqCst) {
            return None;
        }
        if let Some(b) = edge_sintetiza(texto, voz, gen) {
            return Some(b);
        }
        if tentativa == 0 {
            if gen != FALA_GEN.load(Ordering::SeqCst) {
                return None;
            }
            log!("voz: edge falhou; tentando de novo");
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    None
}
/// depois de uma falha (sem internet, serviço fora), o Edge fica de lado por 5 min: cada frase cairia em 12 s de
/// espera antes da voz do Windows, e a resposta sairia muda por todo esse tempo
static EDGE_FALHA_ATE: AtomicU64 = AtomicU64::new(0);
/// fala pelo Edge Neural; false = não falou (quem chamou usa a voz de reserva)
pub fn fala_edge(texto: &str, nome_voz: &str, gen: i32) -> bool {
    if gen != FALA_GEN.load(Ordering::SeqCst) {
        return true;
    }
    if agora() < EDGE_FALHA_ATE.load(Ordering::SeqCst) {
        return false; // falhou há pouco: a voz do Windows lê na hora
    }
    let voz = edge_voz(nome_voz);
    let limpo = edge_limpa(texto);
    if limpo.is_empty() {
        FALA_FIM.store(0, Ordering::SeqCst);
        return false;
    }
    FALA_FIM.store(agora() + 30000, Ordering::SeqCst);
    let t0 = agora();
    let partes = edge_partes(&limpo);
    // uma parte só (quase sempre): sintetiza e toca até o fim
    if partes.len() == 1 {
        let Some(todos) = edge_sintetiza_ok(&partes[0], &voz, gen) else {
            if gen == FALA_GEN.load(Ordering::SeqCst) {
                FALA_FIM.store(0, Ordering::SeqCst);
            }
            EDGE_FALHA_ATE.store(agora() + 5 * 60_000, Ordering::SeqCst);
            log!("voz: edge ({voz}) não falou; tenta a voz do Windows");
            return false;
        };
        if gen != FALA_GEN.load(Ordering::SeqCst) {
            return true;
        }
        if todos.is_empty() {
            FALA_FIM.store(0, Ordering::SeqCst);
            return false;
        }
        let ok = edge_toca(&todos, &voz, gen, t0);
        if !ok && gen == FALA_GEN.load(Ordering::SeqCst) {
            FALA_FIM.store(0, Ordering::SeqCst);
            return false;
        }
        if gen == FALA_GEN.load(Ordering::SeqCst) {
            EDGE_FALHA_ATE.store(0, Ordering::SeqCst);
        }
        return true;
    }
    // texto longo: sintetiza uma parte de cada vez e espera ela terminar antes de começar a seguinte (bloqueante, na
    // thread de quem chamou: a frase seguinte do fluxo não fecha o player e não corta esta)
    FALA_FIM.store(agora() + 90_000, Ordering::SeqCst);
    for (i, p) in partes.iter().enumerate() {
        if gen != FALA_GEN.load(Ordering::SeqCst) {
            return true;
        }
        let Some(b) = edge_sintetiza_ok(p, &voz, gen) else {
            if gen != FALA_GEN.load(Ordering::SeqCst) {
                return true;
            }
            EDGE_FALHA_ATE.store(agora() + 5 * 60_000, Ordering::SeqCst);
            log!("voz: edge ({voz}) não falou a parte {i}");
            if i == 0 {
                FALA_FIM.store(0, Ordering::SeqCst);
                return false; // nenhuma parte falou: a voz do Windows lê a frase toda
            }
            FALA_FIM.store(agora() + 250, Ordering::SeqCst);
            return true; // as anteriores já tocaram: não repete tudo em outra voz
        };
        if gen != FALA_GEN.load(Ordering::SeqCst) {
            return true;
        }
        let _ = edge_toca_parte(&b, &voz, gen, i, t0); // espera a duração
        if i + 1 < partes.len() {
            std::thread::sleep(std::time::Duration::from_millis(70));
        }
        FALA_FIM.store(agora() + if i + 1 < partes.len() { 30_000 } else { 250 }, Ordering::SeqCst);
    }
    if gen == FALA_GEN.load(Ordering::SeqCst) {
        EDGE_FALHA_ATE.store(0, Ordering::SeqCst);
        FALA_FIM.store(agora() + 250, Ordering::SeqCst);
    }
    true
}

/// toca uma parte do MP3 pelo MCI e espera ela terminar (para o fluxo do texto longo); devolve a duração em ms
fn edge_toca_parte(mp3: &[u8], voz: &str, gen: i32, idx: usize, t0: u64) -> u64 {
    let dir = std::env::temp_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("nova-edge-parte-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let path = dir.join(format!("nova-edge-parte-{}-{}-{}.mp3", std::process::id(), gen, idx));
    if std::fs::write(&path, mp3).is_err() {
        return 0;
    }
    let vol = (volume_voz() * 1000.0).round() as i32;
    let _ = edge_cmd("close nova_voz_edge".into(), false);
    let (code, _) = edge_cmd(format!("open \"{}\" type mpegvideo alias nova_voz_edge", path.display()), false);
    if code != 0 {
        let _ = std::fs::remove_file(&path);
        return 0;
    }
    let _ = edge_cmd(format!("setaudio nova_voz_edge volume to {vol}"), false);
    let (ok_len, s) = edge_cmd("status nova_voz_edge length".into(), true);
    let dur = if ok_len == 0 { s.parse::<u64>().ok().filter(|&x| x > 50).unwrap_or((mp3.len() as u64) / 6) } else { (mp3.len() as u64) / 6 };
    let (code, _) = edge_cmd("play nova_voz_edge".into(), false);
    if code != 0 {
        let _ = edge_cmd("close nova_voz_edge".into(), false);
        let _ = std::fs::remove_file(&path);
        return 0;
    }
    log!("voz: edge ({voz}) parte {idx} tocando {dur} ms (desde o pedido: {} ms)", agora() - t0);
    // espera a duração (em fatias curtas: se outra fala começar, sai e o próximo comando fecha o alias)
    let fim = agora() + dur;
    while agora() < fim {
        if gen != FALA_GEN.load(Ordering::SeqCst) {
            let _ = edge_cmd("stop nova_voz_edge".into(), false);
            let _ = edge_cmd("close nova_voz_edge".into(), false);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    let _ = std::fs::remove_file(&path);
    dur
}
