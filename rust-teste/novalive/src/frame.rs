//! A tela como JPEG, na metade do tamanho: o que o modo em tempo real manda para o modelo ver.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::Graphics::Imaging::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use crate::Fluxo;

/// 画面粗指纹（24x14 亮度网格）：实时会话中只在画面明显变化时才发送新帧，省 token 与带宽
fn assinatura(pixels: &[u8], w: u32, h: u32) -> Vec<u8> {
    const GW: u32 = 24;
    const GH: u32 = 14;
    let mut sig = vec![0u8; (GW * GH) as usize];
    for gy in 0..GH {
        let sy = ((gy as u64 * h as u64) / GH as u64) as usize;
        for gx in 0..GW {
            let sx = ((gx as u64 * w as u64) / GW as u64) as usize;
            let i = ((sy * w as usize + sx) * 3) as usize;
            if i + 2 < pixels.len() {
                sig[(gy * GW + gx) as usize] = ((pixels[i] as u32 * 3 + pixels[i + 1] as u32 * 6 + pixels[i + 2] as u32) / 10) as u8;
            }
        }
    }
    sig
}

fn quadro_mudou(antes: &[u8], depois: &[u8]) -> bool {
    if antes.len() != depois.len() || antes.is_empty() {
        return true;
    }
    let diff = antes.iter().zip(depois.iter()).filter(|(a, b)| (**a as i32 - **b as i32).abs() >= 10).count();
    diff >= 4
}

fn capturar_interno() -> Result<(Vec<u8>, u32, u32, Vec<u8>), String> {
    unsafe {
        let tela = GetDC(None);
        if tela.0.is_null() {
            return Err("no screen".into());
        }
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        if w <= 0 || h <= 0 {
            ReleaseDC(None, tela);
            return Err("no screen size".into());
        }
        let memoria = CreateCompatibleDC(tela);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h; // de cima para baixo
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = match CreateDIBSection(memoria, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) if !bits.is_null() => b,
            _ => {
                DeleteDC(memoria);
                ReleaseDC(None, tela);
                return Err("could not create the screen buffer".into());
            }
        };
        let antes = SelectObject(memoria, HGDIOBJ(bmp.0));
        let ok = BitBlt(memoria, 0, 0, w, h, tela, 0, 0, SRCCOPY).is_ok();
        SelectObject(memoria, antes);
        if !ok {
            DeleteObject(HGDIOBJ(bmp.0));
            DeleteDC(memoria);
            ReleaseDC(None, tela);
            return Err("BitBlt failed".into());
        }
        // 预览帧最大宽度 1920（保留比例），比固定半分辨率更清晰，方便模型看清小图标/小字；
        // 工具坐标仍然使用全屏物理像素，模型做标注/点击前需要 see/zoom/find 或传 target。
        let (lw, lh) = if w as u32 > 1920 {
            let lw = 1920u32;
            let lh = ((h as u64 * lw as u64) / w as u64).max(1) as u32;
            (lw, lh)
        } else {
            (w as u32, h as u32)
        };
        let mut pixels = vec![0u8; (lw * lh * 3) as usize];
        let origem = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
        for y in 0..lh {
            let sy = ((y as u64 * h as u64) / lh as u64) as usize;
            for x in 0..lw {
                let sx = ((x as u64 * w as u64) / lw as u64) as usize;
                let i = (sy * w as usize + sx) * 4;
                let o = ((y * lw + x) * 3) as usize;
                pixels[o] = origem[i];
                pixels[o + 1] = origem[i + 1];
                pixels[o + 2] = origem[i + 2];
            }
        }
        DeleteObject(HGDIOBJ(bmp.0));
        DeleteDC(memoria);
        ReleaseDC(None, tela);
        let sig = assinatura(&pixels, lw, lh);
        let jpeg = jpeg_de(&pixels, lw, lh)?;
        Ok((jpeg, lw, lh, sig))
    }
}

/// pega o monitor principal e devolve (jpeg, largura, altura)
pub fn capturar() -> Result<(Vec<u8>, u32, u32), String> {
    let (j, w, h, _) = capturar_interno()?;
    Ok((j, w, h))
}

fn jpeg_de(pixels: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
  unsafe {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let fabrica: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER)
        .or_else(|_| CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER))
        .map_err(|e| format!("WIC is not available ({e})"))?;
    let bmp = fabrica
        .CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat24bppBGR, w * 3, pixels)
        .map_err(|e| format!("WIC bitmap ({e})"))?;
    let caminho = std::env::temp_dir().join(format!("nova-live-{}.jpg", std::process::id()));
    let p = comum::wz(&caminho.to_string_lossy());
    let fluxo = fabrica.CreateStream().map_err(|e| format!("WIC stream ({e})"))?;
    fluxo
        .InitializeFromFilename(comum::windows::core::PCWSTR(p.as_ptr()), 0x4000_0000) // GENERIC_WRITE
        .map_err(|e| format!("WIC file ({e})"))?;
    let enc = fabrica.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()).map_err(|e| format!("encoder ({e})"))?;
    enc.Initialize(&fluxo, WICBitmapEncoderNoCache).map_err(|e| format!("encoder init ({e})"))?;
    let mut quadro: Option<IWICBitmapFrameEncode> = None;
    enc.CreateNewFrame(&mut quadro, std::ptr::null_mut()).map_err(|e| format!("frame ({e})"))?;
    let quadro = quadro.ok_or("no frame")?;
    quadro.Initialize(None).map_err(|e| format!("frame init ({e})"))?;
    quadro.SetSize(w, h).map_err(|e| format!("size ({e})"))?;
    let mut formato = GUID_WICPixelFormat24bppBGR;
    quadro.SetPixelFormat(&mut formato).map_err(|e| format!("pixel format ({e})"))?;
    quadro.WriteSource(&bmp, std::ptr::null()).map_err(|e| format!("write ({e})"))?;
    quadro.Commit().map_err(|e| format!("commit ({e})"))?;
    enc.Commit().map_err(|e| format!("commit ({e})"))?;
    drop(fluxo);
    let dados = std::fs::read(&caminho).map_err(|e| format!("read jpeg ({e})"))?;
    let _ = std::fs::remove_file(&caminho);
    Ok(dados)
  }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn assinatura_e_mudanca_detectam_alteracao_de_tela() {
        // 24x14 像素画面，前 6 个采样点变化 -> 超过 4 个格子阈值，应当发送新帧
        let w = 24u32;
        let h = 14u32;
        let mut a = vec![20u8; (w * h * 3) as usize];
        let mut b = a.clone();
        for px in b.iter_mut().take(6 * 3) {
            *px = 200;
        }
        let sa = assinatura(&a, w, h);
        let sb = assinatura(&b, w, h);
        assert_eq!(sa.len(), 24 * 14);
        assert!(quadro_mudou(&sa, &sb), "明显画面变化应触发新帧");
        assert!(!quadro_mudou(&sa, &sa), "未变化不应重复发送");
        for px in a.iter_mut().take(3) {
            *px = 24;
        }
        assert!(!quadro_mudou(&sa, &assinatura(&a, w, h)), "极小噪声不应触发新帧");
    }
}

/// um fio que manda um quadro a cada 1/fps segundos ate `parar`
pub fn iniciar(tx: Sender<Fluxo>, parar: Arc<AtomicBool>, fps: u32) {
    let intervalo = Duration::from_millis(1000 / fps.clamp(1, 4) as u64);
    std::thread::spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        let mut ultimo: Option<std::time::Instant> = None;
        let mut ultimo_sig: Vec<u8> = Vec::new();
        let mut ultimo_envio: Option<std::time::Instant> = None;
        while !parar.load(Ordering::SeqCst) {
            if let Some(t) = ultimo {
                if t.elapsed() < intervalo {
                    std::thread::sleep(Duration::from_millis(30));
                    continue;
                }
            }
            ultimo = Some(std::time::Instant::now());
            if let Ok((jpeg, _, _, sig)) = capturar_interno() {
                // 变化驱动：画面没明显变化时跳过发送；最多 4 秒发一帧心跳，保证模型知道当前画面
                let heartbeat = ultimo_envio.map_or(true, |t| t.elapsed() >= Duration::from_secs(4));
                if heartbeat || quadro_mudou(&ultimo_sig, &sig) {
                    if tx.send(Fluxo::Quadro(jpeg)).is_err() {
                        return;
                    }
                    ultimo_sig = sig;
                    ultimo_envio = Some(std::time::Instant::now());
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    });
}
