//! Microfone a 16 kHz mono 16 bits (o formato que o Gemini Live espera), pelo waveIn: sem reamostrar.
//! Tudo acontece dentro do fio do microfone (os ponteiros do waveIn nao atravessam threads).
//!
//! 可选本地声纹门控（白名单）：先在本地缓存 1.0 s 音频做 MFCC 声纹比对（多模板取最高分），
//! 白名单里的声音原样放行；明显不是白名单里的声音换成等长静音发出去（让豆包/千问一直有音频输入）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use comum::vozprint::embedding;
use comum::windows::Win32::Media::Audio::*;

use crate::Fluxo;

// 20 ms a 16 kHz mono 16 bits (640 bytes): o Doubao Seeduplex exige pacotes de 20 ms em ritmo real
const TAMANHO: usize = 640;
const QUANTOS: usize = 16;

// 0.8 s (40 × 20 ms) 首次判定：比原来的 1.0 s 更快放行；神经声纹（CAM++ 192 维）在 0.8 s 已足够稳定
const JANELA: usize = 40;
const ALVO: usize = JANELA * TAMANHO;
/// 0.8 s 相似度偏低时延长到 1.6 s 复核，避免把本人偶发偏低的短窗口整句误杀
const ALVO_MAX: usize = JANELA * 2 * TAMANHO;
const LIMITE_VOZ: f32 = 0.005; // RMS 门限：低于视为静音/环境噪声（接近 marca 的音量门限，避免弱音被当成静音丢掉）
const FIM_FALA: u32 = 1500; // 授权后连续静音 1.5 s 回到待判定
const FIM_BLOQUEIO: u32 = 500; // 拒绝后静音 0.5 s 回到待判定
/// 只有明显低于阈值才拦截：阈值附近的声音先放行，避免把本人偶尔偏低的相似度整句丢掉
const MARGEM_GRAY: f32 = 0.15;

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
    /// 当前判定阈值：通常 1.0 s，可疑时延长到 2.0 s 复核
    limite: usize,
}

impl Porta {
    fn nova(refs: Vec<Vec<f32>>, limiar: f32) -> Self {
        Porta { refs, limiar, estado: Estado::Idle, janela: Vec::with_capacity(ALVO_MAX + TAMANHO), silencio_ms: 0, ultimo_aviso: None, limite: ALVO }
    }
    /// 输入片段与所有模板的最高相似度（192 维神经声纹或 36 维 MFCC，自动按档案类型选择）
    fn pontuar(&self, pcm: &[u8]) -> Option<f32> {
        comum::vozprint::similaridade_max(pcm, &self.refs)
    }
    /// 静音/打断/新会话时清掉门控状态，避免旧窗口的音频残留影响下一句
    fn reset(&mut self) {
        self.estado = Estado::Idle;
        self.janela.clear();
        self.silencio_ms = 0;
        self.limite = ALVO;
    }
    /// 一个 20 ms 片段进来，返回要发给模型的片段（0 个或多个）
    fn alimenta(&mut self, chunk: &[u8]) -> Vec<Vec<u8>> {
        let rms = rms(chunk);
        let mut saida: Vec<Vec<u8>> = Vec::new();
        match self.estado {
            Estado::Idle => {
                if rms < LIMITE_VOZ {
                    if self.janela.is_empty() {
                        // 安静且没有待判定的声音：立刻发等长静音，保持 20 ms 的实时节奏
                        saida.push(vec![0u8; chunk.len()]);
                    } else {
                        // 说完后停顿：对已缓存的声音做判定
                        self.decide(&mut saida, true);
                        saida.push(vec![0u8; chunk.len()]);
                    }
                    return saida;
                }
                self.janela.extend_from_slice(chunk);
                if self.janela.len() >= self.limite {
                    self.decide(&mut saida, false);
                }
            }
            Estado::Autorizado => {
                saida.push(chunk.to_vec());
                if rms < LIMITE_VOZ {
                    self.silencio_ms += 20;
                    if self.silencio_ms >= FIM_FALA {
                        self.estado = Estado::Idle;
                        self.janela.clear();
                        self.limite = ALVO;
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
                        self.limite = ALVO;
                    }
                } else {
                    self.silencio_ms = 0;
                }
            }
        }
        saida
    }
    fn decide(&mut self, saida: &mut Vec<Vec<u8>>, fim: bool) {
        let janela = std::mem::take(&mut self.janela);
        if janela.is_empty() {
            return;
        }
        let partes = |dados: &[u8], saida: &mut Vec<Vec<u8>>| {
            for c in dados.chunks(TAMANHO) {
                saida.push(c.to_vec());
            }
        };
        // 短句（“在吗”“打开它”等不足 1 秒）声纹特征太少，神经/旧 MFCC 相似度都会明显偏低：
        // 直接放行，避免实时模式下用户短指令被声纹门控过滤掉（之前 Jarvis 语音没反应的原因之一）
        let curto = janela.len() < ALVO;
        let score = if curto { None } else { self.pontuar(&janela) };
        // 神经声纹（192 维）区分度高，只在阈值下方留较大的容差；旧 MFCC 继续用宽松余量
        let neural = self.refs.first().map(|r| r.len() == 192).unwrap_or(false);
        let margem = if neural { 0.12 } else { MARGEM_GRAY };
        let base = (self.limiar - margem).max(if neural { 0.36 } else { 0.20 });
        // 片段偏短且已到停顿：把拦截线再放低一些，宁可放行也不误杀本人
        let bloquear_abaixo = if neural && fim && janela.len() < ALVO_MAX { (base - 0.06).max(0.30) } else { base };
        let baixo = !curto && matches!(score, Some(s) if s < bloquear_abaixo);
        // 两段式复核：1 秒相似度偏低且人还在说（未停顿）→ 不急着拦截，延长到 2 秒再判；
        // 本人偶发偏低的窗口通常能在更长的片段里通过，也不拖慢正常通过的语音。
        if baixo && neural && !fim && janela.len() < ALVO_MAX {
            let sim = score.unwrap_or(-1.0);
            crate::aviso(&format!("voz-gate: 相似度 {sim:.2} 偏低（阈值 {bloquear_abaixo:.2}），延长到 2 秒复核…"));
            self.janela = janela;
            self.limite = ALVO_MAX;
            return;
        }
        if baixo {
            let sim = score.unwrap_or(-1.0);
            // 每 5 s 最多记一次（排查「为什么它听不见我」时有用，又不刷爆调试日志）
            let avisar = self.ultimo_aviso.map_or(true, |t| t.elapsed() >= Duration::from_secs(5));
            if avisar {
                self.ultimo_aviso = Some(Instant::now());
                crate::aviso(&format!("voz-gate: 声纹明显不符 (sim {sim:.2} < {bloquear_abaixo:.2})，已静音（{} ms）", janela.len() * 1000 / 32000));
                crate::debug(&format!("porta: voz claramente fora do whitelist (sim {sim:.2} < {bloquear_abaixo:.2}); trocando por silencio"));
            }
            let zeros = vec![0u8; janela.len()];
            partes(&zeros, saida);
            self.estado = Estado::Bloqueado;
            self.silencio_ms = 0;
            self.limite = ALVO;
        } else {
            if let Some(s) = score {
                if s < self.limiar || janela.len() >= ALVO_MAX {
                    crate::aviso(&format!("voz-gate: 放行 (sim {s:.2}, limiar {:.2}, {} ms)", self.limiar, janela.len() / 32));
                }
                if s < self.limiar {
                    crate::debug(&format!("porta: similaridade {s:.2} na faixa cinza (limiar {:.2}); deixando passar", self.limiar));
                }
            }
            partes(&janela, saida);
            self.estado = Estado::Autorizado;
            self.silencio_ms = 0;
            self.limite = ALVO;
        }
    }
}

fn agora_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// 自适应回声门限的插话检测：Jarvis 播报期间（mudo_ate 未过）仍分析原始麦克风能量；
/// 稳态回声被当作底噪（EMA），只有明显比回声更大、持续约 220 ms 的人声才判定为“用户插话”，
/// 此时放行真实音频让服务端 VAD 立刻打断 Jarvis；否则仍发送等长静音防止自激回声。
struct PortaBarge {
    eco: f32,
    fala_ms: u32,
    mudo_antes: bool,
    ativo: bool,
    anunciado: bool,
}
impl PortaBarge {
    fn nova() -> Self {
        PortaBarge { eco: 0.0, fala_ms: 0, mudo_antes: false, ativo: false, anunciado: false }
    }
    fn rms(chunk: &[u8]) -> f32 {
        if chunk.len() < 2 {
            return 0.0;
        }
        let n = chunk.len() / 2;
        let mut s = 0.0f64;
        for i in 0..n {
            let x = i16::from_le_bytes([chunk[i * 2], chunk[i * 2 + 1]]) as f64;
            s += x * x;
        }
        (s / n as f64).sqrt() as f32 / 32768.0
    }
    /// 返回 true = 检测到用户压过播放声说话，应当放行原始音频（触发服务端打断）
    fn alimenta(&mut self, chunk: &[u8], mudo: bool, permitido: bool) -> bool {
        if !mudo {
            self.mudo_antes = false;
            self.ativo = false;
            self.fala_ms = 0;
            self.eco = 0.0;
            self.anunciado = false;
            return false;
        }
        if !permitido {
            return false;
        }
        let r = Self::rms(chunk);
        if !self.mudo_antes {
            // 刚进入播报：头 100 ms 用当前电平初始化回声底噪
            self.mudo_antes = true;
            self.eco = r;
            self.fala_ms = 0;
            self.ativo = false;
            self.anunciado = false;
            return false;
        }
        if self.ativo {
            // 已经开始插话：持续放行，直到播报结束或安静很久
            if r < 0.015 {
                self.fala_ms = self.fala_ms.saturating_sub(40);
                if self.fala_ms == 0 {
                    self.ativo = false;
                }
            } else {
                self.fala_ms = self.fala_ms.saturating_add(20).min(600);
            }
            return self.ativo;
        }
        // 跟踪回声/环境底噪（缓慢上升，避免被用户说话带高）
        self.eco = if r < self.eco { self.eco * 0.92 + r * 0.08 } else { self.eco * 0.985 + r * 0.015 };
        let lim = (self.eco * 2.2).max(0.045);
        if r > lim {
            self.fala_ms = self.fala_ms.saturating_add(20);
            if self.fala_ms >= 220 {
                self.ativo = true;
                if !self.anunciado {
                    self.anunciado = true;
                    crate::aviso(&format!("barge-in: 检测到用户压过播放声说话（rms {r:.3}, 回声底噪 {:.3}）", self.eco));
                }
                return true;
            }
        } else {
            self.fala_ms = self.fala_ms.saturating_sub(30);
        }
        false
    }
}

pub fn iniciar(tx: Sender<Fluxo>, parar: Arc<AtomicBool>, gate: Option<(Vec<Vec<f32>>, f32)>, mudo_ate: Option<Arc<AtomicU64>>, barge_in: bool) -> Result<(), String> {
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
        let r = waveInOpen(Some(&mut aparelho), comum::microfone::selecionado(), &fmt, 0, 0, MIDI_WAVE_OPEN_TYPE(0));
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
        let mut barge = PortaBarge::nova();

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
                    // 半双工：助手正在播报（或注入本地语音）时，把麦克风采集的片段换成等长静音，
                    // 避免扬声器回声被服务端当成用户说话（自我打断 + 重复回答）
                    let mudo = mudo_ate.as_ref().is_some_and(|a| agora_ms() < a.load(Ordering::SeqCst));
                    let interrompe = barge.alimenta(&pedaco, mudo, barge_in);
                    if mudo && !interrompe {
                        if let Some(p) = porta.as_mut() {
                            p.reset();
                        }
                        if tx.send(Fluxo::Audio(vec![0u8; pedaco.len()])).is_err() {
                            break 'fora;
                        }
                    } else if mudo && interrompe {
                        // 用户压过播放声说话：绕过静音/声纹门控直接送真实音频，让服务端立刻打断 Jarvis
                        if tx.send(Fluxo::Audio(pedaco)).is_err() {
                            break 'fora;
                        }
                    } else if let Some(p) = porta.as_mut() {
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

    fn tom_com(amostras: usize, amp: f32) -> Vec<u8> {
        let mut v = Vec::with_capacity(amostras * 2);
        for i in 0..amostras {
            let x = ((i as f32 * 220.0 * std::f32::consts::TAU / 16000.0).sin() * amp) as i16;
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    /// 插话打断：稳态回声不触发；用户用明显更大的音量持续说话约 220ms 才触发，播报结束后复位
    #[test]
    fn barge_in_so_com_voz_mais_forte_que_eco() {
        let eco = tom_com(320, 500.0); // 回声水平
        let voz = tom_com(320, 6000.0); // 用户压过播放声
        let mut b = PortaBarge::nova();
        assert!(!b.alimenta(&eco, true, true)); // 进入播报，初始化回声
        for _ in 0..8 {
            assert!(!b.alimenta(&eco, true, true), "回声不应误触发打断");
        }
        let mut disparou = false;
        for _ in 0..20 {
            if b.alimenta(&voz, true, true) {
                disparou = true;
                break;
            }
        }
        assert!(disparou, "持续大于回声音量的说话应触发插话打断");
        assert!(!b.alimenta(&voz, false, true), "不在播报时应复位");
        assert!(!b.alimenta(&eco, true, false), "设置关闭时不放行");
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

    /// 本人说话：1.0 s 窗口判定通过后原样放行，之后连续放行；静音 1.5 s 后回到待判定
    #[test]
    fn voz_do_dono_passa_inteira() {
        let longo = tom(ALVO, 220.0); // 1,0 s 连续音，切成 50 个 20 ms 包
        let dono = embedding(&longo[..ALVO]).expect("vetor do dono");
        let mut p = Porta::nova(vec![dono], 0.9);
        let mut enviado: Vec<u8> = Vec::new();
        let pacotes = ALVO / TAMANHO;
        for i in 0..pacotes {
            for c in p.alimenta(&longo[i * TAMANHO..(i + 1) * TAMANHO]).iter() {
                enviado.extend_from_slice(c);
            }
        }
        // a janela inteira chegou ao modelo (nada virou silêncio)
        assert_eq!(enviado.len(), ALVO, "esperava a janela inteira, veio {}", enviado.len());
        assert_eq!(&enviado[..], &longo[..ALVO]);
        assert!(matches!(p.estado, Estado::Autorizado));
        // em Autorizado o áudio segue na hora
        let ultimo = &longo[(pacotes - 1) * TAMANHO..pacotes * TAMANHO];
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
        for i in 0..(ALVO / TAMANHO) {
            for c in p.alimenta(&longo[i * TAMANHO..(i + 1) * TAMANHO]).iter() {
                enviado += c.len();
                nao_zero += c.iter().filter(|b| **b != 0).count();
            }
        }
        assert_eq!(enviado, ALVO);
        assert_eq!(nao_zero, 0, "a fala de outra pessoa não pode chegar ao modelo");
        assert!(matches!(p.estado, Estado::Bloqueado));
    }

    /// 短句（不足 1 秒的“在吗”）不做声纹判定，直接放行，避免实时模式下被过滤
    #[test]
    fn fala_curta_passa_sem_gate() {
        let curto = tom(TAMANHO * 20, 220.0); // 12800 amostras = 0,8 s (20 pacotes de 0,4 s? bytes: 20 × 640)
        let total = TAMANHO * 20;
        let mut outro = vec![0.0f32; 36];
        outro[0] = 1.0;
        let mut p = Porta::nova(vec![outro], 0.99);
        let mut enviado: Vec<u8> = Vec::new();
        for i in 0..20 {
            for c in p.alimenta(&curto[i * TAMANHO..(i + 1) * TAMANHO]).iter() {
                enviado.extend_from_slice(c);
            }
        }
        // 后面的静音触发判定：短窗口应直接放行（非静音）
        let calado = vec![0u8; TAMANHO];
        for c in p.alimenta(&calado).iter() {
            enviado.extend_from_slice(c);
        }
        assert_eq!(enviado.len(), total + TAMANHO);
        assert_eq!(&enviado[..total], &curto[..total]);
        assert!(matches!(p.estado, Estado::Autorizado));
    }

    /// 神经声纹首次窗口分数偏低时不立刻拦截，而是延长到复核窗口再判
    #[test]
    fn voz_suspeita_estende_ate_2s_antes_d_de_bloquear() {
        let pacotes = ALVO_MAX / TAMANHO;
        let longo = tom(ALVO_MAX, 220.0);
        let mut refs = vec![0.0f32; 192];
        refs[0] = 1.0; // 与波形完全不同的占位模板，确保分数很低
        let mut p = Porta::nova(vec![refs], 0.99);
        let mut enviado = 0usize;
        let primeiros = ALVO / TAMANHO;
        for i in 0..primeiros {
            for c in p.alimenta(&longo[i * TAMANHO..(i + 1) * TAMANHO]).iter() {
                enviado += c.len();
            }
        }
        assert_eq!(enviado, 0, "首次窗口可疑时必须等待复核");
        assert_eq!(p.limite, ALVO_MAX);
        assert!(matches!(p.estado, Estado::Idle));
        let mut restante = Vec::new();
        for i in primeiros..pacotes {
            for c in p.alimenta(&longo[i * TAMANHO..(i + 1) * TAMANHO]).iter() {
                restante.extend_from_slice(c);
            }
        }
        assert_eq!(restante.len(), ALVO_MAX, "复核后决定并整块发送（拒绝则整块静音）");
        assert!(restante.iter().all(|b| *b == 0), "持续像别人声音时必须拦截");
        assert!(matches!(p.estado, Estado::Bloqueado));
    }
}
