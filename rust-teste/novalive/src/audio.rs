//! Microfone a 16 kHz mono 16 bits (o formato que o Gemini Live espera), pelo waveIn: sem reamostrar.
//! Tudo acontece dentro do fio do microfone (os ponteiros do waveIn nao atravessam threads).
//!
//! 可选本地声纹门控（白名单）：先在本地缓存 600 ms 音频做 MFCC 声纹比对，白名单里的声音原样放行；
//! 不在白名单里的声音换成等长静音发出去（让豆包/千问一直有音频输入，不触发 AudioServerNoAudioInputTooLongError）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use comum::vozprint::{embedding, similaridade};
use comum::windows::Win32::Media::Audio::*;

use crate::Fluxo;

// 20 ms a 16 kHz mono 16 bits (640 bytes): o Doubao Seeduplex exige pacotes de 20 ms em ritmo real
const TAMANHO: usize = 640;
const QUANTOS: usize = 16;

const JANELA: usize = 30; // 600 ms (30 × 20 ms) 判定一次
const ALVO: usize = JANELA * TAMANHO;
const LIMITE_VOZ: f32 = 0.005; // RMS 门限：低于视为静音/环境噪声
const VOZ_MIN: usize = 3; // 窗口内至少 60 ms 有声才做声纹判定
const FIM_FALA: u32 = 1500; // 授权后连续静音 1.5 s 回到待判定
const FIM_BLOQUEIO: u32 = 400; // 拒绝后静音 0.4 s 回到待判定

fn rms(chunk: &[u8]) -> f32 {
    let mut soma = 0.0f64;
    let mut n = 0usize;
    for c in chunk.chunks_exact(2) {
        let x = i16::from_le_bytes([c[0], c[1]]) as f64;
        soma += x * x;
        n += 1;
    }
    if n == 0 {
        0.0
    } else {
        (soma / n as f64).sqrt() as f32 / 32768.0
    }
}

enum Estado {
    Idle,
    Autorizado,
    Bloqueado,
}

struct Porta {
    refs: Vec<Vec<f32>>,
    limiar: f32,
    estado: Estado,
    janela: Vec<u8>,
    voz: usize,
    silencio_ms: u32,
}

impl Porta {
    fn nova(refs: Vec<Vec<f32>>, limiar: f32) -> Self {
        Porta { refs, limiar, estado: Estado::Idle, janela: Vec::with_capacity(ALVO + TAMANHO), voz: 0, silencio_ms: 0 }
    }
    fn similares(&self, v: &[f32]) -> f32 {
        let mut m = -1.0f32;
        for r in &self.refs {
            let s = similaridade(v, r);
            if s > m {
                m = s;
            }
        }
        m
    }
    /// 一个 20 ms 片段进来，返回要发给模型的片段（0 个或多个）
    fn alimenta(&mut self, chunk: &[u8]) -> Vec<Vec<u8>> {
        let rms = rms(chunk);
        let mut saida: Vec<Vec<u8>> = Vec::new();
        match self.estado {
            Estado::Idle => {
                self.janela.extend_from_slice(chunk);
                if rms >= LIMITE_VOZ {
                    self.voz += 1;
                }
                while self.janela.len() >= ALVO {
                    let resto = self.janela.split_off(ALVO);
                    let janela = std::mem::replace(&mut self.janela, resto);
                    self.decide(&janela, &mut saida);
                }
            }
            Estado::Autorizado => {
                saida.push(chunk.to_vec());
                if rms < LIMITE_VOZ {
                    self.silencio_ms += 20;
                    if self.silencio_ms >= FIM_FALA {
                        self.estado = Estado::Idle;
                        self.janela.clear();
                        self.voz = 0;
                    }
                } else {
                    self.silencio_ms = 0;
                }
            }
            Estado::Bloqueado => {
                saida.push(vec![0u8; chunk.len()]);
                if rms < LIMITE_VOZ {
                    self.silencio_ms += 20;
                    if self.silencio_ms >= FIM_BLOQUEIO {
                        self.estado = Estado::Idle;
                        self.janela.clear();
                        self.voz = 0;
                    }
                } else {
                    self.silencio_ms = 0;
                }
            }
        }
        saida
    }
    fn decide(&mut self, janela: &[u8], saida: &mut Vec<Vec<u8>>) {
        let voz = self.voz;
        self.voz = 0;
        let partes = |dados: &[u8], saida: &mut Vec<Vec<u8>>| {
            for c in dados.chunks(TAMANHO) {
                saida.push(c.to_vec());
            }
        };
        if voz < VOZ_MIN {
            // 静音/环境噪声：发等长静音，不打断会话的音频流
            let zeros = vec![0u8; janela.len()];
            partes(&zeros, saida);
            return;
        }
        let mut passou = true;
        if let Some(v) = embedding(janela) {
            let sim = self.similares(&v);
            passou = sim >= self.limiar;
            if !passou {
                crate::debug(&format!("porta: voz fora do whitelist (sim {sim:.2} < {:.2}); trocando por silencio", self.limiar));
            }
        }
        if passou {
            partes(janela, saida);
            self.estado = Estado::Autorizado;
            self.silencio_ms = 0;
        } else {
            let zeros = vec![0u8; janela.len()];
            partes(&zeros, saida);
            self.estado = Estado::Bloqueado;
            self.silencio_ms = 0;
        }
    }
}

pub fn iniciar(tx: Sender<Fluxo>, parar: Arc<AtomicBool>, gate: Option<(Vec<Vec<f32>>, f32)>) -> Result<(), String> {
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
        let mut porta = gate.map(|(refs, limiar)| Porta::nova(refs, limiar));

        'fora: loop {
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
                    if let Some(p) = porta.as_mut() {
                        for saida in p.alimenta(&pedaco) {
                            if tx.send(Fluxo::Audio(saida)).is_err() {
                                break 'fora;
                            }
                        }
                    } else if tx.send(Fluxo::Audio(pedaco)).is_err() {
                        break 'fora;
                    }
                }
                // 保留 WHDR_PREPARED，只清 DONE：清成 0 会让下一次 waveInAddBuffer 失败，录到 16 个缓冲（约 0.32 s）后
                // 就再也没有音频了（实时模式听不到说话就是这个原因）
                cabecas[i].dwFlags &= !WHDR_DONE;
                cabecas[i].dwBytesRecorded = 0;
                if waveInAddBuffer(aparelho, cabecas[i].as_mut(), std::mem::size_of::<WAVEHDR>() as u32) != 0 {
                    break 'fora;
                }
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
