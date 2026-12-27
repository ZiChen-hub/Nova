//! Microfone a 16 kHz mono 16 bits (o formato que o Gemini Live espera), pelo waveIn: sem reamostrar.
//! Tudo acontece dentro do fio do microfone (os ponteiros do waveIn nao atravessam threads).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use comum::windows::Win32::Media::Audio::*;

use crate::Fluxo;

// 20 ms a 16 kHz mono 16 bits (640 bytes): o Doubao Seeduplex exige pacotes de 20 ms em ritmo real
const TAMANHO: usize = 640;
const QUANTOS: usize = 16;

pub fn iniciar(tx: Sender<Fluxo>, parar: Arc<AtomicBool>) -> Result<(), String> {
    let (aviso, espera) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::spawn(move || unsafe {
        let fmt = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: 1,
            nSamplesPerSec: 16_000,
            nAvgBytesPerSec: 32_000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut aparelho = HWAVEIN::default();
        let r = waveInOpen(Some(&mut aparelho), WAVE_MAPPER, &fmt, 0, 0, MIDI_WAVE_OPEN_TYPE(0));
        if r != 0 {
            let _ = aviso.send(Err(format!("waveInOpen failed ({r}). Is a microphone connected and allowed?")));
            return;
        }
        let mut dados: Vec<Vec<u8>> = (0..QUANTOS).map(|_| vec![0u8; TAMANHO]).collect();
        let mut cabecas: Vec<Box<WAVEHDR>> = (0..QUANTOS)
            .map(|i| {
                Box::new(WAVEHDR {
                    lpData: comum::windows::core::PSTR(dados[i].as_mut_ptr()),
                    dwBufferLength: TAMANHO as u32,
                    ..Default::default()
                })
            })
            .collect();
        for c in cabecas.iter_mut() {
            if waveInPrepareHeader(aparelho, c.as_mut(), std::mem::size_of::<WAVEHDR>() as u32) != 0 {
                let _ = waveInClose(aparelho);
                let _ = aviso.send(Err("waveInPrepareHeader failed".into()));
                return;
            }
            let _ = waveInAddBuffer(aparelho, c.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
        }
        if waveInStart(aparelho) != 0 {
            let _ = waveInClose(aparelho);
            let _ = aviso.send(Err("waveInStart failed".into()));
            return;
        }
        let _ = aviso.send(Ok(()));

        loop {
            if parar.load(Ordering::SeqCst) {
                break;
            }
            let mut algum = false;
            for i in 0..QUANTOS {
                if cabecas[i].dwFlags & WHDR_DONE == 0 {
                    continue;
                }
                algum = true;
                let n = cabecas[i].dwBytesRecorded as usize;
                if n > 0 {
                    let pedaco = dados[i][..n.min(TAMANHO)].to_vec();
                    if tx.send(Fluxo::Audio(pedaco)).is_err() {
                        break;
                    }
                }
                cabecas[i].dwFlags = 0;
                cabecas[i].dwBytesRecorded = 0;
                let _ = waveInAddBuffer(aparelho, cabecas[i].as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
            }
            if !algum {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let _ = waveInStop(aparelho);
        let _ = waveInReset(aparelho);
        for c in cabecas.iter_mut() {
            let _ = waveInUnprepareHeader(aparelho, c.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
        }
        let _ = waveInClose(aparelho);
    });
    espera.recv_timeout(Duration::from_secs(5)).map_err(|_| "the microphone did not start".to_string())?
}
