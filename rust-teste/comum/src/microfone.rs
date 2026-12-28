//! 麦克风选择与电平检测（设置页「Siri 与 Jarvis」用）：枚举 waveIn 设备、读取 ilha_mic 设置、
//! 采样 16 kHz 单声道 PCM 计算 RMS 电平。默认 WAVE_MAPPER（系统默认设备）。

use crate::windows::Win32::Media::Audio::*;
use crate::windows::Win32::Media::MMSYSERR_NOERROR;

fn ajustes() -> std::path::PathBuf {
    let dir = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default().join("Shell");
    dir.join("ajustes.txt")
}

fn nome_do_caps(caps: &WAVEINCAPSW) -> String {
    let arr: [u16; 32] = unsafe { std::ptr::addr_of!(caps.szPname).read_unaligned() };
    let len = arr.iter().position(|c| *c == 0).unwrap_or(arr.len());
    String::from_utf16_lossy(&arr[..len]).trim().to_string()
}

pub fn dispositivos() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let n = waveInGetNumDevs();
        for i in 0..n {
            let mut caps: WAVEINCAPSW = std::mem::zeroed();
            let r = waveInGetDevCapsW(i as usize, &mut caps, std::mem::size_of::<WAVEINCAPSW>() as u32);
            let nome = if r == MMSYSERR_NOERROR { nome_do_caps(&caps) } else { String::new() };
            out.push(if nome.is_empty() { format!("麦克风 {}", i + 1) } else { nome });
        }
    }
    out
}

/// 当前设置 `ilha_mic` 的 waveIn 设备号；空/无效/越界时返回系统默认 WAVE_MAPPER
pub fn selecionado() -> u32 {
    let txt = std::fs::read_to_string(ajustes()).unwrap_or_default();
    let n = unsafe { waveInGetNumDevs() };
    for l in txt.lines() {
        if let Some(v) = l.strip_prefix("ilha_mic=") {
            if let Ok(i) = v.trim().parse::<i64>() {
                if i >= 0 && (i as u32) < n {
                    return i as u32;
                }
            }
        }
    }
    WAVE_MAPPER
}

/// 采样 `ms` 毫秒，返回 (最大 RMS, 平均 RMS)，范围 0..1；用于设置页“检测麦克风”
pub fn medir_nivel(ms: u64) -> Result<(f32, f32), String> {
    unsafe {
        let wf = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: 16000,
            nAvgBytesPerSec: 32000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut h = HWAVEIN::default();
        let r = waveInOpen(Some(&mut h), selecionado(), &wf, 0, 0, CALLBACK_NULL);
        if r != 0 {
            return Err(format!("麦克风无法打开（waveInOpen {r}）"));
        }
        const N: usize = 8;
        const TAM: usize = 6400; // 200 ms a 16 kHz
        let mut dados: Vec<Vec<i16>> = (0..N).map(|_| vec![0i16; TAM]).collect();
        let mut cabecas: Vec<Box<WAVEHDR>> = (0..N)
            .map(|i| {
                Box::new(WAVEHDR {
                    lpData: crate::windows::core::PSTR(dados[i].as_mut_ptr() as *mut u8),
                    dwBufferLength: (TAM * 2) as u32,
                    dwBytesRecorded: 0,
                    dwUser: 0,
                    ..Default::default()
                })
            })
            .collect();
        for c in cabecas.iter_mut() {
            if waveInPrepareHeader(h, c.as_mut(), std::mem::size_of::<WAVEHDR>() as u32) != 0 {
                let _ = waveInClose(h);
                return Err("麦克风缓冲准备失败".into());
            }
        }
        for c in cabecas.iter_mut() {
            let _ = waveInAddBuffer(h, c.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
        }
        let _ = waveInStart(h);
        let t0 = std::time::Instant::now();
        let mut pico = 0.0f32;
        let mut soma = 0.0f32;
        let mut blocos = 0u32;
        while t0.elapsed().as_millis() < ms as u128 {
            for i in 0..N {
                if cabecas[i].dwFlags & WHDR_DONE != 0 {
                    let n = (cabecas[i].dwBufferLength as usize / 2).min(TAM);
                    let mut s = 0.0f64;
                    for x in dados[i].iter().take(n) {
                        let v = *x as f64 / 32768.0;
                        s += v * v;
                    }
                    let rms = (s / n.max(1) as f64).sqrt() as f32;
                    pico = pico.max(rms);
                    soma += rms;
                    blocos += 1;
                    cabecas[i].dwFlags &= !WHDR_DONE;
                    cabecas[i].lpData = crate::windows::core::PSTR(dados[i].as_mut_ptr() as *mut u8);
                    cabecas[i].dwBufferLength = (TAM * 2) as u32;
                    let _ = waveInAddBuffer(h, cabecas[i].as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = waveInStop(h);
        let _ = waveInReset(h);
        for c in cabecas.iter_mut() {
            let _ = waveInUnprepareHeader(h, c.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
        }
        let _ = waveInClose(h);
        Ok((pico, if blocos > 0 { soma / blocos as f32 } else { 0.0 }))
    }
}
