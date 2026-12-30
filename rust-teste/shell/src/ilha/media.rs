//! 灵动岛媒体播放线程（从 ilha.rs 拆出）：GSMTC 会话绑定、封面色提取、iTunes 元数据/封面查询、
//! 时间线与进度同步、播放控制命令。行为与拆分前一致，通过 `use super::*;` 使用父模块状态与导入。
#![allow(dead_code)]

use super::*;
// ================= mídia (thread própria, por eventos)
pub(super) struct MediaShared {
    pub(super) md: Media,
    wake: bool,
    rebind: bool,
    cmds: Vec<(i32, f64)>,
    /// a capa na tela: reconhece a da faixa anterior chegando atrasada (issue #218)
    art_hash: u64,
}
static MMX: Mutex<Option<MediaShared>> = Mutex::new(None);
static MCV: Condvar = Condvar::new();
static M_THREAD: AtomicBool = AtomicBool::new(false);
/// Polling de seek fica ativo apenas com letras sincronizadas habilitadas.
pub(super) static LETRA_ATIVA: AtomicBool = AtomicBool::new(false);
/// já há um WM_IL_MEDIA esperando na fila da ilha (GitHub #197)
pub(super) static MEDIA_NA_FILA: AtomicBool = AtomicBool::new(false);
pub(super) fn with_m<R>(f: impl FnOnce(&mut MediaShared) -> R) -> R {
    let mut g = MMX.lock().unwrap();
    f(g.get_or_insert_with(|| MediaShared { md: Media::default(), wake: false, rebind: false, cmds: Vec::new(), art_hash: 0 }))
}
pub(super) fn media_wake(rebind: bool) {
    with_m(|m| {
        m.wake = true;
        m.rebind |= rebind;
    });
    MCV.notify_all();
}
pub fn media_wake_lock() {
    media_wake(true);
}
pub(super) fn live_playback_pos(pos: f64, at_ms: f64, len: f64, playing: bool, has: bool, now_ms: f64) -> f64 {
    let mut live = if pos.is_finite() && pos > 0.0 { pos } else { 0.0 };
    if playing && has && now_ms.is_finite() && at_ms.is_finite() {
        let dt = (now_ms - at_ms) / 1000.0;
        if dt > 0.0 && dt < 6.0 * 3600.0 {
            live += dt;
        }
    }
    if len.is_finite() && len > 1.0 {
        live = live.min(len);
    }
    live
}
fn sync_auth_media() {
    let now_ms = anim::now();
    let snap = with_m(|m| {
        let d = &m.md;
        let need_art = d.has && !d.art.is_empty() && crate::bloqueio_midia::needs_art(d.art_gen);
        let mut flags = 0u32;
        if d.can_shuffle {
            flags |= 1 << 0;
        }
        if d.shuffle {
            flags |= 1 << 1;
        }
        if d.can_repeat {
            flags |= 1 << 2;
        }
        flags |= ((d.repeat.clamp(0, 2) as u32) & 0x3) << 3;
        let live_pos = live_playback_pos(d.pos, d.at, d.len, d.playing, d.has, now_ms);
        (
            d.has,
            d.playing,
            d.tint,
            live_pos,
            d.len,
            d.title.clone(),
            d.artist.clone(),
            d.album.clone(),
            d.art_gen,
            d.aw,
            d.ah,
            if need_art { d.art.clone() } else { Vec::new() },
            flags,
            d.anim_gen,
            d.anim_mp4.clone(),
        )
    });
    crate::bloqueio_midia::publish(
        snap.0, snap.1, snap.2, snap.3, snap.4, &snap.5, &snap.6, &snap.7, snap.8, snap.9, snap.10, &snap.11, snap.12, snap.13, &snap.14,
    );
}
/// FNV-1a dos pixels: diz se a capa que o app mandou é a mesma que já está na ilha (PR #223, issue #218)
fn hash_art(px: &[u8]) -> u64 {
    let mut h = 14695981039346656037u64;
    for &b in px {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}
/// capa atrasada: quantas vezes já esperou a da faixa nova; e acordar em instantes para tentar de novo
#[derive(Default)]
struct Retentar {
    vezes: i32,
    logo: bool,
}
/// cor das barrinhas e do tempo restante: a média da capa, viva e clara o bastante para aparecer no preto
fn art_tint(px: &[u8]) -> Cor {
    let (mut r, mut g, mut b, mut n) = (0.0f64, 0.0, 0.0, 0.0);
    for p in px.chunks_exact(4).step_by(7) {
        let a = p[3] as f64;
        if a < 8.0 {
            continue;
        }
        let (pb, pg, pr) = (p[0] as f64 / a, p[1] as f64 / a, p[2] as f64 / a);
        let wgt = 0.25 + (pr.max(pg).max(pb) - pr.min(pg).min(pb)); // cores vivas pesam mais
        r += pr * wgt;
        g += pg * wgt;
        b += pb * wgt;
        n += wgt;
    }
    if n <= 0.0 {
        return WHITE;
    }
    let (r, g, b) = (r / n, g / n, b / n);
    let mx = r.max(g).max(b).max(0.001);
    let (r, g, b) = (r / mx, g / mx, b / mx);
    let k = 0.25;
    col((r + (1.0 - r) * k) as f32, (g + (1.0 - g) * k) as f32, (b + (1.0 - b) * k) as f32, 1.0)
}
/// a sessão que está tocando; senão a "atual" do Windows (pausada/mudando/parada); senão qualquer outra pausada/parada
fn pick_session(mgr: &GlobalSystemMediaTransportControlsSessionManager) -> Option<GlobalSystemMediaTransportControlsSession> {
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as PS;
    let cur = mgr.GetCurrentSession().ok();
    let status = |x: &GlobalSystemMediaTransportControlsSession| x.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).ok();
    let cur_st = cur.as_ref().and_then(&status);
    if cur_st == Some(PS::Playing) {
        return cur;
    }
    let mut paused = None;
    let mut stopped = None;
    if let Ok(all) = mgr.GetSessions() {
        for x in all {
            match status(&x) {
                Some(PS::Playing) => return Some(x),
                Some(PS::Paused | PS::Changing) if paused.is_none() => paused = Some(x),
                Some(PS::Stopped) if stopped.is_none() => stopped = Some(x),
                _ => {}
            }
        }
    }
    if matches!(cur_st, Some(PS::Paused | PS::Changing)) {
        return cur;
    }
    paused.or(cur).or(stopped)
}
fn ticks_now() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}
/// Checagem leve para players que atrasam/omitem TimelinePropertiesChanged ao buscar.
/// Não relê metadados/capa nem acessa rede; uma única chamada síncrona ao GSMTC.
fn refresh_timeline(ses: &GlobalSystemMediaTransportControlsSession) -> Result<bool> {
    let tl = ses.GetTimelineProperties()?;
    let (start, end, mut pos) = (
        tl.StartTime()?.Duration as f64 / 1e7,
        tl.EndTime()?.Duration as f64 / 1e7,
        tl.Position()?.Duration as f64 / 1e7,
    );
    let len = (end - start).max(0.0);
    pos -= start;
    let playing = with_m(|m| m.md.playing);
    if playing && len > 1.0 {
        let age = (ticks_now() - tl.LastUpdatedTime()?.UniversalTime) as f64 / 1e7;
        if age > 0.0 && age < 6.0 * 3600.0 {
            pos += age;
        }
    }
    if !pos.is_finite() {
        return Ok(false);
    }
    pos = pos.max(0.0);
    if len > 1.0 {
        pos = pos.min(len);
    }
    let now = anim::now();
    let mut seeked = false;
    with_m(|m| {
        if !m.md.has || len <= 1.0 {
            return;
        }
        let expected = live_playback_pos(m.md.pos, m.md.at, m.md.len, m.md.playing, m.md.has, now);
        // Pequeno atraso de GSMTC (<1,8 s atrás do relógio local enquanto toca) não deve puxar a barra para trás.
        let backward_jitter = m.md.playing && pos < expected && (expected - pos) < 1.8;
        if !backward_jitter && is_seek(expected, pos) {
            m.md.pos = pos;
            m.md.len = len;
            m.md.start = start;
            m.md.at = now;
            seeked = true;
        }
    });
    Ok(seeked)
}
const SEEK_EPSILON_SECONDS: f64 = 0.45;
pub(super) fn is_seek(expected: f64, actual: f64) -> bool {
    expected.is_finite() && actual.is_finite() && (actual - expected).abs() >= SEEK_EPSILON_SECONDS
}
fn wake_handler<A, B>(rebind: bool) -> TypedEventHandler<A, B>
where
    A: RuntimeType + 'static,
    B: RuntimeType + 'static,
{
    TypedEventHandler::new(move |_, _| {
        media_wake(rebind);
        Ok(())
    })
}
/// a capa pela internet (01/12/2026: o Spotify às vezes não manda a capa para o Windows): quando o app não manda nenhuma,
/// procura a faixa na busca do iTunes (sem chave; vai só "artista título") e baixa a capa de 600 px. Ajuste
/// ilha_capa_busca (Ajustes > Ilha Dinâmica), ligado por padrão. Os pedidos vão pelo curl.exe do Windows.
pub(super) static CAPA_BUSCA: AtomicBool = AtomicBool::new(true);
fn http_get(url: &str) -> Option<Vec<u8>> {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let o = std::process::Command::new(format!("{sys}\\System32\\curl.exe"))
        .args(["-s", "-f", "-L", "--max-time", "10", url])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    (o.status.success() && !o.stdout.is_empty()).then_some(o.stdout)
}
fn http_content_length(url: &str) -> u64 {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let Ok(o) = std::process::Command::new(format!("{sys}\\System32\\curl.exe"))
        .args(["-s", "-f", "-I", "-L", "--max-time", "6", url])
        .creation_flags(0x0800_0000)
        .output() else { return 0 };
    if !o.status.success() {
        return 0;
    }
    let txt = String::from_utf8_lossy(&o.stdout);
    let mut cl = 0u64;
    for line in txt.lines() {
        let low = line.trim().to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("content-length:") {
            if let Ok(v) = rest.trim().parse::<u64>() {
                cl = v;
            }
        }
    }
    cl
}
fn http_get_to_file_progress(url: &str, dest: &std::path::Path, max_secs: u32, total_bytes: u64, on_pct: impl Fn(u8)) -> bool {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let secs = max_secs.to_string();
    let Some(dest_str) = dest.to_str() else { return false };
    let Ok(mut child) = std::process::Command::new(format!("{sys}\\System32\\curl.exe"))
        .args(["-s", "-f", "-L", "--max-time", &secs, "-o", dest_str, url])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn() else { return false };
    let mut step = 0u64;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) => {
                step += 1;
                let cur = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                let pct = if total_bytes > 0 {
                    ((cur.saturating_mul(100)) / total_bytes).clamp(2, 99) as u8
                } else {
                    ((step * 5).clamp(5, 92)) as u8
                };
                on_pct(pct);
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            Err(_) => return false,
        }
    }
}
pub(super) fn decode_bytes(b: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    use comum::windows::Win32::Graphics::Imaging::*;
    unsafe {
        let is = SHCreateMemStream(Some(b))?;
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = f.CreateDecoderFromStream(&is, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let cv = f.CreateFormatConverter().ok()?;
        cv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w, mut h) = (0, 0);
        cv.GetSize(&mut w, &mut h).ok()?;
        // o tamanho vem do cabeçalho da imagem: um arquivo pequeno pode declarar bilhões de pixels e esgotar a memória do Shell
        if w == 0 || h == 0 || w as u64 * h as u64 > 25_000_000 {
            return None;
        }
        let mut px = vec![0u8; (w * h * 4) as usize];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some((w, h, px))
    }
}
struct ItunesSong {
    artist: String,
    track: String,
    collection: String,
    collection_url: String,
    artwork_100: String,
}
fn url_encode_term(term: &str) -> String {
    term.bytes()
        .map(|c| match c {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (c as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{c:02X}"),
        })
        .collect()
}
fn norm_words(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars() {
        for lc in ch.to_lowercase() {
            if lc.is_alphanumeric() {
                out.push(lc);
                last_space = false;
            } else if !last_space {
                out.push(' ');
                last_space = true;
            }
        }
    }
    out.trim().to_string()
}
fn strip_enclosed_tags(input: &str, only_version_or_noise: bool) -> String {
    let mut s = input.to_string();
    loop {
        let trimmed = s.trim_end();
        let mut cut = None;
        for (open, close) in [('(', ')'), ('[', ']')] {
            if trimmed.ends_with(close) {
                if let Some(idx) = trimmed.rfind(open) {
                    let inner = trimmed[idx + 1..trimmed.len() - 1].to_lowercase();
                    let is_noise = open == '['
                        || inner.contains("official")
                        || inner.contains("lyric")
                        || inner.contains("audio")
                        || inner.contains("video")
                        || inner.contains("visualizer")
                        || inner.starts_with("feat")
                        || inner.starts_with("ft.")
                        || inner.starts_with("ft ")
                        || inner.starts_with("with ")
                        || matches!(inner.trim(), "hd" | "hq" | "4k" | "mv" | "m/v" | "explicit");
                    let is_ver = inner.contains("acoustic")
                        || inner.contains("remix")
                        || inner.contains("live")
                        || inner.contains("remaster")
                        || inner.contains("version")
                        || inner.contains("edit")
                        || inner.contains("slowed")
                        || inner.contains("sped up")
                        || inner.contains("deluxe")
                        || inner.contains("instrumental");
                    if is_noise || (!only_version_or_noise && is_ver) {
                        cut = Some(idx);
                        break;
                    }
                }
            }
        }
        if let Some(idx) = cut {
            let candidate = trimmed[..idx].trim();
            if !candidate.is_empty() {
                s = candidate.to_string();
                continue;
            }
        }
        break;
    }
    s.trim().to_string()
}
fn strip_trailing_dash_tag(s: &str, include_versions: bool) -> String {
    let mut out = s.trim().to_string();
    for sep in [" - ", " – ", " — "] {
        if let Some(idx) = out.rfind(sep) {
            let rhs = out[idx + sep.len()..].to_lowercase();
            let is_noise = rhs.contains("official")
                || rhs.contains("lyric")
                || rhs.contains("audio")
                || rhs.contains("video")
                || rhs.contains("topic")
                || (include_versions
                    && (rhs.contains("remaster")
                        || rhs.contains("acoustic")
                        || rhs.contains("remix")
                        || rhs.contains("live")
                        || rhs.contains("radio edit")
                        || rhs.contains("version")
                        || rhs.contains("single")
                        || rhs == "ep"));
            if is_noise && !out[..idx].trim().is_empty() {
                out = out[..idx].trim().to_string();
            }
        }
    }
    out
}
fn clean_artist_str(raw: &str) -> String {
    let mut a = raw.trim().to_string();
    for sep in [" • ", " · ", " | "] {
        if let Some(i) = a.find(sep) {
            if !a[..i].trim().is_empty() {
                a.truncate(i);
            }
        }
    }
    a = strip_trailing_dash_tag(&a, true);
    let low = a.to_lowercase();
    if low.ends_with("vevo") && a.len() > 7 {
        a.truncate(a.len() - 4);
    }
    a.trim().to_string()
}
fn primary_artist_str(clean_artist: &str) -> String {
    let mut best = clean_artist.trim();
    for sep in [",", ";", "&", " x ", " X ", " ft.", " Ft.", " feat.", " Feat."] {
        if let Some(i) = best.find(sep) {
            let cand = best[..i].trim();
            if !cand.is_empty() {
                best = cand;
            }
        }
    }
    best.trim().to_string()
}
fn split_artist_tokens(s: &str) -> Vec<String> {
    let replaced = s
        .replace('&', ",")
        .replace(';', ",")
        .replace(" feat. ", ",")
        .replace(" Feat. ", ",")
        .replace(" ft. ", ",")
        .replace(" Ft. ", ",")
        .replace(" featuring ", ",")
        .replace(" x ", ",")
        .replace(" X ", ",");
    replaced
        .split(',')
        .map(norm_words)
        .filter(|t| t.len() >= 2)
        .collect()
}
pub(super) fn artists_match(playing_artist: &str, primary_artist: &str, itunes_artist: &str) -> bool {
    let pa_norm = norm_words(primary_artist);
    if pa_norm.is_empty() {
        return true;
    }
    let ia_norm = norm_words(itunes_artist);
    if ia_norm.is_empty() {
        return false;
    }
    if ia_norm == pa_norm || ia_norm.contains(&pa_norm) || pa_norm.contains(&ia_norm) {
        return true;
    }
    let mut p_toks = split_artist_tokens(playing_artist);
    if !p_toks.contains(&pa_norm) {
        p_toks.push(pa_norm);
    }
    let i_toks = split_artist_tokens(itunes_artist);
    for pt in &p_toks {
        for it in &i_toks {
            if pt == it || (pt.len() >= 4 && it.contains(pt.as_str())) || (it.len() >= 4 && pt.contains(it.as_str())) {
                return true;
            }
        }
    }
    false
}
pub(super) fn titles_match(base_title: &str, itunes_track: &str) -> bool {
    let bt = norm_words(base_title);
    let it = norm_words(&strip_enclosed_tags(itunes_track, false));
    if bt.is_empty() || it.is_empty() {
        return false;
    }
    if bt == it || it.contains(&bt) || bt.contains(&it) {
        return true;
    }
    let b_words: Vec<&str> = bt.split_whitespace().filter(|w| w.len() >= 2).collect();
    let i_words: Vec<&str> = it.split_whitespace().collect();
    if b_words.is_empty() {
        return false;
    }
    let hits = b_words.iter().filter(|w| i_words.contains(w)).count();
    hits * 2 >= b_words.len()
}
pub(super) fn clean_track_artist_for_lookup(titulo: &str, artista: &str, album: &str) -> (String, String, String, String, String) {
    let mut full_artist = clean_artist_str(artista);
    let mut t = titulo.trim().to_string();
    if let Some(i) = t.find(" | ") {
        if !t[..i].trim().is_empty() {
            t.truncate(i);
        }
    }
    let mut primary = primary_artist_str(&full_artist);
    for sep in [" - ", " – ", " — "] {
        if let Some(idx) = t.find(sep) {
            let lhs = t[..idx].trim();
            let rhs = t[idx + sep.len()..].trim();
            if !lhs.is_empty() && !rhs.is_empty() {
                let lhs_is_artist = primary.is_empty()
                    || artists_match(&full_artist, &primary, &clean_artist_str(lhs));
                if lhs_is_artist {
                    if primary.is_empty() {
                        full_artist = clean_artist_str(lhs);
                        primary = primary_artist_str(&full_artist);
                    }
                    t = rhs.to_string();
                    break;
                }
            }
        }
    }
    let clean_t = strip_trailing_dash_tag(&strip_enclosed_tags(&t, true), false);
    let base_t = strip_trailing_dash_tag(&strip_enclosed_tags(&clean_t, false), true);
    let clean_al = strip_trailing_dash_tag(&strip_enclosed_tags(album.trim(), true), true);
    (clean_t, base_t, full_artist, primary, clean_al)
}
fn query_itunes_songs(term: &str, limit: usize) -> Vec<ItunesSong> {
    if term.trim().is_empty() {
        return Vec::new();
    }
    let encoded = url_encode_term(term);
    let Some(bytes) = http_get(&format!("https://itunes.apple.com/search?entity=song&limit={limit}&term={encoded}")) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Vec::new();
    };
    let Some(arr) = val.get("results").and_then(|r| r.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let collection_url = item.get("collectionViewUrl").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let artwork_100 = item.get("artworkUrl100").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if collection_url.is_empty() && artwork_100.is_empty() {
                return None;
            }
            Some(ItunesSong {
                artist: item.get("artistName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                track: item.get("trackName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                collection: item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                collection_url,
                artwork_100,
            })
        })
        .collect()
}
pub(super) fn canonical_album_url(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}
pub(super) fn extract_mvod_m3u8(html: &str) -> Option<String> {
    let mk = html.find("https://mvod.itunes.apple.com/")?;
    let me = mk + html[mk..].find(".m3u8")? + 5;
    Some(html[mk..me].to_string())
}
fn query_itunes_art(term: &str, primary_artist: &str) -> Option<(u32, u32, Vec<u8>)> {
    let songs = query_itunes_songs(term, 4);
    let pick = songs
        .iter()
        .find(|s| !s.artwork_100.is_empty() && artists_match(primary_artist, primary_artist, &s.artist))
        .or_else(|| songs.iter().find(|s| !s.artwork_100.is_empty()))?;
    let url = pick.artwork_100.replace("100x100bb", "600x600bb");
    decode_bytes(&http_get(&url)?)
}
fn fetch_apple_motion_mp4(titulo: &str, artista: &str, album: &str) -> Option<String> {
    let (clean_t, base_t, clean_a, primary, clean_al) = clean_track_artist_for_lookup(titulo, artista, album);
    if clean_t.is_empty() && base_t.is_empty() {
        return None;
    }

    let mut terms: Vec<String> = Vec::new();
    let mut push_term = |s: String| {
        let s = s.trim().to_string();
        if !s.is_empty() && !terms.iter().any(|e| e.eq_ignore_ascii_case(&s)) {
            terms.push(s);
        }
    };
    if !primary.is_empty() {
        push_term(format!("{primary} {clean_t}"));
        if !clean_al.is_empty() && norm_words(&clean_al) != norm_words(&clean_t) {
            push_term(format!("{primary} {clean_al} {base_t}"));
        }
        if !base_t.is_empty() && norm_words(&base_t) != norm_words(&clean_t) {
            push_term(format!("{primary} {base_t}"));
        }
        if norm_words(&clean_a) != norm_words(&primary) {
            push_term(format!("{clean_a} {clean_t}"));
        }
    } else {
        push_term(clean_t.clone());
        if !base_t.is_empty() {
            push_term(base_t.clone());
        }
    }

    let mut candidates: Vec<(i32, ItunesSong)> = Vec::new();
    let mut seen_canon = std::collections::HashSet::new();
    let al_norm = norm_words(&clean_al);
    let ct_norm = norm_words(&clean_t);
    for term in terms {
        for r in query_itunes_songs(&term, 8) {
            if r.collection_url.is_empty() {
                continue;
            }
            if !primary.is_empty() && !artists_match(&clean_a, &primary, &r.artist) {
                continue;
            }
            let r_al = norm_words(&r.collection);
            let same_album = !al_norm.is_empty() && (r_al == al_norm || r_al.contains(&al_norm) || al_norm.contains(&r_al));
            if !titles_match(&base_t, &r.track) && !same_album {
                continue;
            }
            let canon = canonical_album_url(&r.collection_url).to_string();
            if !seen_canon.insert(canon) {
                continue;
            }
            let col_low = r.collection.to_lowercase();
            let trk_low = r.track.to_lowercase();
            let mut score = 0i32;
            if same_album {
                score += 100;
            }
            if norm_words(&r.track) == ct_norm {
                score += 40;
            }
            if !col_low.contains(" - single") && !col_low.contains(" - ep") {
                score += 25;
            }
            if !col_low.contains("soundtrack") && !col_low.contains("greatest hits") && !col_low.contains("karaoke") {
                score += 15;
            }
            if !trk_low.contains("live") && !col_low.contains("live") {
                score += 10;
            }
            if !trk_low.contains("remix") && !col_low.contains("remix") {
                score += 10;
            }
            candidates.push((score, r));
        }
        if candidates.len() >= 8 {
            break;
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));

    let mut master_url = None;
    for (_, cand) in candidates.into_iter().take(6) {
        let Some(html_bytes) = http_get(&cand.collection_url) else {
            continue;
        };
        let html = String::from_utf8_lossy(&html_bytes);
        if let Some(m) = extract_mvod_m3u8(&html) {
            master_url = Some(m);
            break;
        }
    }
    let master_url = master_url?;

    let master_bytes = http_get(&master_url)?;
    let master = String::from_utf8_lossy(&master_bytes);
    let sub_url = ["960x960.m3u8", "1080x1080.m3u8", "486x486.m3u8", ".m3u8"]
        .iter()
        .find_map(|pat| {
            master
                .lines()
                .map(|l| l.trim())
                .find(|l| !l.starts_with('#') && l.contains(pat) && !l.contains("iframes"))
                .map(|l| {
                    if l.starts_with("http") {
                        l.to_string()
                    } else if let Some(slash) = master_url.rfind('/') {
                        format!("{}{}", &master_url[..=slash], l)
                    } else {
                        l.to_string()
                    }
                })
        })?;

    let sub_bytes = http_get(&sub_url)?;
    let sub = String::from_utf8_lossy(&sub_bytes);
    let mp4_rel = sub
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.starts_with('#') && l.contains(".mp4"))?;
    let mp4_url = if mp4_rel.starts_with("http") {
        mp4_rel.to_string()
    } else if let Some(slash) = sub_url.rfind('/') {
        format!("{}{}", &sub_url[..=slash], mp4_rel)
    } else {
        mp4_rel.to_string()
    };

    let cache_dir = std::env::var_os("LOCALAPPDATA")
        .map(|p| std::path::PathBuf::from(p).join("Nova").join("cache"))?;
    let _ = std::fs::create_dir_all(&cache_dir);
    let h = hash_art(format!("{}|{}|{}", clean_t.to_lowercase(), primary.to_lowercase(), clean_al.to_lowercase()).as_bytes());
    let dest = cache_dir.join(format!("anim_{h:016x}.mp4"));
    if let Ok(md) = std::fs::metadata(&dest) {
        if md.len() > 50_000 {
            crate::bloqueio_midia::set_anim_progress(2, 100);
            return Some(dest.to_string_lossy().into_owned());
        }
    }

    crate::bloqueio_midia::set_anim_progress(1, 2);
    let total_bytes = http_content_length(&mp4_url);
    let tmp = cache_dir.join(format!("anim_{h:016x}.tmp"));
    if !http_get_to_file_progress(&mp4_url, &tmp, 45, total_bytes, |pct| {
        crate::bloqueio_midia::set_anim_progress(1, pct);
    }) {
        let _ = std::fs::remove_file(&tmp);
        crate::bloqueio_midia::set_anim_progress(3, 0);
        return None;
    }
    if std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0) < 50_000 {
        let _ = std::fs::remove_file(&tmp);
        crate::bloqueio_midia::set_anim_progress(3, 0);
        return None;
    }
    let _ = std::fs::rename(&tmp, &dest);
    crate::bloqueio_midia::set_anim_progress(2, 100);

    if let Ok(rd) = std::fs::read_dir(&cache_dir) {
        let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let p = e.path();
                let name = p.file_name()?.to_string_lossy();
                if name.starts_with("anim_") && name.ends_with(".mp4") {
                    let mt = e.metadata().ok()?.modified().ok()?;
                    Some((mt, p))
                } else {
                    None
                }
            })
            .collect();
        if files.len() > 6 {
            files.sort_by_key(|(mt, _)| *mt);
            for (_, old) in &files[..files.len() - 6] {
                let _ = std::fs::remove_file(old);
            }
        }
    }
    Some(dest.to_string_lossy().into_owned())
}
fn capa_da_internet(titulo: &str, artista: &str) -> Option<(u32, u32, Vec<u8>)> {
    let (clean_t, base_t, clean_a, primary, _) = clean_track_artist_for_lookup(titulo, artista, "");
    if !primary.is_empty() {
        if let Some(res) = query_itunes_art(&format!("{primary} {clean_t}"), &primary) {
            return Some(res);
        }
        if base_t != clean_t && !base_t.is_empty() {
            if let Some(res) = query_itunes_art(&format!("{primary} {base_t}"), &primary) {
                return Some(res);
            }
        }
    }
    if norm_words(&clean_a) != norm_words(&primary) && !clean_a.is_empty() {
        if let Some(res) = query_itunes_art(&format!("{clean_a} {clean_t}"), &primary) {
            return Some(res);
        }
    }
    query_itunes_art(clean_t.trim(), &primary)
}
/// GitHub #197: espera um pedido WinRT da mídia no máximo `ms`. O .get() esperava para sempre por um app que não
/// responde (a thread da mídia parava e a ilha ficava presa no estado antigo); passado o prazo, o pedido é cancelado
pub(super) fn espera<T: RuntimeType + 'static>(op: Result<comum::windows::Foundation::IAsyncOperation<T>>, ms: u64) -> Result<T> {
    use comum::windows::Foundation::AsyncStatus;
    let op = op?;
    let t0 = unsafe { GetTickCount64() };
    while op.Status()? == AsyncStatus::Started {
        if unsafe { GetTickCount64() } - t0 >= ms {
            let _ = op.Cancel();
            return Err(Error::from(E_ABORT));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    op.GetResults()
}
fn read_session(ses: &GlobalSystemMediaTransportControlsSession, cmds: Vec<(i32, f64)>, last_key: &mut String, ret: &mut Retentar) -> Result<()> {
    let start_now = with_m(|m| m.md.start);
    for (c, v) in cmds {
        let r = match c {
            1 => espera(ses.TryTogglePlayPauseAsync(), 1500),
            2 => espera(ses.TrySkipNextAsync(), 1500),
            3 => espera(ses.TrySkipPreviousAsync(), 1500),
            4 => espera(ses.TryChangeShuffleActiveAsync(v != 0.0), 1500),
            6 => espera(ses.TryChangeAutoRepeatModeAsync(comum::windows::Media::MediaPlaybackAutoRepeatMode(v as i32)), 1500),
            _ => espera(ses.TryChangePlaybackPositionAsync(((v + start_now) * 1e7) as i64), 1500),
        };
        if let Err(e) = r {
            log!("ilha: o app de mídia não atendeu o comando {c} ({})", e.message());
        }
    }
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as PS;
    let pi = ses.GetPlaybackInfo()?;
    let st = pi.PlaybackStatus()?;
    let mut out = Media {
        has: matches!(st, PS::Playing | PS::Paused | PS::Changing | PS::Stopped),
        playing: st == PS::Playing,
        ..Default::default()
    };
    if let Ok(c) = pi.Controls() {
        out.can_shuffle = c.IsShuffleEnabled().unwrap_or(false);
        out.can_repeat = c.IsRepeatEnabled().unwrap_or(false);
    }
    if let Ok(rp) = pi.AutoRepeatMode() {
        out.repeat = rp.Value().map(|m| m.0).unwrap_or(0);
    }
    if let Ok(sh) = pi.IsShuffleActive() {
        out.shuffle = sh.Value().unwrap_or(false);
    }
    out.aumid = ses.SourceAppUserModelId()?.to_string();
    let p = espera(ses.TryGetMediaPropertiesAsync(), 3000)?;
    out.title = p.Title()?.to_string();
    out.artist = p.Artist()?.to_string();
    out.album = p.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();
    if out.title.is_empty() {
        out.has = false; // aba do navegador parada
    }
    let tl = ses.GetTimelineProperties()?;
    let (start, end, mut pos) = (tl.StartTime()?.Duration as f64 / 1e7, tl.EndTime()?.Duration as f64 / 1e7, tl.Position()?.Duration as f64 / 1e7);
    out.start = start;
    out.len = (end - start).max(0.0);
    pos -= start;
    if out.playing && out.len > 0.0 {
        // o app avisa a posição de vez em quando: soma o tempo desde o aviso
        let age = (ticks_now() - tl.LastUpdatedTime()?.UniversalTime) as f64 / 1e7;
        if age > 0.0 && age < 6.0 * 3600.0 {
            pos += age;
        }
    }
    let key = format!("{}\x1f{}\x1f{}", out.title, out.artist, out.aumid);
    let new_track = key != *last_key;
    let agora = anim::now();
    if out.len <= 1.0 {
        // #342: o KuGou manda o TimelineProperties zerado (nem duração, nem posição): o relógio da faixa passa a ser o
        // nosso, contando desde que ela começou e zerando ao trocar de faixa; apps que informam o tempo não entram aqui
        static EST: Global<(String, f64, f64, bool)> = Global::new((String::new(), 0.0, 0.0, false));
        let e = EST.get();
        if key != e.0 {
            *e = (key.clone(), 0.0, agora, false);
        }
        if e.3 && out.playing {
            let d = (agora - e.2) / 1000.0;
            if d > 0.0 && d < 6.0 * 3600.0 {
                e.1 += d;
            }
        }
        e.2 = agora;
        e.3 = out.playing;
        pos = e.1;
    }
    out.pos = if pos < 0.0 { 0.0 } else if out.len > 1.0 { pos.min(out.len) } else { pos };
    out.at = agora;
    let (art_empty, cur_hash) = with_m(|m| (m.md.art.is_empty(), m.art_hash));
    let need_art = new_track || art_empty;
    let mut settled = !need_art; // a capa desta faixa já está valendo
    let mut new_hash = 0u64;
    let mut hi_upgrade: Option<(String, String, u64, u32, u32)> = None;
    if out.has && need_art {
        let dec = p.Thumbnail().ok().and_then(|t| espera(t.OpenReadAsync(), 3000).ok()).and_then(|st| central::decode_thumb(&st));
        match dec {
            Some((w, h, px)) => {
                let mut img = ui::Img { w, h, px };
                ui::downscale(&mut img, 600); // capa em alta resolução (até 600px) para expandir nítida na tela de bloqueio
                new_hash = hash_art(&img.px);
                if new_track && !art_empty && new_hash == cur_hash && ret.vezes < 8 {
                    // a faixa mudou mas o app ainda manda a capa da anterior (Apple Music, issue #218): não grava essa
                    // nem trava a faixa; tenta de novo em ~700 ms (ou no próximo aviso)
                    ret.vezes += 1;
                    ret.logo = true;
                } else {
                    if (img.w < 360 || img.h < 360) && CAPA_BUSCA.load(Ordering::Relaxed) && !out.title.trim().is_empty() {
                        hi_upgrade = Some((out.title.clone(), out.artist.clone(), new_hash, img.w, img.h));
                    }
                    out.tint = art_tint(&img.px);
                    (out.aw, out.ah, out.art) = (img.w, img.h, img.px);
                    settled = true;
                    ret.vezes = 0;
                }
            }
            None if new_track && p.Thumbnail().is_err() && ret.vezes < 5 => {
                // o Spotify às vezes manda o título antes da capa: espera mais um pouco (5 x 0,7 s) antes de desistir
                ret.vezes += 1;
                ret.logo = true;
            }
            None => {
                let net = if new_track && CAPA_BUSCA.load(Ordering::Relaxed) { capa_da_internet(&out.title, &out.artist) } else { None };
                match net {
                    Some((w, h, px)) => {
                        let mut img = ui::Img { w, h, px };
                        ui::downscale(&mut img, 600);
                        new_hash = hash_art(&img.px);
                        out.tint = art_tint(&img.px);
                        (out.aw, out.ah, out.art) = (img.w, img.h, img.px);
                        log!("ilha: '{}' sem capa do app; capa da internet", out.title);
                    }
                    None if new_track => log!("ilha: '{}' sem capa", out.title),
                    None => {}
                }
                settled = true;
                ret.vezes = 0;
            }
        }
    }
    let mut anim_track_changed = false;
    with_m(|m| {
        if out.has && settled && need_art {
            // faixa nova (ou a capa chegou depois)
            m.md.art = std::mem::take(&mut out.art);
            (m.md.aw, m.md.ah, m.md.tint) = (out.aw, out.ah, out.tint);
            m.md.art_gen = m.md.art_gen.wrapping_add(1);
            m.art_hash = new_hash; // 0 quando a faixa nova não tem capa: a da anterior não vale mais
        }
        if m.md.title != out.title
            || m.md.artist != out.artist
            || m.md.album != out.album
            || (!out.has && !m.md.anim_mp4.is_empty())
        {
            anim_track_changed = out.has && !out.title.trim().is_empty();
            if !m.md.anim_mp4.is_empty() {
                m.md.anim_mp4.clear();
                m.md.anim_gen = m.md.anim_gen.wrapping_add(1);
            }
        } else if out.has
            && !out.title.trim().is_empty()
            && m.md.anim_mp4.is_empty()
            && CAPA_BUSCA.load(Ordering::Relaxed)
            && crate::bloqueio_midia::anim_enabled()
            && crate::bloqueio_midia::anim_is_idle()
        {
            anim_track_changed = true;
        }
        if !new_track && out.playing && out.has && m.md.has && m.md.playing {
            let expected = live_playback_pos(m.md.pos, m.md.at, m.md.len, true, true, agora);
            if out.pos < expected && (expected - out.pos) < 1.8 {
                out.pos = expected;
            }
        }
        let (art, aw, ah, tint, gen, anim_mp4, anim_gen) = (
            std::mem::take(&mut m.md.art),
            m.md.aw,
            m.md.ah,
            m.md.tint,
            m.md.art_gen,
            std::mem::take(&mut m.md.anim_mp4),
            m.md.anim_gen,
        );
        m.md = Media { art, aw, ah, tint, art_gen: gen, anim_mp4, anim_gen, ..out.clone() };
    });
    if anim_track_changed {
        if !CAPA_BUSCA.load(Ordering::Relaxed) || !crate::bloqueio_midia::anim_enabled() {
            crate::bloqueio_midia::set_anim_progress(0, 0);
        } else {
            let at = out.title.clone();
            let aa = out.artist.clone();
            let aal = out.album.clone();
            std::thread::spawn(move || {
                static ANIM_CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Option<String>>>> = std::sync::OnceLock::new();
                let ck = format!("{}|{}|{}", at.trim().to_lowercase(), aa.trim().to_lowercase(), aal.trim().to_lowercase());
                let cached = ANIM_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new())).lock().unwrap().get(&ck).cloned();
                let res = match cached {
                    Some(v) => {
                        match &v {
                            Some(_) => crate::bloqueio_midia::set_anim_progress(2, 100),
                            None => crate::bloqueio_midia::set_anim_progress(3, 0),
                        }
                        v
                    }
                    None => {
                        crate::bloqueio_midia::set_anim_progress(0, 0);
                        let fetched = fetch_apple_motion_mp4(&at, &aa, &aal);
                        if fetched.is_none() {
                            crate::bloqueio_midia::set_anim_progress(3, 0);
                        }
                        ANIM_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new())).lock().unwrap().insert(ck, fetched.clone());
                        fetched
                    }
                };
                if let Some(mp4) = res {
                    let mut ok = false;
                    with_m(|m| {
                        if m.md.has && m.md.title == at && m.md.artist == aa {
                            m.md.anim_mp4 = mp4;
                            m.md.anim_gen = m.md.anim_gen.wrapping_add(1);
                            ok = true;
                        }
                    });
                    if ok {
                        sync_auth_media();
                    }
                }
            });
        }
    }
    if out.has && settled {
        *last_key = key; // só trava a faixa com a capa resolvida
        if let Some((ht, ha, orig_hash, orig_w, orig_h)) = hi_upgrade {
            std::thread::spawn(move || {
                if let Some((nw, nh, npx)) = capa_da_internet(&ht, &ha) {
                    if nw > orig_w || nh > orig_h {
                        let mut hi = ui::Img { w: nw, h: nh, px: npx };
                        ui::downscale(&mut hi, 600);
                        let hi_hash = hash_art(&hi.px);
                        let hi_tint = art_tint(&hi.px);
                        let mut upgraded = false;
                        with_m(|m| {
                            if m.md.has && m.md.title == ht && m.md.artist == ha && m.art_hash == orig_hash {
                                m.md.tint = hi_tint;
                                m.md.aw = hi.w;
                                m.md.ah = hi.h;
                                m.md.art = hi.px;
                                m.md.art_gen = m.md.art_gen.wrapping_add(1);
                                m.art_hash = hi_hash;
                                upgraded = true;
                            }
                        });
                        if upgraded {
                            sync_auth_media();
                        }
                    }
                }
            });
        }
    }
    Ok(())
}
fn media_thread() {
    let Ok(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|a| a.get()) else {
        log!("ilha: sem acesso aos controles de mídia do Windows");
        return;
    };
    let _ = mgr.CurrentSessionChanged(&wake_handler(true));
    let _ = mgr.SessionsChanged(&wake_handler(true));
    let mut ses: Option<GlobalSystemMediaTransportControlsSession> = None;
    let mut toks: (EventRegistrationToken, EventRegistrationToken, EventRegistrationToken) = Default::default();
    let mut last_key = String::new();
    let mut ret = Retentar::default();
    let mut rajada: VecDeque<u64> = VecDeque::new();
    let mut avisou_rajada = false;
    loop {
        let poll_timeline = LETRA_ATIVA.load(Ordering::Relaxed) && crate::letra::tem();
        let (rebind, cmds, timeline_only) = {
            sync_auth_media();
            let mut g = MMX.lock().unwrap();
            let playing = g.as_ref().is_some_and(|m| m.md.playing);
            let mut timeline_only = false;
            if playing && ret.logo {
                // capa atrasada (issue #218): acorda em ~700 ms para tentar de novo
                ret.logo = false;
                g = MCV.wait_timeout_while(g, std::time::Duration::from_millis(700), |m| !m.as_ref().is_some_and(|m| m.wake)).unwrap().0;
            } else if poll_timeline {
                // Só verifica a posição enquanto letras estão ativas: 4 Hz tocando, 1 Hz pausada.
                // Eventos normais continuam usando o caminho existente e juntando rajadas.
                let intervalo = if playing { std::time::Duration::from_millis(250) } else { std::time::Duration::from_secs(1) };
                let (g2, to) = MCV.wait_timeout_while(g, intervalo, |m| !m.as_ref().is_some_and(|m| m.wake)).unwrap();
                g = g2;
                timeline_only = to.timed_out();
            } else if playing {
                let (g2, to) = MCV.wait_timeout_while(g, std::time::Duration::from_secs(10), |m| !m.as_ref().is_some_and(|m| m.wake)).unwrap();
                g = g2;
                timeline_only = to.timed_out();
            } else {
                // nada tocando: olha de novo a cada 2 s (outro app pode ter começado sem virar a sessão "atual")
                let (g2, to) = MCV.wait_timeout_while(g, std::time::Duration::from_secs(2), |m| !m.as_ref().is_some_and(|m| m.wake)).unwrap();
                g = g2;
                if to.timed_out() {
                    if let Some(m) = g.as_mut() {
                        m.rebind = true;
                    }
                }
            }
            let m = g.get_or_insert_with(|| MediaShared { md: Media::default(), wake: false, rebind: true, cmds: Vec::new(), art_hash: 0 });
            m.wake = false;
            let r = m.rebind;
            m.rebind = false;
            if timeline_only {
                (false, Vec::new(), true)
            } else {
                (r, std::mem::take(&mut m.cmds), false)
            }
        };
        if timeline_only {
            if let Some(x) = &ses {
                if refresh_timeline(x).unwrap_or(false) {
                    // Recalcula a letra de imediato na Ilha e na barra de menus após saltos para frente ou para trás.
                    let _ = post(WM_IL_MEDIA, 2, 0);
                }
            }
            continue;
        }
        let lido_at = unsafe { GetTickCount64() };
        if rebind {
            let pick = pick_session(&mgr);
            let same = match (&pick, &ses) {
                (Some(a), Some(b)) => a.SourceAppUserModelId().ok() == b.SourceAppUserModelId().ok(),
                _ => false,
            };
            if !same {
                if let Some(o) = &ses {
                    let _ = o.RemoveMediaPropertiesChanged(toks.0);
                    let _ = o.RemovePlaybackInfoChanged(toks.1);
                    let _ = o.RemoveTimelinePropertiesChanged(toks.2);
                }
                ses = pick;
                if let Some(n) = &ses {
                    toks = (n.MediaPropertiesChanged(&wake_handler(false)).unwrap_or_default(), n.PlaybackInfoChanged(&wake_handler(false)).unwrap_or_default(), n.TimelinePropertiesChanged(&wake_handler(false)).unwrap_or_default());
                }
            }
        }
        let ok = match &ses {
            Some(x) => read_session(x, cmds, &mut last_key, &mut ret).is_ok(),
            None => {
                if !cmds.is_empty() {
                    log!("ilha: nenhuma sessão de mídia para o comando {}", cmds[0].0);
                }
                false
            }
        };
        if !ok {
            // sem sessão, ou ela fechando (o Windows devolve objetos nulos)
            with_m(|m| {
                m.md.has = false;
                m.md.playing = false;
            });
        }
        // GitHub #197: um WM_IL_MEDIA na fila por vez (cada um repinta o painel inteiro). Uma rajada de eventos do app
        // (alguns mandam dezenas ao pausar) enchia a fila da ilha mais rápido do que ela pintava, e o Shell parava de
        // responder ao mouse ("Não respondendo")
        if !MEDIA_NA_FILA.swap(true, Ordering::AcqRel) && !post(WM_IL_MEDIA, 0, 0) {
            MEDIA_NA_FILA.store(false, Ordering::Release);
        }
        crate::widgets::musica_mudou();
        // e no máximo ~20 leituras por segundo: os eventos que chegarem neste meio tempo viram uma leitura só
        let gasto = unsafe { GetTickCount64() } - lido_at;
        if gasto < 50 {
            std::thread::sleep(std::time::Duration::from_millis(50 - gasto));
        }
        rajada.push_back(lido_at);
        while rajada.front().is_some_and(|&t| lido_at - t > 5000) {
            rajada.pop_front();
        }
        if rajada.len() >= 60 && !avisou_rajada {
            avisou_rajada = true;
            log!("ilha: o app de mídia mandou {} eventos em 5 s (leituras juntadas)", rajada.len());
        }
    }
}
/// o que está tocando, para o widget da mesa
#[derive(Default)]
pub struct Tocando {
    pub has: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub aumid: String,
    pub art: Vec<u8>,
    pub aw: u32,
    pub ah: u32,
    pub art_gen: u32,
}
/// atualiza `t`; true se algo que aparece mudou (a posição da faixa não conta). A capa só é copiada quando é outra
pub fn tocando(t: &mut Tocando) -> bool {
    with_m(|m| {
        let d = &m.md;
        if t.has == d.has && t.playing == d.playing && t.art_gen == d.art_gen && t.title == d.title && t.artist == d.artist && t.aumid == d.aumid {
            return false;
        }
        if t.art_gen != d.art_gen {
            (t.art, t.aw, t.ah, t.art_gen) = (d.art.clone(), d.aw, d.ah, d.art_gen);
        }
        (t.has, t.playing) = (d.has, d.playing);
        (t.title, t.artist, t.aumid) = (d.title.clone(), d.artist.clone(), d.aumid.clone());
        true
    })
}
pub fn media_start() {
    if shell::foto() || M_THREAD.swap(true, Ordering::Relaxed) {
        return;
    }
    with_m(|m| {
        m.wake = true;
        m.rebind = true;
    });
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        media_thread();
    });
}
/// 1 tocar/pausar, 2 próxima, 3 anterior, 4 aleatório, outro: ir para o segundo `v`
pub fn media_cmd(c: i32, v: f64) {
    with_m(|m| {
        m.cmds.push((c, v));
        m.wake = true;
    });
    MCV.notify_all();
}
