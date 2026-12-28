//! Microfone a 16 kHz mono 16 bits (o formato que o Gemini Live espera), pelo waveIn: sem reamostrar.
//! Tudo acontece dentro do fio do microfone (os ponteiros do waveIn nao atravessam threads).
//!
//! 可选本地声纹门控（白名单）：先在本地缓存 600 ms 音频做 MFCC 声纹比对，白名单里的声音原样放行；
//! 不在白名单里的声音换成等长静音发出去（让豆包/千问一直有音频输入，不触发 AudioServerNoAudioInputTooLongError）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use comum::vozprint::{marca, similaridade};
use comum::windows::Win32::Media::Audio::*;

use crate::Fluxo;

// 20 ms a 16 kHz mono 16 bits (640 bytes): o Doubao Seeduplex exige pacotes de 20 ms em ritmo real
const TAMANHO: usize = 640;
const QUANTOS: usize = 16;

const JANELA: usize = 30; // 600 ms (30 × 20 ms) 判定一次
const ALVO: usize = JANELA * TAMANHO;
const LIMITE_VOZ: f32 = 0.005; // RMS 门限：低于视为静音/环境噪声（接近 marca 的音量门限，避免弱音被当成静音丢掉）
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
    silencio_ms: u32,
    ultimo_aviso: Option<Instant>,
}

impl Porta {
    fn nova(refs: Vec<Vec<f32>>, limiar: f32) -> Self {
        Porta { refs, limiar, estado: Estado::Idle, janela: Vec::with_capacity(ALVO + TAMANHO), silencio_ms: 0, ultimo_aviso: None }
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
                if rms < LIMITE_VOZ {
                    // 安静时不攒窗口：立刻发等长静音，保持 20 ms 的实时节奏（攒 600 ms 再成串发送会打乱豆包的节奏）
                    self.janela.clear();
                    saida.push(vec![0u8; chunk.len()]);
                    return saida;
                }
                self.janela.extend_from_slice(chunk);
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
                    }
                } else {
                    self.silencio_ms = 0;
                }
            }
        }
        saida
    }
    fn decide(&mut self, janela: &[u8], saida: &mut Vec<Vec<u8>>) {
        let partes = |dados: &[u8], saida: &mut Vec<Vec<u8>>| {
            for c in dados.chunks(TAMANHO) {
                saida.push(c.to_vec());
            }
        };
        let mut passou = true;
        if let Some(v) = marca(janela) {
            let sim = self.similares(&v);
            passou = sim >= self.limiar;
            if !passou {
                // 每 5 s 最多记一次（排查「为什么它听不见我」时有用，又不刷爆调试日志）
                let avisar = self.ultimo_aviso.map_or(true, |t| t.elapsed() >= Duration::from_secs(5));
                if avisar {
                    self.ultimo_aviso = Some(Instant::now());
                    crate::debug(&format!("porta: voz fora do whitelist (sim {sim:.2} < {:.2}); trocando por silencio", self.limiar));
                }
            }
        }
        if passou {
            partes(janela, saida);
            // a sobra do buffer (até 20 ms) entra logo depois, sem perder o começo da fala
            let resto = std::mem::take(&mut self.janela);
            partes(&resto, saida);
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

#[cfg(test)]
mod testes {
    use super::*;

    fn tom(amostras: usize, freq: f32) -> Vec<u8> {
        let mut v = Vec::with_capacity(amostras * 2);
        for i in 0..amostras {
            let x = ((i as f32 * freq * std::f32::consts::TAU / 16000.0).sin() * 8000.0) as i16;
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    /// 安静时不攒窗口：立刻返回等长静音（保持 20 ms 的实时节奏）
    #[test]
    fn silencio_sai_na_hora_como_silencio() {
        let mut p = Porta::nova(vec![vec![0.0; 36]], 0.8);
        let calado = vec![0u8; TAMANHO];
        let out = p.alimenta(&calado);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].len(), TAMANHO);
        assert!(out[0].iter().all(|b| *b == 0));
        assert!(matches!(p.estado, Estado::Idle));
    }

    /// 本人说话：600 ms 窗口判定通过后原样放行，之后连续放行；静音 1.5 s 后回到待判定
    #[test]
    fn voz_do_dono_passa_inteira() {
        let longo = tom(ALVO, 220.0); // 1,2 s 连续音，前 30 个 20 ms 包正好是一个 600 ms 窗口
        let dono = marca(&longo[..ALVO]).expect("vetor do dono");
        let mut p = Porta::nova(vec![dono], 0.9);
        let mut enviado: Vec<u8> = Vec::new();
        for i in 0..30 {
            for c in p.alimenta(&longo[i * TAMANHO..(i + 1) * TAMANHO]).iter() {
                enviado.extend_from_slice(c);
            }
        }
        // a janela inteira chegou ao modelo (nada virou silêncio)
        assert_eq!(enviado.len(), ALVO, "esperava a janela inteira, veio {}", enviado.len());
        assert_eq!(&enviado[..], &longo[..ALVO]);
        assert!(matches!(p.estado, Estado::Autorizado));
        // em Autorizado o áudio segue na hora
        let ultimo = &longo[(30 - 1) * TAMANHO..30 * TAMANHO];
        let out = p.alimenta(ultimo);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0], ultimo.to_vec());
        // 1,5 s de silêncio (75 pacotes) volta para Idle
        let calado = vec![0u8; TAMANHO];
        for _ in 0..75 {
            let _ = p.alimenta(&calado);
        }
        assert!(matches!(p.estado, Estado::Idle));
    }

    /// 别人的声音：窗口被换成等长静音，长度与节奏不变
    #[test]
    fn voz_de_outro_vira_silencio() {
        let longo = tom(ALVO, 220.0);
        let mut outro = vec![0.0f32; 36];
        outro[0] = 1.0; // 与 tom 的 MFCC 几乎不相关
        let mut p = Porta::nova(vec![outro], 0.9);
        let mut enviado = 0usize;
        let mut nao_zero = 0usize;
        for i in 0..30 {
            for c in p.alimenta(&longo[i * TAMANHO..(i + 1) * TAMANHO]).iter() {
                enviado += c.len();
                nao_zero += c.iter().filter(|b| **b != 0).count();
            }
        }
        assert_eq!(enviado, ALVO);
        assert_eq!(nao_zero, 0, "a fala de outra pessoa não pode chegar ao modelo");
        assert!(matches!(p.estado, Estado::Bloqueado));
    }
}
