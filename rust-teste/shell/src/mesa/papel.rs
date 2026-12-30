//! 桌面壁纸（从 mesa.rs 拆出）：读取注册表/多显示器壁纸、像素构建与缓存、切换揭示动画、
//! 后台载入与刷新。行为与拆分前一致，通过 `use super::*;` 使用父模块状态与导入。
#![allow(dead_code)]

use super::*;
// ------------------------------------------------------------------ papel de parede
#[derive(Clone, Default)]
pub(super) struct Wall {
    pub(super) path: String,
    pub(super) style: i32,
    pub(super) tile: bool,
    pub(super) bg: u32,
}
pub(super) fn read_wall() -> Wall {
    let mut w = Wall { style: 10, ..Default::default() };
    let d = "Control Panel\\Desktop";
    w.path = reg_str(HKEY_CURRENT_USER, d, "WallPaper").unwrap_or_default();
    if let Some(v) = reg_str(HKEY_CURRENT_USER, d, "WallpaperStyle") {
        w.style = v.trim().parse().unwrap_or(10);
    }
    w.tile = reg_str(HKEY_CURRENT_USER, d, "TileWallpaper").is_some_and(|v| v.trim() != "0");
    w.bg = match reg_str(HKEY_CURRENT_USER, "Control Panel\\Colors", "Background") {
        Some(v) => {
            let n: Vec<u32> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if n.len() == 3 {
                0xFF00_0000 | (n[0] << 16) | (n[1] << 8) | n[2]
            } else {
                0xFF00_0000
            }
        }
        None => 0xFF00_0000,
    };
    {
        // escolhido agora no Ajustes: vale até o Explorador gravar o mesmo no registro
        let mut g = WALL_NOW.lock().unwrap();
        if !g.is_empty() {
            if g.eq_ignore_ascii_case(&w.path) {
                g.clear();
            } else {
                w.path = g.clone();
            }
        }
    }
    // papel dinâmico escolhido (papel_din.rs): a mesa mostra o quadro parado dele, sempre preenchendo a tela como o
    // vídeo (vale também para o Mission Control, a troca de mesas e o fundo do vidro)
    if let Some(p) = crate::papel_din::parado() {
        w.path = p;
        w.style = 10;
        w.tile = false;
        return w;
    }
    if w.path.is_empty() || !std::path::Path::new(&w.path).exists() {
        let t = menubar::known_folder(&FOLDERID_RoamingAppData) + "\\Microsoft\\Windows\\Themes\\TranscodedWallpaper";
        if !w.path.is_empty() && std::path::Path::new(&t).exists() {
            w.path = t;
        }
    }
    w
}
/// Papel de parede por monitor (Ajustes > Papel de Parede > Aplicar em, 04/12/2026): o Ajustes grava
/// %APPDATA%\Shell\papel-monitores.txt ("\\.\DISPLAYn|l,t,r,b|caminho", todos os monitores) e o Windows recebe o de cada
/// monitor pelo IDesktopWallpaper. Sem o arquivo (o normal), todos usam o papel geral do Registro.
pub(super) fn papel_monitores() -> Vec<(String, RECT, String)> {
    let Ok(t) = std::fs::read_to_string(comum::data_path("papel-monitores.txt")) else { return Vec::new() };
    t.lines()
        .filter_map(|l| {
            let mut it = l.trim_start_matches('\u{feff}').splitn(3, '|');
            let (d, r, p) = (it.next()?, it.next()?, it.next()?);
            let n: Vec<i32> = r.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (n.len() == 4 && !p.is_empty()).then(|| (d.to_string(), RECT { left: n[0], top: n[1], right: n[2], bottom: n[3] }, p.to_string()))
        })
        .collect()
}
/// o papel do monitor com este retângulo: o do arquivo (pelo nome do monitor, senão pelo retângulo) ou o geral
pub(super) fn wall_for(r: &RECT, base: &Wall, lista: &[(String, RECT, String)]) -> Wall {
    if lista.is_empty() || crate::papel_din::parado().is_some() {
        return base.clone();
    }
    let device = unsafe {
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut mi as *mut _ as *mut MONITORINFO).as_bool() { from_w(&mi.szDevice) } else { String::new() }
    };
    let achado = lista.iter().find(|(d, _, _)| !device.is_empty() && d.eq_ignore_ascii_case(&device)).or_else(|| lista.iter().find(|(_, lr, _)| lr == r));
    match achado {
        Some((_, _, p)) if std::path::Path::new(p).exists() => Wall { path: p.clone(), ..base.clone() },
        _ => base.clone(),
    }
}
/// a chave do papel por monitor para notar troca (o arquivo e a data dele)
pub(super) fn papel_monitores_key() -> String {
    std::fs::metadata(comum::data_path("papel-monitores.txt")).and_then(|m| m.modified()).map(|t| format!("{t:?}")).unwrap_or_default()
}
/// o "caminho" do papel do System 1 (não é arquivo): o xadrez de 1 pixel no lugar do papel de parede do Windows
const PONTILHADO_S1: &str = "*system1-pontilhado*";
/// System 1: o cinza de 50 % da mesa do Mac de 1984, pixels pretos e brancos alternados (BGRA)
pub fn pontilhado_s1(ww: i32, hh: i32) -> Vec<u32> {
    let (ww, hh) = (ww.max(0) as usize, hh.max(0) as usize);
    let mut px = vec![0xFFFF_FFFFu32; ww * hh];
    for y in 0..hh {
        for x in ((y & 1)..ww).step_by(2) {
            px[y * ww + x] = 0xFF00_0000;
        }
    }
    px
}
/// o papel de parede montado na tela W × H (BGRA), no estilo do Windows (preencher, ajustar, esticar, centralizar, lado a lado)
pub(super) fn build_wall_px(ww: i32, hh: i32, wl: &Wall) -> Vec<u32> {
    if wl.path == PONTILHADO_S1 {
        return pontilhado_s1(ww, hh);
    }
    let mut px = vec![wl.bg; (ww * hh) as usize];
    if wl.path.is_empty() {
        return px;
    }
    unsafe {
        let Ok(wic) = CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) else { return px };
        let r = (|| -> Result<()> {
            let dec = wic.CreateDecoderFromFilename(pc(&wz(&wl.path)), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            let fr = dec.GetFrame(0)?;
            let cv = wic.CreateFormatConverter()?;
            cv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let (mut iw, mut ih) = (0, 0);
            cv.GetSize(&mut iw, &mut ih)?;
            if iw == 0 || ih == 0 {
                return Ok(());
            }
            let (kx, ky) = (ww as f64 / iw as f64, hh as f64 / ih as f64);
            let tile = wl.style == 0 && wl.tile;
            let (mut sw, mut sh) = (iw as i32, ih as i32);
            match if tile { -1 } else { wl.style } {
                2 => (sw, sh) = (ww, hh),
                6 => {
                    let k = kx.min(ky);
                    (sw, sh) = ((iw as f64 * k).round() as i32, (ih as f64 * k).round() as i32);
                }
                0 | -1 => {}
                _ => {
                    let k = kx.max(ky);
                    (sw, sh) = ((iw as f64 * k).round() as i32, (ih as f64 * k).round() as i32);
                }
            }
            let src: IWICBitmapSource = if sw != iw as i32 || sh != ih as i32 {
                let scl = wic.CreateBitmapScaler()?;
                let mode = if ((sw * sh) as u32) < iw * ih { WICBitmapInterpolationModeFant } else { WICBitmapInterpolationModeHighQualityCubic };
                scl.Initialize(&cv, sw as u32, sh as u32, mode)?;
                scl.cast()?
            } else {
                cv.cast()?
            };
            let mut blit = |ox: i32, oy: i32| {
                let (x0, y0, x1, y1) = (ox.max(0), oy.max(0), ww.min(ox + sw), hh.min(oy + sh));
                if x1 <= x0 || y1 <= y0 {
                    return;
                }
                let rc = WICRect { X: x0 - ox, Y: y0 - oy, Width: x1 - x0, Height: y1 - y0 };
                let start = (y0 * ww + x0) as usize;
                let size = (((y1 - y0 - 1) * ww + (x1 - x0)) * 4) as usize;
                let dst = std::slice::from_raw_parts_mut(px.as_mut_ptr().add(start) as *mut u8, size);
                let _ = src.CopyPixels(&rc, (ww * 4) as u32, dst);
            };
            if tile {
                let mut y = 0;
                while y < hh {
                    let mut x = 0;
                    while x < ww {
                        blit(x, y);
                        x += sw;
                    }
                    y += sh;
                }
            } else {
                blit((ww - sw) / 2, (hh - sh) / 2);
            }
            Ok(())
        })();
        if r.is_err() {
            log!("mesa: papel de parede ilegível: {}", wl.path);
        }
    }
    px
}
const WALL_CACHE_MAX_ENTRIES: usize = 6;
const WALL_CACHE_MAX_BYTES: usize = 48 * 1024 * 1024;
const TRANSIENT_WALL_KEY_BIT: usize = 1usize << (usize::BITS - 1);

pub(super) struct CachedWall {
    key: String,
    w: i32,
    h: i32,
    px: Arc<Vec<u32>>,
}

fn wall_cache_get_or_insert_with_limits<F>(
    cache: &mut Vec<CachedWall>,
    key: &str,
    w: i32,
    h: i32,
    max_entries: usize,
    max_bytes: usize,
    build: F,
) -> Arc<Vec<u32>>
where
    F: FnOnce() -> Vec<u32>,
{
    if let Some(pos) = cache.iter().position(|c| c.key == key && c.w == w && c.h == h) {
        let hit = cache.remove(pos);
        let px = Arc::clone(&hit.px);
        cache.push(hit);
        return px;
    }
    let px = Arc::new(build());
    if max_entries > 0 && !key.is_empty() {
        cache.push(CachedWall { key: key.to_string(), w, h, px: Arc::clone(&px) });
        let total_bytes = |items: &[CachedWall]| -> usize {
            items.iter().map(|c| c.px.len().saturating_mul(std::mem::size_of::<u32>())).sum()
        };
        while cache.len() > 1 && (cache.len() > max_entries || total_bytes(cache) > max_bytes) {
            cache.remove(0);
        }
    }
    px
}

fn wall_cache_get_or_insert<F>(
    cache: &mut Vec<CachedWall>,
    key: &str,
    w: i32,
    h: i32,
    build: F,
) -> Arc<Vec<u32>>
where
    F: FnOnce() -> Vec<u32>,
{
    wall_cache_get_or_insert_with_limits(cache, key, w, h, WALL_CACHE_MAX_ENTRIES, WALL_CACHE_MAX_BYTES, build)
}

fn build_wall_cached(ww: i32, hh: i32, wl: &Wall, dc: HDC, key: &str, cache: &mut Vec<CachedWall>) -> (HBITMAP, Arc<Vec<u32>>) {
    let px = wall_cache_get_or_insert(cache, key, ww, hh, || {
        let mut data = build_wall_px(ww, hh, wl);
        for c in data.iter_mut() {
            *c |= 0xFF00_0000;
        }
        data
    });
    unsafe {
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ww,
                biHeight: -hh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(hb) = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return (HBITMAP::default(), px);
        };
        if !bits.is_null() && px.len() == (ww.max(0) as usize).saturating_mul(hh.max(0) as usize) {
            std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
        }
        (hb, px)
    }
}

fn build_wall(ww: i32, hh: i32, wl: &Wall, dc: HDC) -> HBITMAP {
    let mut dummy = Vec::new();
    build_wall_cached(ww, hh, wl, dc, "", &mut dummy).0
}

fn stable_wall_hash(wall_id: &str, w: i32, h: i32) -> usize {
    let mut h64: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in wall_id.as_bytes() {
        h64 ^= b as u64;
        h64 = h64.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &b in &w.to_le_bytes() {
        h64 ^= b as u64;
        h64 = h64.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &b in &h.to_le_bytes() {
        h64 ^= b as u64;
        h64 = h64.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let masked = (h64 as usize) & !TRANSIENT_WALL_KEY_BIT;
    if masked == 0 { 1 } else { masked }
}

pub(super) fn mon_wall_identity(m: &Mon) -> (usize, bool) {
    if m.reveal.is_none() && !m.wall_id.is_empty() {
        (stable_wall_hash(&m.wall_id, m.r.right - m.r.left, m.r.bottom - m.r.top), true)
    } else {
        let raw = (m.wall.0 as usize).wrapping_add(m.frame_generation.rotate_left(17)) & !TRANSIENT_WALL_KEY_BIT;
        (TRANSIENT_WALL_KEY_BIT | raw.max(1), false)
    }
}

pub fn papel_identity() -> Option<(usize, RECT, bool)> {
    let p = primary()?;
    if p.wall.is_invalid() || p.wall_dc.is_invalid() {
        return None;
    }
    let (id, settled) = mon_wall_identity(p);
    Some((id, p.r, settled))
}

pub fn is_revealing() -> bool {
    s().mons.iter().any(|m| m.reveal.is_some())
}

pub(super) const REVEAL_TIMER: usize = 0x5741;
pub(super) struct WallReveal {
    target: HBITMAP,
    target_id: String,
    target_px: Arc<Vec<u32>>,
    from_px: Arc<Vec<u32>>,
    center: (i32, i32),
    started: std::time::Instant,
    last_r: f32,
    last_glass_ms: u32,
}
impl Drop for WallReveal {
    fn drop(&mut self) {
        if !self.target.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.target);
            }
        }
    }
}

fn should_defer_workspace_transition(slide_active: bool, mc_blocking_reveal: bool) -> bool {
    slide_active || mc_blocking_reveal
}

pub(super) fn workspace_transition_deferred() -> bool {
    should_defer_workspace_transition(
        crate::espaco_slide::is_active(),
        crate::missioncontrol::is_blocking_reveal(),
    )
}

fn observe_workspace() -> bool {
    if workspace_transition_deferred() {
        return false;
    }
    if let Some(id) = crate::espacos::active_id() {
        if s().workspace.replace(id).is_some_and(|old| old != id) {
            s().workspace_changed = Some(std::time::Instant::now());
            crate::sombras::workspace_changed();
            widgets::workspace_enter();
            crate::missioncontrol::on_workspace_changed();
            return true;
        }
    }
    false
}

pub fn sync_workspace_change() -> bool {
    if workspace_transition_deferred() {
        return false;
    }
    if observe_workspace() {
        if desk_exists() {
            load_wallpapers();
        }
        return true;
    }
    false
}

unsafe fn finish_mon_reveal(m: &mut Mon) -> bool {
    let Some(mut rev) = m.reveal.take() else {
        return false;
    };
    let _ = KillTimer(m.h, REVEAL_TIMER);
    // Replace the bitmap as well: glass/menubar caches use its handle as identity.
    let target = std::mem::take(&mut rev.target);
    SelectObject(m.wall_dc, target);
    if !m.wall.is_invalid() {
        let _ = DeleteObject(m.wall);
    }
    m.wall = target;
    m.wall_id = std::mem::take(&mut rev.target_id);
    m.wall_px = Some(std::mem::take(&mut rev.target_px));
    m.paused_reveal = false;
    m.frame_generation = m.frame_generation.wrapping_add(1);
    invalidate(m);
    true
}

pub fn pause_reveal_for_slide() {
    let mut primary_finished = false;
    for m in s().mons.iter_mut() {
        if unsafe { finish_mon_reveal(m) } && m.primary {
            primary_finished = true;
        }
    }
    if primary_finished {
        crate::backdrop::rg::papel_trocou();
        menubar::apply_theme();
    }
}

pub fn resume_after_slide_cancel() {
    if workspace_transition_deferred() || !desk_exists() {
        return;
    }
    if s().mons.iter().any(|m| m.paused_reveal && m.reveal.is_none()) {
        s().workspace_changed = Some(std::time::Instant::now());
        load_wallpapers();
    }
}

fn normalize_wall_key(
    path: &str,
    style: i32,
    tile: bool,
    bg: u32,
    modified: Option<std::time::SystemTime>,
) -> String {
    let norm_path = path.trim().replace('/', "\\").to_lowercase();
    format!("{norm_path}|{style}|{tile}|{bg}|{modified:?}")
}

fn read_wall_effective(prefer_desktop_reg: bool) -> Wall {
    let mut wl = read_wall();
    if prefer_desktop_reg && WALL_NOW.lock().unwrap().is_empty() && crate::papel_din::parado().is_none() {
        let desktop_path = s()
            .workspace
            .or_else(crate::espacos::active_id)
            .and_then(|id| crate::espacos::desktop_wallpaper(&id));
        if let Some(p) = desktop_path {
            if std::path::Path::new(&p).exists() {
                wl.path = p;
            }
        }
    }
    wl
}

pub(super) unsafe fn dib_section(hb: HBITMAP, w: i32, h: i32) -> Option<DIBSECTION> {
    if hb.is_invalid() || w <= 0 || h <= 0 {
        return None;
    }
    let mut ds = DIBSECTION::default();
    let got = GetObjectW(hb, std::mem::size_of::<DIBSECTION>() as i32, Some(&mut ds as *mut _ as *mut _));
    if got < std::mem::size_of::<DIBSECTION>() as i32 {
        return None;
    }
    if ds.dsBm.bmWidth != w
        || ds.dsBm.bmHeight != h
        || ds.dsBmih.biHeight.abs() != h
        || ds.dsBm.bmBitsPixel != 32
        || ds.dsBm.bmWidthBytes != w * 4
        || ds.dsBm.bmBits.is_null()
    {
        return None;
    }
    Some(ds)
}

unsafe fn dib_pixels_copy(hb: HBITMAP, w: i32, h: i32) -> Option<Vec<u32>> {
    let _ = GdiFlush();
    let ds = dib_section(hb, w, h)?;
    let len = (w as usize).checked_mul(h as usize)?;
    Some(std::slice::from_raw_parts(ds.dsBm.bmBits as *const u32, len).to_vec())
}

#[inline]
fn lerp_bgra_opaque(from: u32, to: u32, t: f32) -> u32 {
    let f = (t.clamp(0.0, 1.0) * 256.0).round() as u32;
    let inv = 256 - f;
    let b = (((from & 0xFF) * inv + (to & 0xFF) * f + 128) >> 8) & 0xFF;
    let g = ((((from >> 8) & 0xFF) * inv + ((to >> 8) & 0xFF) * f + 128) >> 8) & 0xFF;
    let r = ((((from >> 16) & 0xFF) * inv + ((to >> 16) & 0xFF) * f + 128) >> 8) & 0xFF;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

fn reveal_center(w: i32, h: i32, seed: u64) -> (i32, i32) {
    let coord = |v: u32, span: i32| (span as f32 * (0.35 + 0.30 * (v as f32 / u32::MAX as f32))) as i32;
    (coord(seed as u32, w), coord((seed >> 32) as u32, h))
}

fn reveal_radius_f32(w: i32, h: i32, x: i32, y: i32, progress: f32) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    let e = t * t * t * (t * (6.0 * t - 15.0) + 10.0);
    let reach = (x.max(w - x) as f32).hypot(y.max(h - y) as f32) + 3.0;
    2.0 + reach * e
}

fn blend_reveal_annulus(
    dst: &mut [u32],
    from: &[u32],
    target: &[u32],
    w: i32,
    h: i32,
    cx: i32,
    cy: i32,
    prev_r: f32,
    r: f32,
    feather: f32,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let need = (w as usize).saturating_mul(h as usize);
    if dst.len() < need || from.len() < need || target.len() < need {
        return;
    }
    let feather = feather.max(0.5);
    let r_outer = r + feather;
    let r_inner = (r - feather).max(0.0);
    let r_skip = (prev_r - feather - 1.5).max(0.0);
    let r_outer2 = r_outer * r_outer;
    let r_inner2 = r_inner * r_inner;
    let r_skip2 = r_skip * r_skip;
    let span = r_outer.ceil() as i32 + 1;
    let y0 = (cy - span).max(0);
    let y1 = (cy + span).min(h - 1);
    let inv_width = 1.0 / (2.0 * feather);
    for py in y0..=y1 {
        let dy = (py - cy) as f32;
        let dy2 = dy * dy;
        if dy2 > r_outer2 {
            continue;
        }
        let row = (py as usize) * (w as usize);
        let outer_dx = (r_outer2 - dy2).max(0.0).sqrt().ceil() as i32 + 1;
        let skip_dx = if dy2 < r_skip2 { ((r_skip2 - dy2).sqrt().floor() as i32 - 1).max(-1) } else { -1 };
        let skip_safe = if dy2 < r_skip2 { (r_skip2 - dy2).sqrt().ceil() as i32 + 1 } else { 0 };
        let inner_safe = if dy2 < r_inner2 && r_skip <= r_inner {
            ((r_inner2 - dy2).sqrt().floor() as i32 - 1).max(-1)
        } else {
            -1
        };

        let mut paint_span = |sx: i32, ex: i32, is_left: bool| {
            let sx = sx.max(0);
            let ex = ex.min(w - 1);
            if sx > ex {
                return;
            }
            let (solid_lo, solid_hi) = if inner_safe >= 0 {
                if skip_safe == 0 {
                    (sx.max(cx - inner_safe), ex.min(cx + inner_safe))
                } else if is_left {
                    (sx.max(cx - inner_safe), ex.min(cx - skip_safe))
                } else {
                    (sx.max(cx + skip_safe), ex.min(cx + inner_safe))
                }
            } else {
                (1, 0)
            };
            let scalar = |dst: &mut [u32], from_px: i32, to_px: i32| {
                for px in from_px..=to_px {
                    let dx = (px - cx) as f32;
                    let d2 = dx * dx + dy2;
                    if d2 > r_outer2 || d2 < r_skip2 {
                        continue;
                    }
                    let idx = row + px as usize;
                    if d2 <= r_inner2 {
                        dst[idx] = target[idx];
                    } else {
                        let dist = d2.sqrt();
                        let a = ((r_outer - dist) * inv_width).clamp(0.0, 1.0);
                        dst[idx] = lerp_bgra_opaque(from[idx], target[idx], a);
                    }
                }
            };
            if solid_lo <= solid_hi {
                if sx < solid_lo {
                    scalar(dst, sx, solid_lo - 1);
                }
                dst[row + solid_lo as usize..=row + solid_hi as usize]
                    .copy_from_slice(&target[row + solid_lo as usize..=row + solid_hi as usize]);
                if solid_hi < ex {
                    scalar(dst, solid_hi + 1, ex);
                }
            } else {
                scalar(dst, sx, ex);
            }
        };

        if skip_dx < 0 {
            paint_span(cx - outer_dx, cx + outer_dx, true);
        } else {
            paint_span(cx - outer_dx, cx - skip_dx, true);
            paint_span(cx + skip_dx.max(1), cx + outer_dx, false);
        }
    }
}

#[cfg(test)]
mod icone_da_pasta_tests {
    use super::*;

    #[test]
    fn windows_folder_icons_are_not_a_user_choice() {
        let dir = std::env::temp_dir().join(format!("nova-icone-pasta-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.to_string_lossy().into_owned();
        let grava = |t: &str| {
            let mut b = vec![0xFF, 0xFE];
            b.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
            std::fs::write(dir.join("desktop.ini"), b).unwrap();
            (icone_proprio(&p), icone_do_windows(&p))
        };
        let nome = grava("[.ShellClassInfo]\r\nLocalizedResourceName=@%SystemRoot%\\system32\\shell32.dll,-21770\r\n");
        let windows = grava("[.ShellClassInfo]\r\nIconResource=%SystemRoot%\\system32\\imageres.dll,-112\r\nIconFile=%SystemRoot%\\system32\\shell32.dll\r\nIconIndex=-235\r\n");
        let usuario = grava("[.ShellClassInfo]\r\nIconResource=C:\\Icones\\azul.ico,0\r\n");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(nome, (false, false));
        assert_eq!(windows, (true, true));
        assert_eq!(usuario, (true, false));
    }
}

#[cfg(test)]
mod mesa_reveal_tests {
    use super::*;

    #[test]
    fn workspace_reveal_covers_every_corner_even_off_center() {
        for (width, height) in [(3840, 2160), (1080, 1920)] {
            let (x, y) = (width / 5, height * 4 / 5);
            let r0 = reveal_radius_f32(width, height, x, y, 0.0);
            let r25 = reveal_radius_f32(width, height, x, y, 0.25);
            let r50 = reveal_radius_f32(width, height, x, y, 0.5);
            let radius = reveal_radius_f32(width, height, x, y, 1.0);
            assert_eq!(r0, 2.0);
            assert!(r0 < r25 && r25 < r50 && r50 < radius);
            for (cx, cy) in [(0, 0), (width, 0), (0, height), (width, height)] {
                assert!(((cx - x) as f32).hypot((cy - y) as f32) <= radius);
            }
        }
    }

    #[test]
    fn normalize_wall_key_normalizes_case_and_slashes() {
        let a = normalize_wall_key("  C:/Users/Test/Wall.PNG ", 10, false, 0xFF00_0000, None);
        let b = normalize_wall_key("c:\\users\\test\\wall.png", 10, false, 0xFF00_0000, None);
        assert_eq!(a, b);
    }

    #[test]
    fn should_defer_workspace_transition_blocks_during_slide_or_mc_close() {
        assert!(!should_defer_workspace_transition(false, false));
        assert!(should_defer_workspace_transition(true, false));
        assert!(should_defer_workspace_transition(false, true));
        assert!(should_defer_workspace_transition(true, true));
    }

    #[test]
    fn blend_reveal_annulus_smooths_edge_and_preserves_continuity_on_interrupt() {
        let (w, h) = (32, 32);
        let from = vec![0xFF00_0000u32; (w * h) as usize];
        let target = vec![0xFFFF_FFFFu32; (w * h) as usize];
        let mut dst = from.clone();

        blend_reveal_annulus(&mut dst, &from, &target, w, h, 16, 16, 0.0, 6.0, 2.5);
        // Center is fully target
        assert_eq!(dst[(16 * w + 16) as usize], 0xFFFF_FFFF);
        // Edge pixel at dist == 6.0 (between r-2.5 and r+2.5) is blended
        let edge = dst[(16 * w + 22) as usize] & 0xFF;
        assert!(edge > 0 && edge < 255);
        // Outside pixel at dist == 14 is still from
        assert_eq!(dst[(16 * w + 30) as usize], 0xFF00_0000);

        // Interruption: start a new reveal using the interrupted dst as new from
        let target2 = vec![0xFF00_00FFu32; (w * h) as usize];
        let interrupted_from = dst.clone();
        blend_reveal_annulus(&mut dst, &interrupted_from, &target2, w, h, 8, 8, 0.0, 3.0, 2.5);
        // New center gets target2, while old untouched region preserves interrupted state
        assert_eq!(dst[(8 * w + 8) as usize], 0xFF00_00FF);
        assert_eq!(dst[(16 * w + 16) as usize], 0xFFFF_FFFF);
    }

    #[test]
    fn dib_section_reads_top_down_create_dib_section() {
        unsafe {
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 64,
                    biHeight: -32,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let hb = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            assert!(!hb.is_invalid() && !bits.is_null());
            let slice = std::slice::from_raw_parts_mut(bits as *mut u32, 64 * 32);
            slice[0] = 0xFF12_3456;
            slice[64 * 32 - 1] = 0xFF65_4321;
            assert!(dib_section(hb, 64, 32).is_some());
            let copied = dib_pixels_copy(hb, 64, 32).expect("dib_pixels_copy should read top-down DIB");
            assert_eq!(copied.len(), 64 * 32);
            assert_eq!(copied[0], 0xFF12_3456);
            assert_eq!(copied[64 * 32 - 1], 0xFF65_4321);
            let _ = DeleteObject(hb);
        }
    }

    #[test]
    fn reveal_center_stays_near_center_and_varies() {
        let (w, h) = (1920, 1080);
        let seeds = [0u64, 0x1234_5678_9ABC_DEF0, 0xDEAD_BEEF_CAFE_BABE, u64::MAX];
        let mut centers = Vec::new();
        for seed in seeds {
            let (cx, cy) = reveal_center(w, h, seed);
            assert!(cx >= (w as f32 * 0.35) as i32 && cx <= (w as f32 * 0.65) as i32);
            assert!(cy >= (h as f32 * 0.35) as i32 && cy <= (h as f32 * 0.65) as i32);
            centers.push((cx, cy));
        }
        assert!(centers.windows(2).any(|p| p[0] != p[1]));
    }

    #[test]
    fn blend_reveal_annulus_matches_reference_per_pixel() {
        fn naive_ref(
            dst: &mut [u32],
            from: &[u32],
            target: &[u32],
            w: i32,
            h: i32,
            cx: i32,
            cy: i32,
            prev_r: f32,
            r: f32,
            feather: f32,
        ) {
            let feather = feather.max(0.5);
            let r_outer = r + feather;
            let r_inner = (r - feather).max(0.0);
            let r_skip = (prev_r - feather - 1.5).max(0.0);
            let r_outer2 = r_outer * r_outer;
            let r_inner2 = r_inner * r_inner;
            let r_skip2 = r_skip * r_skip;
            let inv_width = 1.0 / (2.0 * feather);
            for py in 0..h {
                let dy = (py - cy) as f32;
                let dy2 = dy * dy;
                let row = (py as usize) * (w as usize);
                for px in 0..w {
                    let dx = (px - cx) as f32;
                    let d2 = dx * dx + dy2;
                    if d2 > r_outer2 || d2 < r_skip2 {
                        continue;
                    }
                    let idx = row + px as usize;
                    if d2 <= r_inner2 {
                        dst[idx] = target[idx];
                    } else {
                        let a = ((r_outer - d2.sqrt()) * inv_width).clamp(0.0, 1.0);
                        dst[idx] = lerp_bgra_opaque(from[idx], target[idx], a);
                    }
                }
            }
        }

        let (w, h) = (97, 73);
        let from: Vec<u32> = (0..(w * h) as u32).map(|i| 0xFF10_0000 | (i.wrapping_mul(17) & 0x00FF_FFFF)).collect();
        let target: Vec<u32> = (0..(w * h) as u32).map(|i| 0xFF20_0000 | (i.wrapping_mul(31) & 0x00FF_FFFF)).collect();
        for &(cx, cy, prev_r, r) in &[(48, 36, 0.0, 18.5), (5, 4, 12.0, 40.0), (92, 68, 25.0, 130.0)] {
            let mut got = from.clone();
            let mut want = from.clone();
            blend_reveal_annulus(&mut got, &from, &target, w, h, cx, cy, prev_r, r, 2.5);
            naive_ref(&mut want, &from, &target, w, h, cx, cy, prev_r, r, 2.5);
            assert_eq!(got, want, "mismatch for ({cx},{cy}) {prev_r}->{r}");
        }
    }

    #[test]
    fn wall_cache_lru_reuses_and_enforces_byte_and_entry_limits() {
        let mut cache = Vec::new();
        let mut builds = 0usize;
        let a = wall_cache_get_or_insert_with_limits(&mut cache, "a", 2, 2, 3, 64, || {
            builds += 1;
            vec![1; 4]
        });
        let b = wall_cache_get_or_insert_with_limits(&mut cache, "b", 2, 2, 3, 64, || {
            builds += 1;
            vec![2; 4]
        });
        let c = wall_cache_get_or_insert_with_limits(&mut cache, "c", 2, 2, 3, 64, || {
            builds += 1;
            vec![3; 4]
        });
        assert_eq!(builds, 3);
        assert_eq!(cache.len(), 3);
        // Hit "a" promotes it to MRU and avoids rebuilding
        let a2 = wall_cache_get_or_insert_with_limits(&mut cache, "a", 2, 2, 3, 64, || {
            builds += 1;
            vec![99; 4]
        });
        assert_eq!(builds, 3);
        assert!(Arc::ptr_eq(&a, &a2));
        // Inserting "d" evicts LRU ("b"), keeping "c" and "a"
        let _d = wall_cache_get_or_insert_with_limits(&mut cache, "d", 2, 2, 3, 64, || {
            builds += 1;
            vec![4; 4]
        });
        assert!(!cache.iter().any(|x| x.key == "b"));
        assert!(cache.iter().any(|x| x.key == "a"));
        assert!(cache.iter().any(|x| x.key == "c"));
        let _ = b;
        let _ = c;

        // Byte budget eviction: each 4-u32 entry is 16 bytes; max_bytes=32 keeps at most 2 entries even when max_entries=6
        let _e = wall_cache_get_or_insert_with_limits(&mut cache, "e", 2, 2, 6, 32, || vec![5; 4]);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.last().unwrap().key, "e");
    }

    #[test]
    fn stable_wall_hash_is_deterministic_and_clears_transient_bit() {
        let h1 = stable_wall_hash("c:\\wall\\a.png|10|false|0|None", 1920, 1080);
        let h2 = stable_wall_hash("c:\\wall\\a.png|10|false|0|None", 1920, 1080);
        let h3 = stable_wall_hash("c:\\wall\\b.png|10|false|0|None", 1920, 1080);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_ne!(h1, 0);
        assert_eq!(h1 & TRANSIENT_WALL_KEY_BIT, 0);
    }
}

pub(super) fn reveal_frame(m: &mut Mon) -> bool {
    let duration = 0.75 * crate::anim::velocidade().max(0.5);
    let (t, x, y, prev_r) = {
        let Some(anim) = &m.reveal else { return false };
        (
            (anim.started.elapsed().as_secs_f32() / duration).min(1.0),
            anim.center.0,
            anim.center.1,
            anim.last_r,
        )
    };
    let (w, h) = (m.r.right - m.r.left, m.r.bottom - m.r.top);
    let r = reveal_radius_f32(w, h, x, y, t);
    unsafe {
        if t < 1.0 {
            let need = (w.max(0) as usize).saturating_mul(h.max(0) as usize);
            let used_aa = if let Some(anim) = m.reveal.as_ref() {
                if anim.from_px.len() == need {
                    if let (Some(dst_ds), Some(src_ds)) = (dib_section(m.wall, w, h), dib_section(anim.target, w, h)) {
                        let _ = GdiFlush();
                        let dst = std::slice::from_raw_parts_mut(dst_ds.dsBm.bmBits as *mut u32, need);
                        let src = std::slice::from_raw_parts(src_ds.dsBm.bmBits as *const u32, need);
                        blend_reveal_annulus(dst, &anim.from_px, src, w, h, x, y, prev_r, r, 2.5);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if !used_aa {
                if let Some(anim) = m.reveal.as_ref() {
                    let src = CreateCompatibleDC(m.wall_dc);
                    if !src.is_invalid() {
                        let old = SelectObject(src, anim.target);
                        let ri = r.ceil() as i32;
                        let clip = CreateEllipticRgn(x - ri, y - ri, x + ri + 1, y + ri + 1);
                        SelectClipRgn(m.wall_dc, clip);
                        let _ = BitBlt(m.wall_dc, 0, 0, w, h, src, 0, 0, SRCCOPY);
                        SelectClipRgn(m.wall_dc, HRGN::default());
                        let _ = DeleteObject(clip);
                        SelectObject(src, old);
                        let _ = DeleteDC(src);
                    }
                }
            }
            let now_ms = GetTickCount();
            let mut update_glass = false;
            if let Some(anim) = m.reveal.as_mut() {
                anim.last_r = r;
                if m.primary && (anim.last_glass_ms == 0 || now_ms.wrapping_sub(anim.last_glass_ms) >= 80) {
                    anim.last_glass_ms = now_ms.max(1);
                    update_glass = true;
                }
            }
            m.frame_generation = m.frame_generation.wrapping_add(1);
            if update_glass {
                crate::backdrop::rg::papel_trocou();
            }
            invalidate(m);
            return false;
        }
        if finish_mon_reveal(m) && m.primary {
            // fim da troca do papel: captura a mesa de novo, senão o vidro do Dock seguia mostrando
            // o papel antigo nas capturas guardadas (Discord, 16/12)
            crate::backdrop::rg::papel_novo();
            menubar::apply_theme();
        }
    }
    true
}

/// a data de modificação do papel de parede: Some(data) do cache (relida numa thread a cada 5 s); None = ainda não
/// lida (a thread lê e recarrega a mesa)
fn data_do_papel(path: &str) -> Option<Option<std::time::SystemTime>> {
    static DATAS: Mutex<Vec<(String, Option<std::time::SystemTime>, u64)>> = Mutex::new(Vec::new());
    static LENDO: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if path.is_empty() || shell::foto() || path == PONTILHADO_S1 {
        return Some(if path.is_empty() || path == PONTILHADO_S1 { None } else { std::fs::metadata(path).and_then(|m| m.modified()).ok() });
    }
    let agora = unsafe { GetTickCount64() };
    let achado = DATAS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == path).map(|x| (x.1, x.2));
    let vencido = achado.is_none_or(|(_, em)| agora.saturating_sub(em) > 5000);
    if vencido {
        let mut l = LENDO.lock().unwrap_or_else(|e| e.into_inner());
        if !l.iter().any(|x| x == path) {
            l.push(path.to_string());
            let p = path.to_string();
            let primeira = achado.is_none();
            std::thread::spawn(move || {
                let d = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
                let mudou = {
                    let mut v = DATAS.lock().unwrap_or_else(|e| e.into_inner());
                    let em = unsafe { GetTickCount64() };
                    match v.iter_mut().find(|x| x.0 == p) {
                        Some(x) => {
                            let m = x.1 != d;
                            (x.1, x.2) = (d, em);
                            m
                        }
                        None => {
                            v.push((p.clone(), d, em));
                            true
                        }
                    }
                };
                LENDO.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| *x != p);
                if mudou || primeira {
                    shell::na_interface(Box::new(load_wallpapers));
                }
            });
        }
    }
    achado.map(|(d, _)| d)
}
/// os papéis de parede decodificados numa thread (chave, largura, altura, pixels) e os que estão sendo lidos
static PAPEL_PRONTO: Mutex<Vec<(String, i32, i32, Vec<u32>)>> = Mutex::new(Vec::new());
static PAPEL_LENDO: Mutex<Vec<(String, i32, i32)>> = Mutex::new(Vec::new());
pub(super) fn load_wallpapers() {
    if workspace_transition_deferred() {
        return;
    }
    observe_workspace();
    let recent_switch = s().workspace_changed.is_some_and(|at| at.elapsed().as_secs_f32() < 3.0);
    let animate = !s().live && crate::anim::workspace_anims() && !comum::weather_sky::windows_reduces_motion() && recent_switch;
    let wl = read_wall_effective(recent_switch);
    let lista = papel_monitores();
    let mut any_immediate = false;
    let mut any_first_init = false;
    let mut any_changed = false;
    let mut wall_cache = std::mem::take(&mut s().wall_cache);
    for m in s().mons.iter_mut() {
        if m.wall_dc.is_invalid() {
            continue;
        }
        let (ww, hh) = (m.r.right - m.r.left, m.r.bottom - m.r.top);
        let mut wm = wall_for(&m.r, &wl, &lista);
        if liquid::system1_pontilhado() {
            wm.path = PONTILHADO_S1.into(); // System 1: a mesa pontilhada (o papel do Windows continua o mesmo)
        }
        // a data do arquivo numa thread (cache de 5 s): na thread da interface o papel num disco ocupado travava
        let Some(modified) = data_do_papel(&wm.path) else { continue };
        let key = normalize_wall_key(&wm.path, wm.style, wm.tile, wm.bg, modified);
        if m.reveal.as_ref().is_some_and(|r| r.target_id == key) {
            continue;
        }
        if m.reveal.is_none() && m.wall_id == key {
            continue;
        }
        // a imagem decodificada numa thread (um JPG de 4096 px levava ~0,8 s na thread da interface: o primeiro
        // desenho da mesa, e qualquer troca); até chegar fica o papel de antes (ou a cor sólida da mesa)
        if !shell::foto() && !key.is_empty() && !wall_cache.iter().any(|c| c.key == key && c.w == ww && c.h == hh) {
            let pronto = {
                let mut v = PAPEL_PRONTO.lock().unwrap_or_else(|e| e.into_inner());
                v.iter().position(|x| x.0 == key && x.1 == ww && x.2 == hh).map(|i| v.remove(i).3)
            };
            match pronto {
                Some(px) => {
                    let _ = wall_cache_get_or_insert(&mut wall_cache, &key, ww, hh, || px);
                }
                None => {
                    let mut lendo = PAPEL_LENDO.lock().unwrap_or_else(|e| e.into_inner());
                    if !lendo.iter().any(|x| x.0 == key && x.1 == ww && x.2 == hh) {
                        lendo.push((key.clone(), ww, hh));
                        let (k2, w2) = (key.clone(), wm.clone());
                        std::thread::spawn(move || {
                            unsafe {
                                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                            }
                            let mut data = build_wall_px(ww, hh, &w2);
                            for c in data.iter_mut() {
                                *c |= 0xFF00_0000;
                            }
                            PAPEL_PRONTO.lock().unwrap_or_else(|e| e.into_inner()).push((k2.clone(), ww, hh, data));
                            PAPEL_LENDO.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| !(x.0 == k2 && x.1 == ww && x.2 == hh));
                            shell::na_interface(Box::new(load_wallpapers));
                        });
                    }
                    continue;
                }
            }
        }
        let (nb, nb_px) = build_wall_cached(ww, hh, &wm, m.wall_dc, &key, &mut wall_cache);
        if nb.is_invalid() {
            continue;
        }
        let had_active_reveal = unsafe { finish_mon_reveal(m) };
        let initialized = had_active_reveal || !m.wall_id.is_empty() || m.paused_reveal;
        m.paused_reveal = false;
        any_changed = true;
        unsafe {
            let _ = KillTimer(m.h, REVEAL_TIMER);
            if animate && initialized {
                let need = (ww.max(0) as usize).saturating_mul(hh.max(0) as usize);
                let from_px = if m.reveal.is_none() {
                    if let Some(prev) = m.wall_px.as_ref().filter(|p| p.len() == need) {
                        Arc::clone(prev)
                    } else {
                        Arc::new(dib_pixels_copy(m.wall, ww, hh).unwrap_or_default())
                    }
                } else {
                    Arc::new(dib_pixels_copy(m.wall, ww, hh).unwrap_or_default())
                };
                use std::hash::{BuildHasher, RandomState};
                let seed = RandomState::new().hash_one((m.h.0 as usize, std::time::Instant::now()));
                let center = reveal_center(ww, hh, seed);
                if SetTimer(m.h, REVEAL_TIMER, comum::liquido::QUADRO_MS, None) != 0 {
                    log!("mesa: revelação circular ({ww}x{hh}, centro {},{}, aa={})", center.0, center.1, !from_px.is_empty());
                    m.wall_id.clear();
                    m.wall_px = None;
                    m.reveal = Some(WallReveal {
                        target: nb,
                        target_id: key,
                        target_px: nb_px,
                        from_px,
                        center,
                        started: std::time::Instant::now(),
                        last_r: 0.0,
                        last_glass_ms: 0,
                    });
                    continue;
                }
            }
            m.reveal = None;
            SelectObject(m.wall_dc, nb);
            if !m.wall.is_invalid() {
                let _ = DeleteObject(m.wall);
            }
        }
        m.wall = nb;
        m.wall_id = key;
        m.wall_px = Some(nb_px);
        m.frame_generation = m.frame_generation.wrapping_add(1);
        any_immediate = true;
        if !initialized {
            any_first_init = true;
        }
        invalidate(m);
    }
    s().wall_cache = wall_cache;
    if any_immediate {
        // papel novo (no arranque ou trocado): o vidro captura a mesa de novo, não só remonta
        crate::backdrop::rg::papel_novo();
        let _ = any_first_init;
    }
    if any_changed {
        log!("mesa: papel de parede {} (estilo {}{})", wl.path, wl.style, if wl.tile { ", lado a lado" } else { "" });
    }
    if any_immediate {
        menubar::apply_theme(); // a barra (transparente no Tahoe) refaz a cor do texto
    }
}
