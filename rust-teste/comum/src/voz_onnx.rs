//! 预训练说话人声纹：3D-Speaker CAM++（ONNX），输入 80 维 Fbank，输出 192 维归一化声纹向量。
//! 模型 `vozprint_campplus.onnx` 与 `onnxruntime.dll` 放在程序 bin 目录（或 %LOCALAPPDATA%\Nova\vozprint），
//! 通过 ONNX Runtime 的 C API 动态加载，不新增 Rust 依赖。没有模型文件时调用方会退回旧的 MFCC 方案。
#![cfg(windows)]

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::core::{PCSTR, PCWSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

type P = *mut c_void;

struct Ort {
    api: *const c_void,
    env: P,
    session: Mutex<P>,
    mem: P,
    _dll: usize,
}

unsafe impl Send for Ort {}
unsafe impl Sync for Ort {}

impl Drop for Ort {
    fn drop(&mut self) {
        unsafe {
            if let Ok(s) = self.session.lock() {
                if !s.is_null() {
                    let rel: unsafe extern "system" fn(P) = self.fp(768);
                    rel(*s);
                }
            }
            if !self.mem.is_null() {
                let rel: unsafe extern "system" fn(P) = self.fp(752);
                rel(self.mem);
            }
            if !self.env.is_null() {
                let rel: unsafe extern "system" fn(P) = self.fp(736);
                rel(self.env);
            }
        }
    }
}

impl Ort {
    unsafe fn fp<T: Copy>(&self, off: usize) -> T {
        let p = (self.api as *const u8).add(off) as *const T;
        *p
    }

    fn checa(&self, st: P) -> Result<(), String> {
        if st.is_null() {
            return Ok(());
        }
        unsafe {
            let msg_fn: unsafe extern "system" fn(*const c_void) -> *const i8 = self.fp(16);
            let p = msg_fn(st as *const c_void);
            let m = if p.is_null() { String::new() } else { std::ffi::CStr::from_ptr(p).to_string_lossy().to_string() };
            let rel: unsafe extern "system" fn(P) = self.fp(744);
            rel(st);
            Err(m)
        }
    }

    fn carrega() -> Result<Ort, String> {
        let dll = acha_dll().ok_or_else(|| "找不到 onnxruntime.dll".to_string())?;
        let modelo = acha_modelo().ok_or_else(|| "找不到声纹模型 vozprint_campplus.onnx".to_string())?;
        unsafe {
            let wide: Vec<u16> = dll.to_string_lossy().encode_utf16().chain(Some(0)).collect();
            let lib = LoadLibraryW(PCWSTR(wide.as_ptr())).map_err(|e| format!("加载 onnxruntime.dll 失败：{e}"))?;
            let proc = GetProcAddress(lib, PCSTR(b"OrtGetApiBase\0".as_ptr())).ok_or_else(|| "onnxruntime.dll 缺少 OrtGetApiBase".to_string())?;
            let get_base: unsafe extern "system" fn() -> *const usize = std::mem::transmute(proc);
            let base = get_base();
            if base.is_null() {
                return Err("OrtGetApiBase 返回空".into());
            }
            let get_api: unsafe extern "system" fn(u32) -> *const c_void = std::mem::transmute(*base);
            let api = get_api(17);
            if api.is_null() {
                return Err("ONNX Runtime API 版本不匹配".into());
            }
            let api = api as *const c_void;
            let mut tmp = Ort { api, env: std::ptr::null_mut(), session: Mutex::new(std::ptr::null_mut()), mem: std::ptr::null_mut(), _dll: lib.0 as usize };

            let create_env: unsafe extern "system" fn(i32, *const i8, *mut P) -> P = tmp.fp(24);
            let mut env: P = std::ptr::null_mut();
            tmp.checa(create_env(3, b"NovaVozprint\0".as_ptr() as *const i8, &mut env))?;
            tmp.env = env;

            let create_opts: unsafe extern "system" fn(*mut P) -> P = tmp.fp(80);
            let mut opts: P = std::ptr::null_mut();
            tmp.checa(create_opts(&mut opts))?;
            let set_threads: unsafe extern "system" fn(P, i32) -> P = tmp.fp(192);
            let _ = tmp.checa(set_threads(opts, 2));
            let set_graph: unsafe extern "system" fn(P, i32) -> P = tmp.fp(184);
            let _ = tmp.checa(set_graph(opts, 99));

            let create_session: unsafe extern "system" fn(*const c_void, *const u16, *const c_void, *mut P) -> P = tmp.fp(56);
            let mwide: Vec<u16> = modelo.to_string_lossy().encode_utf16().chain(Some(0)).collect();
            let mut session: P = std::ptr::null_mut();
            let r = tmp.checa(create_session(tmp.env as *const c_void, mwide.as_ptr(), opts as *const c_void, &mut session));
            let rel_opts: unsafe extern "system" fn(P) = tmp.fp(800);
            rel_opts(opts);
            r.map_err(|e| format!("加载声纹模型失败：{e}"))?;
            *tmp.session.lock().unwrap() = session;

            let create_mem: unsafe extern "system" fn(i32, i32, *mut P) -> P = tmp.fp(552);
            let mut mem: P = std::ptr::null_mut();
            tmp.checa(create_mem(1, 0, &mut mem))?;
            tmp.mem = mem;
            Ok(tmp)
        }
    }

    fn embedding(&self, pcm: &[u8]) -> Result<Vec<f32>, String> {
        let (mut dados, frames) = fbank80(pcm).ok_or_else(|| "音频太短".to_string())?;
        if frames < 8 {
            return Err("音频太短".into());
        }
        unsafe {
            let shape = [1i64, frames as i64, 80i64];
            let create_tensor: unsafe extern "system" fn(*const c_void, *mut c_void, usize, *const i64, usize, i32, *mut P) -> P = self.fp(392);
            let mut inp: P = std::ptr::null_mut();
            self.checa(create_tensor(self.mem as *const c_void, dados.as_mut_ptr() as *mut c_void, dados.len() * 4, shape.as_ptr(), 3, 1, &mut inp))?;
            let mut out: P = std::ptr::null_mut();
            let in_name = b"x\0".as_ptr() as *const i8;
            let out_name = b"embedding\0".as_ptr() as *const i8;
            let in_names = [in_name];
            let inputs = [inp as *const c_void];
            let out_names = [out_name];
            let run: unsafe extern "system" fn(P, *const c_void, *const *const i8, *const *const c_void, usize, *const *const i8, usize, *mut P) -> P = self.fp(72);
            let st = {
                let sess = self.session.lock().unwrap();
                run(*sess, std::ptr::null(), in_names.as_ptr(), inputs.as_ptr(), 1, out_names.as_ptr(), 1, &mut out)
            };
            let rel_val: unsafe extern "system" fn(P) = self.fp(768);
            let rr = self.checa(st);
            if let Err(e) = rr {
                rel_val(inp);
                return Err(format!("声纹推理失败：{e}"));
            }
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let get_data: unsafe extern "system" fn(P, *mut *mut c_void) -> P = self.fp(408);
            let r1 = self.checa(get_data(out, &mut ptr));
            let mut info: P = std::ptr::null_mut();
            let get_shape: unsafe extern "system" fn(*const c_void, *mut P) -> P = self.fp(520);
            let r2 = self.checa(get_shape(out as *const c_void, &mut info));
            let mut total = 0usize;
            if r1.is_ok() && r2.is_ok() {
                let get_cnt: unsafe extern "system" fn(*const c_void, *mut usize) -> P = self.fp(488);
                let mut cnt = 0usize;
                let _ = self.checa(get_cnt(info as *const c_void, &mut cnt));
                let mut dims = [0i64; 8];
                let n = cnt.min(8);
                let get_dims: unsafe extern "system" fn(*const c_void, *mut i64, usize) -> P = self.fp(496);
                let _ = self.checa(get_dims(info as *const c_void, dims.as_mut_ptr(), n));
                total = dims[..n].iter().product::<i64>().max(0) as usize;
            }
            let mut v: Vec<f32> = Vec::new();
            if r1.is_ok() && r2.is_ok() && !ptr.is_null() && total >= 64 {
                let s = std::slice::from_raw_parts(ptr as *const f32, total.min(1024));
                v = s.iter().map(|x| if x.is_finite() { *x } else { 0.0 }).collect();
                let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
                if norm > 1e-9 {
                    for x in v.iter_mut() {
                        *x /= norm;
                    }
                }
            }
            if !info.is_null() {
                let rel_info: unsafe extern "system" fn(P) = self.fp(792);
                rel_info(info);
            }
            rel_val(out);
            rel_val(inp);
            if v.is_empty() {
                return Err("声纹模型没有输出".into());
            }
            Ok(v)
        }
    }
}

fn acha_em(candidatos: &[PathBuf], nome: &str) -> Option<PathBuf> {
    for d in candidatos {
        let p = d.join(nome);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn pastas() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            v.push(d.to_path_buf());
        }
    }
    if let Ok(ld) = std::env::var("LOCALAPPDATA") {
        v.push(PathBuf::from(&ld).join("Programs").join("Nova").join("bin"));
        v.push(PathBuf::from(&ld).join("Nova").join("vozprint"));
    }
    v
}

fn acha_dll() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NOVA_VOZ_DLL") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    acha_em(&pastas(), "onnxruntime.dll")
}

fn acha_modelo() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NOVA_VOZ_MODEL") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    acha_em(&pastas(), "vozprint_campplus.onnx")
}

/// 模型文件是否就绪（只检查文件，不加载）
pub fn disponivel() -> bool {
    acha_dll().is_some() && acha_modelo().is_some()
}

static GLOBAL: OnceLock<Mutex<Option<Arc<Ort>>>> = OnceLock::new();
static FALHOU: AtomicBool = AtomicBool::new(false);

fn global() -> Option<Arc<Ort>> {
    if FALHOU.load(Ordering::SeqCst) {
        return None;
    }
    let m = GLOBAL.get_or_init(|| Mutex::new(None));
    let mut g = m.lock().ok()?;
    if let Some(o) = g.as_ref() {
        return Some(o.clone());
    }
    match Ort::carrega() {
        Ok(o) => {
            let a = Arc::new(o);
            *g = Some(a.clone());
            Some(a)
        }
        Err(e) => {
            eprintln!("vozprint: modelo neural indisponível: {e}");
            FALHOU.store(true, Ordering::SeqCst);
            None
        }
    }
}

/// 用 CAM++ 模型提取 192 维声纹（输入 16 kHz 单声道 PCM16）
pub fn embedding(pcm: &[u8]) -> Result<Vec<f32>, String> {
    let o = global().ok_or_else(|| "声纹模型不可用".to_string())?;
    o.embedding(pcm)
}

// ---------------- 80 维 Fbank（与 3D-Speaker/sherpa-onnx 的 hamming + CMN 配置一致）

struct MelBanks(Vec<Vec<(usize, f32)>>);
static MEL: OnceLock<MelBanks> = OnceLock::new();

fn mel(f: f32) -> f32 {
    2595.0 * (1.0 + f / 700.0).log10()
}
fn hz(m: f32) -> f32 {
    700.0 * (10.0f32.powf(m / 2595.0) - 1.0)
}

fn mel_banks() -> &'static MelBanks {
    MEL.get_or_init(|| {
        let nf = 80usize;
        let nfft = 512usize;
        let (lo, hi) = (mel(20.0), mel(8000.0));
        let centros: Vec<f32> = (0..nf + 2).map(|i| hz(lo + (hi - lo) * i as f32 / (nf + 1) as f32) * nfft as f32 / 16000.0).collect();
        let mut bancos: Vec<Vec<(usize, f32)>> = Vec::with_capacity(nf);
        for m in 0..nf {
            let (l, c, r) = (centros[m], centros[m + 1], centros[m + 2]);
            let mut v = Vec::new();
            let kl = l.floor().max(0.0) as usize;
            let kr = (r.ceil() as usize).min(nfft / 2);
            for k in kl..=kr {
                let w = if (k as f32) <= c {
                    if c > l {
                        (k as f32 - l) / (c - l)
                    } else {
                        0.0
                    }
                } else if r > c {
                    (r - k as f32) / (r - c)
                } else {
                    0.0
                };
                if w > 0.0 {
                    v.push((k, w));
                }
            }
            bancos.push(v);
        }
        MelBanks(bancos)
    })
}

fn fbank80(pcm: &[u8]) -> Option<(Vec<f32>, usize)> {
    let n = pcm.len() / 2;
    if n < 400 {
        return None;
    }
    let mut x: Vec<f32> = (0..n).map(|i| i16::from_le_bytes([pcm[i * 2], pcm[i * 2 + 1]]) as f32 / 32768.0).collect();
    let medio: f32 = x.iter().sum::<f32>() / n as f32;
    for v in x.iter_mut() {
        *v -= medio;
    }
    let mut y = vec![0.0f32; n];
    y[0] = x[0];
    for i in 1..n {
        y[i] = x[i] - 0.97 * x[i - 1];
    }
    const FRAME: usize = 400;
    const HOP: usize = 160;
    const NFFT: usize = 512;
    let nf = 1 + (n - FRAME) / HOP;
    if nf < 2 {
        return None;
    }
    let win: Vec<f32> = (0..FRAME).map(|i| 0.54 - 0.46 * (2.0 * std::f32::consts::PI * i as f32 / (FRAME - 1) as f32).cos()).collect();
    let bancos = mel_banks();
    let mut out: Vec<f32> = Vec::with_capacity(nf * 80);
    let mut re = vec![0.0f32; NFFT];
    let mut im = vec![0.0f32; NFFT];
    let mut pot = vec![0.0f32; NFFT / 2 + 1];
    for t in 0..nf {
        let base = t * HOP;
        for i in 0..NFFT {
            re[i] = if i < FRAME { y[base + i] * win[i] } else { 0.0 };
            im[i] = 0.0;
        }
        crate::vozprint::fft(&mut re, &mut im);
        for k in 0..=NFFT / 2 {
            pot[k] = re[k] * re[k] + im[k] * im[k];
        }
        for b in &bancos.0 {
            let mut s = 0.0f32;
            for (k, w) in b {
                s += pot[*k] * *w;
            }
            out.push(s.max(1e-10).ln());
        }
    }
    // CMN：每个频带减去时间均值（与 3D-Speaker/sherpa-onnx 一致）
    let mut soma = [0.0f32; 80];
    for t in 0..nf {
        for (m, s) in soma.iter_mut().enumerate() {
            *s += out[t * 80 + m];
        }
    }
    for t in 0..nf {
        for (m, s) in soma.iter().enumerate() {
            out[t * 80 + m] -= *s / nf as f32;
        }
    }
    Some((out, nf))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn fbank_tem_formato_certo() {
        let mut pcm = Vec::new();
        for i in 0..8000 {
            let v = ((i as f32 * 0.12).sin() * 6000.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        let (f, frames) = fbank80(&pcm).expect("fbank");
        assert_eq!(frames, 1 + (8000 - 400) / 160);
        assert_eq!(f.len(), frames * 80);
        assert!(f.iter().all(|x| x.is_finite()));
    }

    fn pcm_do_wav(wav: &str) -> Vec<u8> {
        let dados = std::fs::read(wav).expect("wav");
        let mut pos = 12usize;
        let mut pcm = Vec::new();
        while pos + 8 <= dados.len() {
            let id = &dados[pos..pos + 4];
            let sz = u32::from_le_bytes([dados[pos + 4], dados[pos + 5], dados[pos + 6], dados[pos + 7]]) as usize;
            if id == b"data" {
                pcm = dados[pos + 8..(pos + 8 + sz).min(dados.len())].to_vec();
                break;
            }
            pos += 8 + sz + (sz & 1);
        }
        pcm
    }

    fn cose(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }

    #[test]
    fn campplus_embedding_se_arquivos_existirem() {
        if !disponivel() {
            return; // 没装模型时跳过（CI/裸环境）
        }
        let wav = std::env::var("NOVA_VOZ_TEST_WAV").ok();
        let Some(wav) = wav else { return };
        let pcm = pcm_do_wav(&wav);
        let e = embedding(&pcm).expect("embedding");
        assert_eq!(e.len(), 192);
        let n: f32 = e.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((n - 1.0).abs() < 1e-3, "{n}");
    }

    /// 可选：用同一说话人不同句子与另一位说话人音频，验证模型区分度（只在测试机有样本时运行）
    #[test]
    fn campplus_separa_duas_vozes() {
        if !disponivel() {
            return;
        }
        let dir = std::env::var("NOVA_VOZ_TEST_DIR").ok();
        let Some(dir) = dir else { return };
        let d = std::path::PathBuf::from(dir);
        let need = ["hh1.wav", "hh2.wav", "zira1.wav"];
        if !need.iter().all(|n| d.join(n).is_file()) {
            return;
        }
        let a1 = embedding(&pcm_do_wav(&d.join("hh1.wav").to_string_lossy())).expect("hh1");
        let a2 = embedding(&pcm_do_wav(&d.join("hh2.wav").to_string_lossy())).expect("hh2");
        let b1 = embedding(&pcm_do_wav(&d.join("zira1.wav").to_string_lossy())).expect("zira1");
        let mesma = cose(&a1, &a2);
        let outra = cose(&a1, &b1);
        assert!(mesma > 0.75, "同一人相似度太低：{mesma}");
        assert!(outra < 0.5, "不同人相似度太高：{outra}");
    }
}
