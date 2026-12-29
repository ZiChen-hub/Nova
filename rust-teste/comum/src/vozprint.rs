//! 本地声纹识别与白名单（纯本地、无模型下载）：16 kHz PCM16 → 预加重 / Hamming → 512 点 FFT →
//! 26 组 Mel 滤波器 → 对数能量 → DCT-II 取 12 维 MFCC（不含 c0）及一阶差分；只在有声帧上统计 mean/std，
//! 拼成 36 维特征向量并 L2 归一化。两个声纹用余弦相似度比较。
//!
//! 档案保存在 %APPDATA%\Shell\vozprint.txt（每行：名字<TAB>v1,v2,...），只在本机使用。

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Perfil {
    pub nome: String,
    pub vetor: Vec<f32>,
}

pub fn arquivo() -> PathBuf {
    let dir = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Shell");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("vozprint.txt")
}

pub fn perfis() -> Vec<Perfil> {
    let txt = std::fs::read_to_string(arquivo()).unwrap_or_default();
    // 按文件头决定只接受哪种维度的向量：v3 只认 192 维神经声纹，否则只认 36 维 MFCC（避免混用）
    let neural = txt.trim_start_matches('\u{feff}').trim_start().starts_with("#vozprint-v3");
    let dim = if neural { 192 } else { 36 };
    let mut v = Vec::new();
    for l in txt.lines() {
        let Some((nome, nums)) = l.split_once('\t') else { continue };
        let vetor: Vec<f32> = nums.split(',').filter_map(|x| x.trim().parse::<f32>().ok()).collect();
        if !nome.trim().is_empty() && vetor.len() == dim && vetor.iter().all(|x| x.is_finite()) {
            v.push(Perfil { nome: nome.trim().to_string(), vetor });
        }
    }
    v
}

pub fn salva(lista: &[Perfil]) {
    // v3：预训练 CAM++ 声纹（192 维）；v2：旧版本地 MFCC 多模板（36 维）；无头：更早的单段 MFCC。
    // 有模型时旧版 36 维特征与神经声纹不兼容，会暂时不过滤并在设置页提示重新录入。
    let neural = lista.iter().any(|p| p.vetor.len() == 192) || (lista.is_empty() && crate::voz_onnx::disponivel());
    let mut t = String::from(if neural { "#vozprint-v3\n" } else { "#vozprint-v2\n" });
    for p in lista {
        let nums: Vec<String> = p.vetor.iter().map(|x| format!("{x:.5}")).collect();
        t += &format!("{}\t{}\n", p.nome.replace(['\t', '\r', '\n'], " "), nums.join(","));
    }
    // escrita atômica: grava num .tmp e troca o arquivo de uma vez (uma leitura concorrente nunca vê o arquivo pela metade)
    let destino = arquivo();
    let tmp = destino.with_extension("txt.tmp");
    if std::fs::write(&tmp, t.as_bytes()).is_err() {
        return;
    }
    if std::fs::rename(&tmp, &destino).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// 一段音频像不像人声：按 100 ms 帧看能量起伏（稳态空调/风扇噪声几乎平直，说话有强弱起伏）。
/// 用来在录入声纹时过滤掉纯噪声片段，避免把噪声模板存进档案。
fn parece_fala(pcm: &[u8]) -> bool {
    const FRAME: usize = 3200; // 100 ms a 16 kHz（字节）
    if pcm.len() < FRAME * 2 {
        return rms_pcm(pcm) >= 0.006;
    }
    let mut altos: Vec<f64> = Vec::new();
    for c in pcm.chunks(FRAME) {
        if c.len() < 800 {
            continue;
        }
        let r = rms_pcm(c) as f64;
        if r >= 0.004 {
            altos.push(r);
        }
    }
    if altos.len() < 2 {
        return false;
    }
    let media = altos.iter().sum::<f64>() / altos.len() as f64;
    if media <= 1e-6 {
        return false;
    }
    let var = altos.iter().map(|n| (n - media) * (n - media)).sum::<f64>() / altos.len() as f64;
    let pico = altos.iter().cloned().fold(0.0, f64::max);
    let cv = var.sqrt() / media;
    cv >= 0.10 || pico >= media * 1.25
}

/// 变调/变速率（声学增强）：factor < 1 = 更低沉、更慢（变粗）；factor > 1 = 更明亮、更快（变细）。
/// 用线性插值重采样，保持 16 kHz，时长随 factor 反向变化；用于给同一人的声纹增加不同语调/语速的模板。
fn reamostra(pcm: &[u8], fator: f32) -> Vec<u8> {
    if !(0.7..=1.4).contains(&fator) || (fator - 1.0).abs() < 1e-3 {
        return pcm.to_vec();
    }
    let n_in = pcm.len() / 2;
    if n_in < 800 {
        return pcm.to_vec();
    }
    let a: Vec<f32> = (0..n_in).map(|i| i16::from_le_bytes([pcm[i * 2], pcm[i * 2 + 1]]) as f32).collect();
    let n_out = ((n_in as f32) / fator).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(n_out * 2);
    for i in 0..n_out {
        let pos = i as f32 * fator;
        let i0 = pos.floor() as usize;
        let t = pos - i0 as f32;
        let x0 = a[i0.min(n_in - 1)];
        let x1 = a[(i0 + 1).min(n_in - 1)];
        let v = (x0 + (x1 - x0) * t).round().clamp(-32768.0, 32767.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// 录音里的声纹模板：有预训练 CAM++ 模型时用神经声纹（1.5 s 窗口、0.5 s 步进），
/// 并对每个人声窗口自动做 0.92x（更沉/更慢）和 1.08x（更亮/更快）变调变速率增强，覆盖同一人不同语调/语速。
/// 否则退回本地 MFCC 多模板（1.0 s 窗口、0.35 s 步进）。录入保存多模板、比对取最高分。
pub fn modelos(pcm: &[u8]) -> Vec<Vec<f32>> {
    if crate::voz_onnx::disponivel() {
        const JANELA: usize = 24000; // 1.5 s a 16 kHz
        const PASSO: usize = 8000; // 0.5 s
        let total = pcm.len() / 2;
        let mut originais: Vec<Vec<u8>> = Vec::new();
        if total >= JANELA {
            let mut inicio = 0usize;
            while inicio + JANELA <= total {
                let w = pcm[inicio * 2..(inicio + JANELA) * 2].to_vec();
                if rms_pcm(&w) >= 0.004 && parece_fala(&w) {
                    originais.push(w);
                }
                inicio += PASSO;
            }
        }
        // 如果人声检测太严格（安静录音/持续元音），退回只用音量门限，避免录不进
        if originais.is_empty() && total >= JANELA {
            let mut inicio = 0usize;
            while inicio + JANELA <= total {
                let w = pcm[inicio * 2..(inicio + JANELA) * 2].to_vec();
                if rms_pcm(&w) >= 0.004 {
                    originais.push(w);
                }
                inicio += PASSO;
            }
        }
        let mut out: Vec<Vec<f32>> = Vec::new();
        if !originais.is_empty() {
            // 多取几段原声（最多 6 段），每段配 0.92 / 1.08 两个增强声线
            let n_base = originais.len();
            let bases: Vec<&Vec<u8>> = if n_base > 6 { (0..6).map(|i| &originais[i * (n_base - 1) / 5]).collect() } else { originais.iter().collect() };
            for w in bases {
                let w: &[u8] = w.as_slice();
                if let Ok(v) = crate::voz_onnx::embedding(w) {
                    if v.len() == 192 {
                        out.push(v);
                    }
                }
                for f in [0.92f32, 1.08f32] {
                    let w2 = reamostra(w, f);
                    if let Ok(v) = crate::voz_onnx::embedding(&w2) {
                        if v.len() == 192 {
                            out.push(v);
                        }
                    }
                }
            }
        }
        if out.is_empty() && total >= 3200 {
            let w = &pcm[..((total * 2).min(pcm.len()))];
            if let Ok(v) = crate::voz_onnx::embedding(w) {
                if v.len() == 192 {
                    out.push(v);
                }
            }
        }
        if out.len() > 24 {
            let n = out.len();
            out = (0..24).map(|i| out[i * (n - 1) / 23].clone()).collect();
        }
        if !out.is_empty() {
            return out;
        }
    }
    const JANELA: usize = 16000; // 1.0 s a 16 kHz
    const PASSO: usize = 5600; // 0.35 s
    let total = pcm.len() / 2;
    let mut out: Vec<Vec<f32>> = Vec::new();
    if total >= JANELA {
        let mut inicio = 0usize;
        while inicio + JANELA <= total {
            let w = &pcm[inicio * 2..(inicio + JANELA) * 2];
            if rms_pcm(w) >= 0.004 {
                if let Some(v) = embedding(w) {
                    if v.len() == 36 {
                        out.push(v);
                    }
                }
            }
            inicio += PASSO;
        }
    }
    if out.is_empty() {
        // 太短的录音：优先 embedding，再退回多窗质心
        if let Some(v) = embedding(pcm).or_else(|| marca(pcm)) {
            out.push(v);
        }
    }
    if out.len() > 12 {
        let n = out.len();
        out = (0..12).map(|i| out[i * (n - 1) / 11].clone()).collect();
    }
    out
}

/// 每人最多保留的模板数（多次录入 + 变调增强后仍保持比对很快）
const MAX_POR_PESSOA: usize = 48;

/// 录入或追加一个人的声纹（同名追加，名字不区分大小写比较）：同一人可以在不同语调/语速下多次录入，
/// 旧模板会保留并与新模板合并（最多 MAX_POR_PESSOA 个，按均匀抽样）。返回本次新增的模板数。
pub fn adiciona(nome: &str, pcm: &[u8]) -> Result<usize, String> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err("名字不能为空".into());
    }
    let ms = modelos(pcm);
    if ms.is_empty() {
        return Err("录音太短或没有检测到清晰的人声，请靠近麦克风连续说 3–5 秒".into());
    }
    let mut lista = perfis();
    let baixo = nome.to_lowercase();
    let dim = ms.first().map(|v| v.len()).unwrap_or(0);
    // 只保留与新档案同维度的其它人（旧的 36 维 MFCC 与 192 维神经声纹不混存），同名旧模板保留（追加）。
    let mut meus: Vec<Perfil> = Vec::new();
    lista.retain(|p| {
        if p.vetor.len() != dim {
            return false;
        }
        if p.nome.to_lowercase() == baixo {
            meus.push(p.clone());
            return false;
        }
        true
    });
    for v in &ms {
        meus.push(Perfil { nome: nome.to_string(), vetor: v.clone() });
    }
    if meus.len() > MAX_POR_PESSOA {
        let n = meus.len();
        meus = (0..MAX_POR_PESSOA).map(|i| meus[i * (n - 1) / (MAX_POR_PESSOA - 1)].clone()).collect();
    }
    lista.extend(meus);
    salva(&lista);
    Ok(ms.len())
}

/// 某个人当前保存的模板数（设置页/提示用）
pub fn total_do_nome(nome: &str) -> usize {
    let baixo = nome.trim().to_lowercase();
    perfis().iter().filter(|p| p.nome.to_lowercase() == baixo).count()
}

/// 已录入的人名（去重，保持顺序）；设置页显示/删除用
pub fn nomes() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for p in perfis() {
        if !v.iter().any(|x| x.eq_ignore_ascii_case(&p.nome)) {
            v.push(p.nome);
        }
    }
    v
}

pub fn remove(nome: &str) {
    let baixo = nome.to_lowercase();
    let mut lista = perfis();
    lista.retain(|p| p.nome.to_lowercase() != baixo);
    salva(&lista);
}

pub fn limpa() {
    salva(&[]);
}

/// 声纹档案是不是与当前引擎不兼容的旧格式：
/// - `#vozprint-v3`：CAM++ 神经声纹，正常；
/// - `#vozprint-v2`：本地 MFCC 多模板；装了神经模型后不兼容（需要重新录入），没装模型时可用；
/// - 无版本头：更早的 MFCC 单模板，不兼容。
pub fn versao_legada() -> bool {
    match std::fs::read_to_string(arquivo()) {
        Ok(t) => {
            let t = t.trim_start_matches('\u{feff}').trim_start();
            if t.is_empty() {
                false
            } else if t.starts_with("#vozprint-v3") {
                false
            } else if t.starts_with("#vozprint-v2") {
                crate::voz_onnx::disponivel()
            } else {
                true
            }
        }
        Err(_) => false,
    }
}

/// 声纹向量之间的余弦相似度（-1..1）
pub fn similaridade(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for i in 0..a.len() {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    if na <= 1e-12 || nb <= 1e-12 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

/// 一段音频的声纹：按 600 ms 窗口（半窗步进）逐段取 `embedding`，只保留有声片段，最后取归一化质心。
/// 录入和比对都走这里，保证「整段录音」与「实时 600 ms 窗口」的特征统计一致（否则实时模式容易误拒本人）
pub fn marca(pcm: &[u8]) -> Option<Vec<f32>> {
    const JANELA: usize = 9600; // 600 ms a 16 kHz
    const PASSO: usize = 4800; // 300 ms
    let total = pcm.len() / 2;
    if total < 3200 {
        return None;
    }
    let mut soma = vec![0.0f32; 36];
    let mut n = 0usize;
    let mut inicio = 0usize;
    loop {
        let fim = (inicio + JANELA).min(total);
        if fim - inicio >= 3200 {
            let w = &pcm[inicio * 2..fim * 2];
            // 音量门限（接近实时门控的 0.005）：安静窗口不参与质心（静音会被算成很低的对数能量，污染质心）
            if rms_pcm(w) >= 0.004 {
                if let Some(v) = embedding(w) {
                    if v.len() == 36 {
                        for (i, x) in v.iter().enumerate() {
                            soma[i] += x;
                        }
                        n += 1;
                    }
                }
            }
        }
        if inicio + JANELA >= total {
            break;
        }
        inicio += PASSO;
    }
    if n == 0 {
        return None;
    }
    let mut m: Vec<f32> = soma.into_iter().map(|x| x / n as f32).collect();
    let norma = m.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norma <= 1e-9 || !norma.is_finite() {
        return None;
    }
    for x in m.iter_mut() {
        *x /= norma;
    }
    Some(m)
}

fn rms_pcm(pcm: &[u8]) -> f32 {
    let a: Vec<i16> = pcm.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    rms_amostras(&a)
}

/// 输入音频的声纹向量（与档案模板同维度）：192 维走 CAM++ 神经模型，36 维走本地 MFCC。
/// 长音频切成 1.5 s（0.5 s 步进）窗口，短音频整段送。
fn vetores_de(pcm: &[u8], neural: bool) -> Vec<Vec<f32>> {
    let total = pcm.len() / 2;
    let mut v: Vec<Vec<f32>> = Vec::new();
    if neural {
        const JANELA: usize = 24000;
        const PASSO: usize = 8000;
        if total >= JANELA {
            let mut inicio = 0usize;
            while inicio + JANELA <= total {
                let w = &pcm[inicio * 2..(inicio + JANELA) * 2];
                if rms_pcm(w) >= 0.004 {
                    if let Ok(e) = crate::voz_onnx::embedding(w) {
                        if e.len() == 192 {
                            v.push(e);
                        }
                    }
                }
                inicio += PASSO;
            }
        }
        if v.is_empty() && total >= 3200 {
            if let Ok(e) = crate::voz_onnx::embedding(pcm) {
                if e.len() == 192 {
                    v.push(e);
                }
            }
        }
        return v;
    }
    const JANELA: usize = 16000;
    const PASSO: usize = 5600;
    if total >= JANELA {
        let mut inicio = 0usize;
        while inicio + JANELA <= total {
            let w = &pcm[inicio * 2..(inicio + JANELA) * 2];
            if rms_pcm(w) >= 0.004 {
                if let Some(e) = embedding(w) {
                    if e.len() == 36 {
                        v.push(e);
                    }
                }
            }
            inicio += PASSO;
        }
    }
    if v.is_empty() {
        if let Some(e) = embedding(pcm).or_else(|| marca(pcm)) {
            v.push(e);
        }
    }
    v
}

/// 在档案里找最像的人：(名字, 相似度)。按档案向量类型走神经声纹或 MFCC，取所有窗口×所有模板的最高分。
pub fn mais_proximo(pcm: &[u8], lista: &[Perfil]) -> Option<(String, f32)> {
    let neural = lista.first().map(|p| p.vetor.len() == 192).unwrap_or(false);
    if lista.is_empty() {
        return None;
    }
    if neural && !crate::voz_onnx::disponivel() {
        return None;
    }
    let vetores = vetores_de(pcm, neural);
    if vetores.is_empty() {
        return None;
    }
    let mut melhor: Option<(String, f32)> = None;
    for p in lista {
        for v in &vetores {
            let s = similaridade(v, &p.vetor);
            let supera = match &melhor {
                None => true,
                Some((_, m)) => s > *m,
            };
            if supera {
                melhor = Some((p.nome.clone(), s));
            }
        }
    }
    melhor
}

/// 实时门控用：给定输入片段与参考模板（全部 192 维或 36 维），返回最高相似度
pub fn similaridade_max(pcm: &[u8], refs: &[Vec<f32>]) -> Option<f32> {
    let dim = refs.first()?.len();
    if dim == 192 {
        if !crate::voz_onnx::disponivel() {
            return None;
        }
        let v = crate::voz_onnx::embedding(pcm).ok()?;
        let mut m = -1.0f32;
        for r in refs {
            let s = similaridade(&v, r);
            if s > m {
                m = s;
            }
        }
        return Some(m);
    }
    let v = embedding(pcm).or_else(|| marca(pcm))?;
    let mut m = -1.0f32;
    for r in refs {
        let s = similaridade(&v, r);
        if s > m {
            m = s;
        }
    }
    Some(m)
}

fn rms_amostras(a: &[i16]) -> f32 {
    if a.is_empty() {
        return 0.0;
    }
    let s: f64 = a.iter().map(|&x| (x as f64) * (x as f64)).sum();
    (s / a.len() as f64).sqrt() as f32 / 32768.0
}

// ---- FFT 512 (radix-2, 迭代)
pub(crate) fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        let mut i = 0;
        while i < n {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let u = i + k;
                let v = u + len / 2;
                let tr = re[v] * cr - im[v] * ci;
                let ti = re[v] * ci + im[v] * cr;
                re[v] = re[u] - tr;
                im[v] = im[u] - ti;
                re[u] += tr;
                im[u] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
            i += len;
        }
        len <<= 1;
    }
}

fn mel(f: f32) -> f32 {
    2595.0 * (1.0 + f / 700.0).log10()
}
fn hz(m: f32) -> f32 {
    700.0 * (10.0f32.powf(m / 2595.0) - 1.0)
}

/// 从 16 kHz PCM16 中提取 36 维归一化声纹向量；录音太短或没有有声帧时返回 None
pub fn embedding(pcm: &[u8]) -> Option<Vec<f32>> {
    let n = pcm.len() / 2;
    if n < 3200 {
        return None; // < 0.2 s
    }
    let amostras: Vec<i16> = (0..n).map(|i| i16::from_le_bytes([pcm[i * 2], pcm[i * 2 + 1]])).collect();
    const FRAME: usize = 400; // 25 ms
    const HOP: usize = 160; // 10 ms
    const NFFT: usize = 512;
    let mut pre = vec![0.0f32; n]; // 预加重后的信号
    pre[0] = amostras[0] as f32;
    for i in 1..n {
        pre[i] = amostras[i] as f32 - 0.97 * amostras[i - 1] as f32;
    }
    // 26 组 Mel 三角形滤波器的 [lo, center, hi] bin
    let (lo_m, hi_m) = (mel(80.0), mel(7600.0));
    let nf = 26usize;
    let centros: Vec<f32> = (0..nf + 2).map(|i| hz(lo_m + (hi_m - lo_m) * i as f32 / (nf + 1) as f32)).map(|f| f * NFFT as f32 / 16000.0).collect();
    let janela: Vec<f32> = (0..FRAME).map(|i| 0.54 - 0.46 * (2.0 * std::f32::consts::PI * i as f32 / (FRAME - 1) as f32).cos()).collect();
    let mut quadros: Vec<Vec<f32>> = Vec::new(); // cada quadro: 12 MFCC + rms
    let mut pos = 0usize;
    while pos + FRAME <= n {
        let rms = rms_amostras(&amostras[pos..pos + FRAME]);
        let mut re = vec![0.0f32; NFFT];
        let mut im = vec![0.0f32; NFFT];
        for i in 0..FRAME {
            re[i] = pre[pos + i] * janela[i];
        }
        fft(&mut re, &mut im);
        // 功率谱
        let mut pot = vec![0.0f32; NFFT / 2 + 1];
        for k in 0..=NFFT / 2 {
            pot[k] = re[k] * re[k] + im[k] * im[k];
        }
        // Mel 能量
        let mut mel_e = vec![0.0f32; nf];
        for m in 0..nf {
            let (c, l, r) = (centros[m + 1], centros[m], centros[m + 2]);
            let mut soma = 0.0f32;
            let kl = l.floor().max(0.0) as usize;
            let kr = (r.ceil() as usize).min(NFFT / 2);
            for k in kl..=kr {
                let w = if (k as f32) <= c {
                    if c > l { (k as f32 - l) / (c - l) } else { 0.0 }
                } else if r > c {
                    (r - k as f32) / (r - c)
                } else {
                    0.0
                };
                if w > 0.0 {
                    soma += pot[k] * w;
                }
            }
            mel_e[m] = (soma.max(1e-10)).ln();
        }
        // DCT-II，取 k=1..12（跳过表示响度的 c0）
        let mut c12 = vec![0.0f32; 12];
        for k in 1..=12 {
            let mut s = 0.0f32;
            for m in 0..nf {
                s += mel_e[m] * (std::f32::consts::PI * k as f32 * (m as f32 + 0.5) / nf as f32).cos();
            }
            c12[k - 1] = s;
        }
        c12.push(rms);
        quadros.push(c12);
        pos += HOP;
    }
    if quadros.len() < 8 {
        return None;
    }
    let medio: f32 = quadros.iter().map(|q| q[12]).sum::<f32>() / quadros.len() as f32;
    let lim = (medio * 0.45).max(0.003);
    let vozes: Vec<&Vec<f32>> = quadros.iter().filter(|q| q[12] >= lim).collect();
    let sel: Vec<&Vec<f32>> = if vozes.len() >= 8 { vozes } else { quadros.iter().collect() };
    if sel.len() < 8 {
        return None;
    }
    let nsel = sel.len() as f32;
    let mut feat: Vec<f32> = Vec::with_capacity(36);
    for k in 0..12 {
        let m: f32 = sel.iter().map(|q| q[k]).sum::<f32>() / nsel;
        let v: f32 = sel.iter().map(|q| (q[k] - m) * (q[k] - m)).sum::<f32>() / nsel;
        feat.push(m);
        feat.push(v.sqrt());
    }
    // 一阶差分的均值（静态 MFCC 的变化速度，补充说话人的口腔/节奏特征）
    for k in 0..12 {
        let mut s = 0.0f32;
        let mut cnt = 0usize;
        for i in 1..sel.len().saturating_sub(1) {
            s += (sel[i + 1][k] - sel[i - 1][k]) * 0.5;
            cnt += 1;
        }
        feat.push(if cnt > 0 { s / cnt as f32 } else { 0.0 });
    }
    let norma = feat.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norma <= 1e-9 || !norma.is_finite() {
        return None;
    }
    for x in feat.iter_mut() {
        *x /= norma;
    }
    Some(feat)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn embedding_precisa_de_audio_suficiente() {
        assert!(embedding(&vec![0u8; 1000]).is_none());
        // 0,5 s de um tom suave: só precisa devolver um vetor finito e normalizado
        let mut pcm = Vec::new();
        for i in 0..8000 {
            let v = ((i as f32 * 0.12).sin() * 6000.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        let v = embedding(&pcm).expect("vetor");
        assert_eq!(v.len(), 36);
        assert!((v.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-4);
        assert!((similaridade(&v, &v) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn reamostra_muda_duracao_e_tom_sem_quebrar() {
        let mut pcm = Vec::new();
        for i in 0..16000 {
            // 每 100 ms 强弱交替的“说话”波形（稳态纯音不应被当成人声，见下面噪声断言）
            let amp = if (i / 1600) % 2 == 0 { 2500.0 } else { 9000.0 };
            let v = ((i as f32 * 0.12).sin() * amp) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        let grave = reamostra(&pcm, 0.92);
        let agudo = reamostra(&pcm, 1.08);
        // factor < 1 更慢（样本更多），> 1 更快（样本更少），都在合理范围
        assert!(grave.len() > pcm.len());
        assert!(agudo.len() < pcm.len());
        assert!((grave.len() as f64 / pcm.len() as f64 - 1.0 / 0.92).abs() < 0.02);
        assert!(parece_fala(&pcm));
        // 稳态噪声不应该被当成可录入的人声
        let mut ruido = Vec::new();
        for i in 0..48000 {
            let v = ((i as f32 * 0.7).sin() * 1500.0) as i16;
            ruido.extend_from_slice(&v.to_le_bytes());
        }
        assert!(!parece_fala(&ruido));
    }

    #[test]
    fn marca_junta_janelas_e_ignora_silencio() {
        // 0.5 s de silêncio + 2 s de tom + 0.5 s de silêncio: o silêncio não entra no centroide
        let mut pcm = vec![0u8; 16000];
        for i in 0..32000 {
            let v = ((i as f32 * 0.12).sin() * 6000.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        pcm.extend_from_slice(&vec![0u8; 16000]);
        let m = marca(&pcm).expect("marca");
        assert_eq!(m.len(), 36);
        assert!((m.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-4);
        // 同一段音频两次得到的向量一致（可比对）
        let m2 = marca(&pcm).expect("marca 2");
        assert!((similaridade(&m, &m2) - 1.0).abs() < 1e-4);
        // 纯静音没有声纹
        assert!(marca(&vec![0u8; 32000]).is_none());
    }
}
