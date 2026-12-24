// ---- a biblioteca de vozes do Piper dentro da Ilha (pedido de 02/12/2026: "implementar esse Piper e fazer uma biblioteca de
// vozes maior, com uma seleção diferente em vez de selecionar no Ajustes"). Uma página do painel ("Vozes") com o catálogo
// oficial inteiro (rhasspy/piper-voices, voices.json, ~190 vozes em ~60 idiomas), filtrado por idioma. Cada voz: ouvir a
// amostra (antes de baixar, o MP3 da galeria oficial; baixada, a própria voz falando no PC), baixar com o progresso
// (o motor Piper de 21 MB vai junto na primeira), conferir tamanho e MD5 do catálogo antes de ativar o par .onnx/.onnx.json,
// usar e remover. Tudo em %LOCALAPPDATA%\Nova\voz-local (o mesmo lugar que o voz.rs lê). Incluído no ilha_painel.rs.
//
// O catálogo e os downloads usam a mesma revisão fixa do repositório (REV): o que foi conferido aqui é o que a pessoa baixa.

const SUB_VOZES: usize = 10;
const VZ_REV: &str = "670c4b326e8dfbdbbe6c14a9c5f56d4bb93dcd05";
const VZ_MOTOR_URL: &str = "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip";
const VZ_MOTOR_MB: u64 = 22_477_236;
const K_VOZES: u64 = 0x5E2E_0001;

/// uma voz do catálogo
#[derive(Clone, Default)]
struct VozPiper {
    id: String,
    nome: String,
    cod: String,     // pt_BR
    familia: String, // pt
    nativo: String,  // Português
    regiao: String,  // BR
    qual: String,    // medium
    falantes: u32,
    // (caminho no repositório, bytes, md5) do modelo e da configuração
    onnx: (String, u64, String),
    json: (String, u64, String),
    importada: bool,
    repo: String,  // vazio = oficial; senão o repositório da comunidade no Hugging Face
    baixados: u64, // quantas vezes foi baixada (comunidade)
}

// ---- um JSON mínimo (o voices.json)
enum J {
    N,
    S(String),
    Num(f64),
    A(Vec<J>),
    O(Vec<(String, J)>),
}
impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::O(v) => v.iter().find(|x| x.0 == k).map(|x| &x.1),
            _ => None,
        }
    }
    fn s(&self) -> String {
        match self {
            J::S(s) => s.clone(),
            J::Num(n) => n.to_string(),
            _ => String::new(),
        }
    }
    fn n(&self) -> f64 {
        match self {
            J::Num(n) => *n,
            _ => 0.0,
        }
    }
}
fn json_le(b: &[u8], i: &mut usize) -> Option<J> {
    let pula = |i: &mut usize| {
        while *i < b.len() && (b[*i] as char).is_ascii_whitespace() {
            *i += 1;
        }
    };
    pula(i);
    let c = *b.get(*i)?;
    match c {
        b'{' => {
            *i += 1;
            let mut v = Vec::new();
            loop {
                pula(i);
                if *b.get(*i)? == b'}' {
                    *i += 1;
                    return Some(J::O(v));
                }
                let J::S(k) = json_le(b, i)? else { return None };
                pula(i);
                if *b.get(*i)? != b':' {
                    return None;
                }
                *i += 1;
                let x = json_le(b, i)?;
                v.push((k, x));
                pula(i);
                match *b.get(*i)? {
                    b',' => *i += 1,
                    b'}' => {}
                    _ => return None,
                }
            }
        }
        b'[' => {
            *i += 1;
            let mut v = Vec::new();
            loop {
                pula(i);
                if *b.get(*i)? == b']' {
                    *i += 1;
                    return Some(J::A(v));
                }
                v.push(json_le(b, i)?);
                pula(i);
                match *b.get(*i)? {
                    b',' => *i += 1,
                    b']' => {}
                    _ => return None,
                }
            }
        }
        b'"' => {
            *i += 1;
            let mut o: Vec<u8> = Vec::new();
            while *i < b.len() && b[*i] != b'"' {
                if b[*i] == b'\\' {
                    *i += 1;
                    match *b.get(*i)? {
                        b'n' => o.push(b'\n'),
                        b't' => o.push(b'\t'),
                        b'u' => {
                            let h = std::str::from_utf8(b.get(*i + 1..*i + 5)?).ok()?;
                            let mut cp = u32::from_str_radix(h, 16).ok()?;
                            *i += 4;
                            // par substituto
                            if (0xD800..0xDC00).contains(&cp) && b.get(*i + 1) == Some(&b'\\') && b.get(*i + 2) == Some(&b'u') {
                                if let Some(lo) = b.get(*i + 3..*i + 7).and_then(|x| std::str::from_utf8(x).ok()).and_then(|x| u32::from_str_radix(x, 16).ok()) {
                                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF);
                                    *i += 6;
                                }
                            }
                            let mut t = [0u8; 4];
                            o.extend_from_slice(char::from_u32(cp).unwrap_or('?').encode_utf8(&mut t).as_bytes());
                        }
                        x => o.push(x),
                    }
                    *i += 1;
                } else {
                    o.push(b[*i]);
                    *i += 1;
                }
            }
            *i += 1;
            Some(J::S(String::from_utf8_lossy(&o).into_owned()))
        }
        b't' | b'f' | b'n' => {
            while *i < b.len() && b[*i].is_ascii_alphabetic() {
                *i += 1;
            }
            Some(J::N)
        }
        _ => {
            let ini = *i;
            while *i < b.len() && matches!(b[*i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                *i += 1;
            }
            std::str::from_utf8(&b[ini..*i]).ok()?.parse().ok().map(J::Num)
        }
    }
}

// ---- pastas e arquivos
fn vz_pasta() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Nova").join("voz-local")
}
fn vz_motor_ok() -> bool {
    vz_pasta().join("piper").join("piper.exe").is_file()
}
fn vz_instalada(id: &str) -> bool {
    let d = vz_pasta().join("vozes");
    d.join(format!("{id}.onnx")).is_file() && d.join(format!("{id}.onnx.json")).is_file()
}
fn vz_lista_arq(nome: &str) -> Vec<String> {
    std::fs::read_to_string(vz_pasta().join(nome)).unwrap_or_default().lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}
fn vz_lista_poe(nome: &str, id: &str, poe: bool) {
    let mut v = vz_lista_arq(nome);
    v.retain(|x| x != id);
    if poe {
        v.push(id.to_string());
    }
    let _ = std::fs::write(vz_pasta().join(nome), v.join("\r\n"));
}
fn vz_sistema(exe: &str) -> String {
    format!("{}\\System32\\{exe}", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()))
}
fn vz_roda(exe: &str, args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(vz_sistema(exe)).args(args).creation_flags(0x0800_0000).output().ok()
}
/// o MD5 de um arquivo (o certutil do Windows), em minúsculas
fn vz_md5(p: &std::path::Path) -> String {
    let Some(o) = vz_roda("certutil.exe", &["-hashfile", &p.to_string_lossy(), "MD5"]) else { return String::new() };
    String::from_utf8_lossy(&o.stdout).lines().nth(1).unwrap_or("").chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_lowercase()
}

// ---- o catálogo (carregado numa thread; a interface lê pronto)
static VZ_CAT: std::sync::Mutex<Option<std::result::Result<Vec<VozPiper>, String>>> = std::sync::Mutex::new(None);
static VZ_CAT_PEDIDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn vz_catalogo_pede(forca: bool) {
    use std::sync::atomic::Ordering;
    if VZ_CAT_PEDIDO.swap(true, Ordering::SeqCst) && !forca {
        return;
    }
    *VZ_CAT.lock().unwrap() = None;
    std::thread::spawn(|| {
        let d = vz_pasta();
        let _ = std::fs::create_dir_all(d.join("vozes"));
        let arq = d.join(format!("voices-{}.json", &VZ_REV[..8]));
        if !arq.is_file() {
            let tmp = d.join("voices.json.baixando");
            let url = format!("https://huggingface.co/rhasspy/piper-voices/resolve/{VZ_REV}/voices.json");
            let ok = vz_roda("curl.exe", &["-L", "-f", "-s", "--retry", "2", "-o", &tmp.to_string_lossy(), &url]).is_some_and(|o| o.status.success());
            if !ok || std::fs::rename(&tmp, &arq).is_err() {
                let _ = std::fs::remove_file(&tmp);
                log!("vozes: o catálogo não baixou");
                *VZ_CAT.lock().unwrap() = Some(Err(tr("Sem internet para buscar o catálogo")));
                return;
            }
        }
        let b = std::fs::read(&arq).unwrap_or_default();
        let mut i = 0;
        let Some(J::O(todas)) = json_le(&b, &mut i) else {
            let _ = std::fs::remove_file(&arq);
            *VZ_CAT.lock().unwrap() = Some(Err(tr("O catálogo veio estragado")));
            return;
        };
        let mut v: Vec<VozPiper> = Vec::new();
        for (id, x) in &todas {
            let l = x.get("language");
            let campo = |k: &str| l.and_then(|l| l.get(k)).map(|j| j.s()).unwrap_or_default();
            let mut vz = VozPiper {
                id: id.clone(),
                nome: x.get("name").map(|j| j.s()).unwrap_or_default(),
                cod: campo("code"),
                familia: campo("family"),
                nativo: campo("name_native"),
                regiao: campo("region"),
                qual: x.get("quality").map(|j| j.s()).unwrap_or_default(),
                falantes: x.get("num_speakers").map(|j| j.n() as u32).unwrap_or(1).max(1),
                ..Default::default()
            };
            if let Some(J::O(fs)) = x.get("files") {
                for (p, f) in fs {
                    let t = (p.clone(), f.get("size_bytes").map(|j| j.n() as u64).unwrap_or(0), f.get("md5_digest").map(|j| j.s()).unwrap_or_default());
                    if p.ends_with(".onnx") {
                        vz.onnx = t;
                    } else if p.ends_with(".onnx.json") {
                        vz.json = t;
                    }
                }
            }
            // só os pares completos e com nomes seguros
            if vz.onnx.1 > 0 && !vz.json.0.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
                v.push(vz);
            }
        }
        // a comunidade: os repositórios do Hugging Face com pares do Piper (sem as cópias das oficiais)
        let codigos: Vec<(String, String, String)> = {
            let mut c: Vec<(String, String, String)> = v.iter().map(|x| (x.cod.clone(), x.nativo.clone(), x.regiao.clone())).collect();
            c.dedup_by(|a, b| a.0 == b.0);
            c
        };
        for mut c in vz_comunidade(&v, &codigos) {
            if let Some(k) = codigos.iter().find(|k| k.0 == c.cod) {
                c.nativo = k.1.clone();
                c.regiao = k.2.clone();
            }
            v.push(c);
        }
        // o que está na pasta e não está em lista nenhuma (importadas ou copiadas à mão) também aparece
        if let Ok(rd) = std::fs::read_dir(d.join("vozes")) {
            for e in rd.flatten() {
                let p = e.path();
                let Some(id) = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".onnx")).map(|x| x.to_string()) else { continue };
                if v.iter().any(|x| x.id == id) || !vz_instalada(&id) {
                    continue;
                }
                let conf = std::fs::read_to_string(d.join("vozes").join(format!("{id}.onnx.json"))).unwrap_or_default();
                let mut i = 0;
                let cod = json_le(conf.as_bytes(), &mut i).and_then(|j| j.get("language").and_then(|l| l.get("code")).map(|c| c.s())).filter(|c| !c.is_empty()).unwrap_or_else(|| vz_acha_cod(&id, &codigos));
                let k = codigos.iter().find(|k| k.0 == cod).cloned().unwrap_or_default();
                v.push(VozPiper { nome: vz_nome_livre(&id, &cod), familia: cod.split('_').next().unwrap_or("").to_string(), cod, nativo: k.1, regiao: k.2, importada: true, id, ..Default::default() });
            }
        }
        let ordem = |q: &str| match q {
            "high" => 0,
            "medium" => 1,
            "low" => 2,
            _ => 3,
        };
        v.sort_by(|a, b| a.cod.cmp(&b.cod).then(a.nome.cmp(&b.nome)).then(ordem(&a.qual).cmp(&ordem(&b.qual))));
        log!("vozes: catálogo com {} vozes", v.len());
        *VZ_CAT.lock().unwrap() = Some(Ok(v));
    });
}

/// o código do idioma (pt_BR) escondido num nome ("dii_pt-BR", "piper-pt-br-faber"), entre os que o catálogo conhece
fn vz_acha_cod(s: &str, codigos: &[(String, String, String)]) -> String {
    let b: Vec<char> = s.chars().collect();
    for i in 0..b.len().saturating_sub(4) {
        if b[i].is_ascii_alphabetic() && b[i + 1].is_ascii_alphabetic() && matches!(b[i + 2], '_' | '-') && b[i + 3].is_ascii_alphabetic() && b[i + 4].is_ascii_alphabetic() {
            if i > 0 && b[i - 1].is_ascii_alphabetic() || b.get(i + 5).is_some_and(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            let c = format!("{}{}_{}{}", b[i].to_ascii_lowercase(), b[i + 1].to_ascii_lowercase(), b[i + 3].to_ascii_uppercase(), b[i + 4].to_ascii_uppercase());
            if codigos.iter().any(|k| k.0 == c) {
                return c;
            }
        }
    }
    String::new()
}
/// o nome de uma voz da comunidade: o nome do arquivo sem o idioma, a qualidade e as palavras de sempre
fn vz_nome_livre(s: &str, cod: &str) -> String {
    let fora = ["piper", "pipertts", "tts", "onnx", "voice", "model", "high", "medium", "low", "x", "finetune", "fine", "tune"];
    let (fam, reg) = (cod.split('_').next().unwrap_or("").to_lowercase(), cod.split('_').nth(1).unwrap_or("").to_lowercase());
    let partes: Vec<&str> = s.split(|c: char| matches!(c, '-' | '_' | ' ' | '/' | '.')).filter(|p| {
        let l = p.to_lowercase();
        !p.is_empty() && !fora.contains(&l.as_str()) && (fam.is_empty() || (l != fam && l != reg))
    }).collect();
    partes.join(" ")
}
/// a lista da comunidade (guardada por 7 dias em voz-local\comunidade.json)
fn vz_comunidade(oficiais: &[VozPiper], codigos: &[(String, String, String)]) -> Vec<VozPiper> {
    let arq = vz_pasta().join("comunidade.json");
    let velho = std::fs::metadata(&arq).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(true, |e| e.as_secs() > 7 * 86400);
    if velho {
        let tmp = vz_pasta().join("comunidade.json.baixando");
        let ok = vz_roda("curl.exe", &["-L", "-f", "-s", "--retry", "2", "-o", &tmp.to_string_lossy(), "https://huggingface.co/api/models?search=piper&limit=1000&full=true"]).is_some_and(|o| o.status.success());
        if ok {
            let _ = std::fs::rename(&tmp, &arq);
        } else {
            let _ = std::fs::remove_file(&tmp);
            log!("vozes: a lista da comunidade não baixou (fica a guardada)");
        }
    }
    let v = vz_pares(&std::fs::read(&arq).unwrap_or_default(), oficiais, codigos);
    log!("vozes: {} vozes da comunidade", v.len());
    v
}

/// os pares do Piper numa resposta da API de modelos do Hugging Face (sem as cópias das oficiais e os checkpoints)
fn vz_pares(b: &[u8], oficiais: &[VozPiper], codigos: &[(String, String, String)]) -> Vec<VozPiper> {
    let mut i = 0;
    let Some(J::A(ms)) = json_le(b, &mut i) else { return Vec::new() };
    let mut v: Vec<VozPiper> = Vec::new();
    for m in &ms {
        let repo = m.get("id").map(|j| j.s()).unwrap_or_default();
        if repo.is_empty() || repo.eq_ignore_ascii_case("rhasspy/piper-voices") {
            continue;
        }
        let baixados = m.get("downloads").map(|j| j.n() as u64).unwrap_or(0);
        let fs: Vec<String> = match m.get("siblings") {
            Some(J::A(s)) => s.iter().filter_map(|x| x.get("rfilename").map(|j| j.s())).collect(),
            _ => continue,
        };
        for f in fs.iter().filter(|f| f.ends_with(".onnx")) {
            let l = f.to_lowercase();
            if !fs.contains(&format!("{f}.json")) || l.contains("epoch") || l.contains("checkpoint") || l.contains("lightning_logs") || f.contains("..") {
                continue;
            }
            let stem = f.rsplit('/').next().unwrap_or(f).trim_end_matches(".onnx").to_string();
            let generico = matches!(stem.to_lowercase().as_str(), "model" | "voice" | "base" | "out" | "final");
            let bruto = if generico || stem.len() < 3 { repo.rsplit('/').next().unwrap_or(&repo).to_string() } else { stem.clone() };
            let id: String = bruto.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' }).collect();
            if id.is_empty() || oficiais.iter().any(|x| x.id == id) {
                continue; // cópia de uma oficial
            }
            if let Some(x) = v.iter_mut().find(|x| x.id == id) {
                if baixados > x.baixados {
                    x.baixados = baixados;
                    x.repo = repo.clone();
                    x.onnx.0 = f.clone();
                    x.json.0 = format!("{f}.json");
                }
                continue;
            }
            let mut cod = vz_acha_cod(&stem, codigos);
            if cod.is_empty() {
                cod = vz_acha_cod(&repo, codigos);
            }
            let qual = if l.contains("x_low") { "x_low" } else if l.contains("high") { "high" } else if l.contains("medium") { "medium" } else if l.contains("low") { "low" } else { "" };
            let mut nome = vz_nome_livre(&bruto, &cod);
            if nome.is_empty() {
                nome = vz_nome_livre(repo.rsplit('/').next().unwrap_or(&repo), &cod);
            }
            v.push(VozPiper { id, nome, familia: cod.split('_').next().unwrap_or("").to_string(), cod, qual: qual.into(), falantes: 1, onnx: (f.clone(), 0, String::new()), json: (format!("{f}.json"), 0, String::new()), repo: repo.clone(), baixados, ..Default::default() });
        }
    }
    v.sort_by(|a, b| b.baixados.cmp(&a.baixados));
    v
}

// ---- a busca no Hugging Face (o que a pessoa digita no campo da página): só os repositórios com um par do Piper
static VZ_BUSCA: std::sync::Mutex<Option<(String, Option<Vec<VozPiper>>)>> = std::sync::Mutex::new(None);
fn vz_url_q(q: &str) -> String {
    q.bytes().map(|c| if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.') { (c as char).to_string() } else { format!("%{c:02X}") }).collect()
}
fn vz_busca_executa(q: String) {
    let q = q.trim().to_string();
    if q.is_empty() {
        *VZ_BUSCA.lock().unwrap() = None;
        vz_ui().fonte = 0;
        return;
    }
    let lista: Vec<VozPiper> = VZ_CAT.lock().unwrap().as_ref().and_then(|r| r.as_ref().ok()).cloned().unwrap_or_default();
    *VZ_BUSCA.lock().unwrap() = Some((q.clone(), None));
    let u = vz_ui();
    u.fonte = 3;
    u.alvo = 0.0;
    log!("vozes: buscando \"{q}\" no Hugging Face");
    std::thread::spawn(move || {
        let oficiais: Vec<VozPiper> = lista.iter().filter(|x| x.repo.is_empty() && !x.importada).cloned().collect();
        let mut codigos: Vec<(String, String, String)> = oficiais.iter().map(|x| (x.cod.clone(), x.nativo.clone(), x.regiao.clone())).collect();
        codigos.dedup_by(|a, b| a.0 == b.0);
        // as oficiais e as já listadas que combinam com o texto entram primeiro
        let ql = q.to_lowercase();
        let mut v: Vec<VozPiper> = lista.iter().filter(|x| x.id.to_lowercase().contains(&ql) || x.nome.to_lowercase().contains(&ql) || x.repo.to_lowercase().contains(&ql) || vz_lingua(&x.cod, &x.nativo, &x.regiao).to_lowercase().contains(&ql)).cloned().collect();
        let tmp = std::env::temp_dir().join("Nova-busca-vozes.json");
        for termo in [q.clone(), format!("piper {q}")] {
            let url = format!("https://huggingface.co/api/models?search={}&limit=300&full=true", vz_url_q(&termo));
            let ok = vz_roda("curl.exe", &["-L", "-f", "-s", "--retry", "1", "-o", &tmp.to_string_lossy(), &url]).is_some_and(|o| o.status.success());
            if ok {
                for mut c in vz_pares(&std::fs::read(&tmp).unwrap_or_default(), &oficiais, &codigos) {
                    if v.iter().any(|x| x.id == c.id) {
                        continue;
                    }
                    if let Some(k) = codigos.iter().find(|k| k.0 == c.cod) {
                        c.nativo = k.1.clone();
                        c.regiao = k.2.clone();
                    }
                    v.push(c);
                }
            }
        }
        let _ = std::fs::remove_file(&tmp);
        log!("vozes: \"{q}\" achou {} vozes", v.len());
        let mut g = VZ_BUSCA.lock().unwrap();
        if g.as_ref().is_some_and(|x| x.0 == q) {
            *g = Some((q, Some(v)));
        }
    });
}
/// o campo da busca usa o mesmo editor do chat (o rascunho do chat fica guardado enquanto isso)
fn vz_buscando() -> bool {
    VZ_UI.get().as_ref().is_some_and(|u| u.buscando)
}
fn vz_busca_comeca() {
    let a = ia();
    let u = vz_ui();
    if a.digitando {
        escrita_fim();
    }
    u.rascunho = std::mem::take(&mut a.escrito);
    a.escrito = u.busca.clone();
    u.buscando = true;
    a.digitando = true;
    a.escrito_at = anim::now();
    (px().cur, px().ancora) = (usize::MAX, None);
    let st = s();
    unsafe {
        let ex = GetWindowLongPtrW(st.wnd, GWL_EXSTYLE);
        SetWindowLongPtrW(st.wnd, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
        let _ = SetForegroundWindow(st.wnd);
        let _ = SetFocus(st.wnd);
    }
    update_timers();
}
/// a escrita acabou (Enter, Esc ou clique fora): o texto volta a ser da busca e o rascunho do chat volta
fn vz_busca_solta() {
    let Some(u) = VZ_UI.get().as_mut() else { return };
    if !u.buscando {
        return;
    }
    let a = ia();
    u.busca = std::mem::take(&mut a.escrito);
    a.escrito = std::mem::take(&mut u.rascunho);
    u.buscando = false;
}

// ---- o download (um por vez)
#[derive(Default, Clone)]
struct VzBaixa {
    id: String,
    fase: u8, // 0 nada, 1 motor, 2 voz, 3 conferindo, 4 erro
    feito: u64,
    total: u64,
    erro: String,
}
static VZ_BX: std::sync::Mutex<Option<VzBaixa>> = std::sync::Mutex::new(None);
static VZ_CANCELA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn vz_bx() -> VzBaixa {
    VZ_BX.lock().unwrap().clone().unwrap_or_default()
}
fn vz_bx_poe(f: impl FnOnce(&mut VzBaixa)) {
    let mut g = VZ_BX.lock().unwrap();
    f(g.get_or_insert_with(VzBaixa::default));
}
/// baixa um arquivo com o curl (continua de onde parou), atualizando o progresso; true = chegou inteiro
fn vz_curl(url: &str, dest: &std::path::Path, total: u64, base: u64) -> bool {
    use std::os::windows::process::CommandExt;
    use std::sync::atomic::Ordering;
    let Ok(mut ch) = std::process::Command::new(vz_sistema("curl.exe"))
        .args(["-L", "-f", "-s", "--retry", "2", "-C", "-", "-o", &dest.to_string_lossy(), url])
        .creation_flags(0x0800_0000)
        .spawn()
    else {
        return false;
    };
    loop {
        let n = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        vz_bx_poe(|b| b.feito = base + n.min(total));
        if VZ_CANCELA.load(Ordering::SeqCst) {
            let _ = ch.kill();
            let _ = ch.wait();
            return false;
        }
        match ch.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(150)),
            Err(_) => return false,
        }
    }
    // o curl pode reclamar quando o arquivo já estava inteiro (416): vale o tamanho; sem o tamanho (comunidade), vale o curl
    let n = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    if total == 0 { ch.wait().is_ok_and(|s| s.success()) && n > 0 } else { n == total }
}
fn vz_baixa(v: VozPiper) {
    use std::sync::atomic::Ordering;
    if matches!(vz_bx().fase, 1..=3) {
        return;
    }
    VZ_CANCELA.store(false, Ordering::SeqCst);
    vz_bx_poe(|b| *b = VzBaixa { id: v.id.clone(), fase: 2, feito: 0, total: v.onnx.1 + v.json.1, erro: String::new() });
    log!("vozes: baixando {} ({} MB)", v.id, (v.onnx.1 + v.json.1) / 1_000_000);
    std::thread::spawn(move || {
        let d = vz_pasta();
        let vozes = d.join("vozes");
        let _ = std::fs::create_dir_all(&vozes);
        let falha = |e: String| {
            log!("vozes: {} não instalou: {e}", v.id);
            vz_bx_poe(|b| {
                b.fase = if VZ_CANCELA.load(Ordering::SeqCst) { 0 } else { 4 };
                b.erro = e;
            });
        };
        // o motor, se ainda não há
        if !vz_motor_ok() {
            vz_bx_poe(|b| {
                b.fase = 1;
                b.feito = 0;
                b.total = VZ_MOTOR_MB;
            });
            let zip = d.join("piper.zip.baixando");
            if !vz_curl(VZ_MOTOR_URL, &zip, VZ_MOTOR_MB, 0) {
                return falha(tr("O motor Piper não baixou"));
            }
            let ok = vz_roda("tar.exe", &["-xf", &zip.to_string_lossy(), "-C", &d.to_string_lossy()]).is_some_and(|o| o.status.success());
            let _ = std::fs::remove_file(&zip);
            if !ok || !vz_motor_ok() {
                return falha(tr("O motor Piper não abriu"));
            }
            vz_bx_poe(|b| {
                b.fase = 2;
                b.feito = 0;
                b.total = v.onnx.1 + v.json.1;
            });
        }
        // os dois arquivos ao lado, como .baixando; a voz ativa não é tocada até os dois conferirem
        let base = if v.repo.is_empty() { format!("https://huggingface.co/rhasspy/piper-voices/resolve/{VZ_REV}/") } else { format!("https://huggingface.co/{}/resolve/main/", v.repo) };
        let tmp_j = vozes.join(format!("{}.onnx.json.baixando", v.id));
        let tmp_o = vozes.join(format!("{}.onnx.baixando", v.id));
        if !vz_curl(&format!("{base}{}", v.json.0), &tmp_j, v.json.1, 0) || !vz_curl(&format!("{base}{}", v.onnx.0), &tmp_o, v.onnx.1, v.json.1) {
            return falha(tr("O download parou; tente de novo"));
        }
        vz_bx_poe(|b| b.fase = 3);
        if !v.repo.is_empty() {
            // a comunidade não publica tamanho e MD5: confere que é mesmo um par do Piper
            let conf = std::fs::read_to_string(&tmp_j).unwrap_or_default();
            let n = std::fs::metadata(&tmp_o).map(|m| m.len()).unwrap_or(0);
            if !conf.contains("phoneme_id_map") || n < 500_000 {
                let _ = std::fs::remove_file(&tmp_j);
                let _ = std::fs::remove_file(&tmp_o);
                return falha(tr("Isto não é uma voz do Piper"));
            }
        }
        for (tmp, (_, tam, md5)) in [(&tmp_j, &v.json), (&tmp_o, &v.onnx)] {
            if *tam == 0 {
                continue;
            }
            let n = std::fs::metadata(tmp).map(|m| m.len()).unwrap_or(0);
            let h = vz_md5(tmp);
            if n != *tam || (!md5.is_empty() && h != md5.to_lowercase()) {
                let _ = std::fs::remove_file(&tmp_j);
                let _ = std::fs::remove_file(&tmp_o);
                return falha(format!("{} ({n}/{tam} bytes)", tr("O arquivo não conferiu com o catálogo")));
            }
        }
        // ativa o par (a configuração antes do modelo) e tira a cópia limpa velha
        let fj = vozes.join(format!("{}.onnx.json", v.id));
        let fo = vozes.join(format!("{}.onnx", v.id));
        let _ = std::fs::remove_file(vozes.join(format!("{}.piper.json", v.id)));
        let _ = std::fs::remove_file(&fj);
        let _ = std::fs::remove_file(&fo);
        if std::fs::rename(&tmp_j, &fj).is_err() || std::fs::rename(&tmp_o, &fo).is_err() {
            return falha(tr("Não deu para gravar a voz"));
        }
        vz_lista_poe("baixadas.txt", &v.id, true);
        log!("vozes: {} instalada{}", v.id, if v.repo.is_empty() { " e conferida (MD5)" } else { " (comunidade)" });
        vz_bx_poe(|b| *b = VzBaixa::default());
    });
}
fn vz_remove(id: &str) {
    let vozes = vz_pasta().join("vozes");
    for ext in [".onnx", ".onnx.json", ".piper.json", ".onnx.baixando", ".onnx.json.baixando"] {
        let _ = std::fs::remove_file(vozes.join(format!("{id}{ext}")));
    }
    vz_lista_poe("baixadas.txt", id, false);
    log!("vozes: {id} removida");
}
/// importa um par .onnx/.onnx.json treinado para o Piper (copiado para a pasta das vozes; o original fica onde está)
fn vz_importa() {
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Some(p) = comum::app2d::pick_file(false, &[("Piper (*.onnx)", "*.onnx")], None, None) else { return };
        let orig = std::path::PathBuf::from(&p);
        let conf = std::path::PathBuf::from(format!("{p}.json"));
        let id: String = orig.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default().chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).collect();
        if id.is_empty() || !conf.is_file() {
            log!("vozes: importar precisa do .onnx e do .onnx.json lado a lado ({p})");
            vz_bx_poe(|b| *b = VzBaixa { fase: 4, erro: tr("Falta o .onnx.json ao lado do modelo"), ..Default::default() });
            return;
        }
        let vozes = vz_pasta().join("vozes");
        let _ = std::fs::create_dir_all(&vozes);
        if std::fs::copy(&conf, vozes.join(format!("{id}.onnx.json"))).is_ok() && std::fs::copy(&orig, vozes.join(format!("{id}.onnx"))).is_ok() {
            vz_lista_poe("importadas.txt", &id, true);
            log!("vozes: {id} importada de {p}");
            vz_catalogo_pede(true);
        }
    });
}

// ---- as amostras: antes de baixar, o MP3 da galeria oficial (tocado pelo MCI numa thread só dele); baixada, a própria
// voz no PC (para os idiomas com frase pronta)
enum VzMci {
    Toca(std::path::PathBuf),
    Para,
}
static VZ_MCI: std::sync::Mutex<Option<std::sync::mpsc::Sender<VzMci>>> = std::sync::Mutex::new(None);
/// (id, 1 = carregando, 2 = tocando o MP3, 3 = falando no PC; quando acaba o MP3)
static VZ_TOCA: std::sync::Mutex<(String, u8, u64)> = std::sync::Mutex::new((String::new(), 0, 0));
fn vz_agora() -> u64 {
    unsafe { comum::windows::Win32::System::SystemInformation::GetTickCount64() }
}
fn vz_mci(c: VzMci) {
    let mut g = VZ_MCI.lock().unwrap();
    if g.is_none() {
        let (tx, rx) = std::sync::mpsc::channel::<VzMci>();
        std::thread::spawn(move || {
            use comum::windows::Win32::Media::Multimedia::mciSendStringW;
            let manda = |s: &str, ret: Option<&mut [u16]>| unsafe { mciSendStringW(&HSTRING::from(s), ret, None) };
            for c in rx {
                manda("close nova_amostra", None);
                if let VzMci::Toca(p) = c {
                    if manda(&format!("open \"{}\" type mpegvideo alias nova_amostra", p.display()), None) == 0 {
                        let vol = (crate::voz::volume_voz() * 1000.0).round() as i32;
                        manda(&format!("setaudio nova_amostra volume to {vol}"), None);
                        let mut b = [0u16; 64];
                        manda("status nova_amostra length", Some(&mut b));
                        let ms: u64 = String::from_utf16_lossy(&b).trim_matches('\0').trim().parse().unwrap_or(5000);
                        manda("play nova_amostra", None);
                        let mut t = VZ_TOCA.lock().unwrap();
                        if t.1 == 1 {
                            t.1 = 2;
                            t.2 = vz_agora() + ms + 150;
                        }
                    } else {
                        VZ_TOCA.lock().unwrap().1 = 0;
                    }
                }
            }
        });
        *g = Some(tx);
    }
    if let Some(tx) = g.as_ref() {
        let _ = tx.send(c);
    }
}
fn vz_frase(familia: &str, nome: &str) -> Option<String> {
    Some(match familia {
        "pt" => format!("Olá! Eu sou {nome}. Seu download terminou. Quer abrir o arquivo agora ou deixar pra depois?"),
        "en" => format!("Hi! I'm {nome}. This is how I'll read the Island's replies."),
        "es" => format!("¡Hola! Soy {nome}. Así voy a leer las respuestas de la Isla."),
        "fr" => format!("Bonjour ! Je suis {nome}. Voici comment je lirai les réponses de l'Île."),
        "de" => format!("Hallo! Ich bin {nome}. So lese ich die Antworten der Insel vor."),
        "it" => format!("Ciao! Sono {nome}. Ecco come leggerò le risposte dell'Isola."),
        _ => return None,
    })
}
fn vz_tocando(id: &str) -> u8 {
    let mut t = VZ_TOCA.lock().unwrap();
    if t.0 != id {
        return 0;
    }
    // acabou?
    if (t.1 == 2 && vz_agora() > t.2) || (t.1 == 3 && !crate::voz::falando() && vz_agora() > t.2) {
        t.1 = 0;
    }
    t.1
}
fn vz_para_amostra() {
    let tinha = std::mem::take(&mut *VZ_TOCA.lock().unwrap());
    if tinha.1 == 2 || tinha.1 == 1 {
        vz_mci(VzMci::Para);
    }
    if tinha.1 == 3 {
        crate::voz::calar();
    }
}
fn vz_amostra(v: &VozPiper) {
    if vz_tocando(&v.id) != 0 {
        vz_para_amostra();
        return;
    }
    vz_para_amostra();
    let nome = vz_nome(v);
    if vz_instalada(&v.id) && vz_motor_ok() {
        if let Some(f) = vz_frase(&v.familia, &nome) {
            *VZ_TOCA.lock().unwrap() = (v.id.clone(), 3, vz_agora() + 1500);
            crate::voz::falar_piper(&f, &v.id);
            return;
        }
    }
    if v.importada || !v.repo.is_empty() {
        return;
    }
    *VZ_TOCA.lock().unwrap() = (v.id.clone(), 1, 0);
    let (id, url) = (v.id.clone(), format!("https://rhasspy.github.io/piper-samples/samples/{}/{}/{}/{}/speaker_0.mp3", v.familia, v.cod, v.nome, v.qual));
    std::thread::spawn(move || {
        let d = std::env::temp_dir().join("Nova-amostras");
        let _ = std::fs::create_dir_all(&d);
        // só a amostra desta vez fica (temporária); as outras saem
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                if e.path().file_stem().map(|x| x.to_string_lossy().into_owned()) != Some(id.clone()) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let p = d.join(format!("{id}.mp3"));
        if !p.is_file() {
            let tmp = d.join(format!("{id}.mp3.baixando"));
            let ok = vz_roda("curl.exe", &["-L", "-f", "-s", "-o", &tmp.to_string_lossy(), &url]).is_some_and(|o| o.status.success());
            if !ok || std::fs::rename(&tmp, &p).is_err() {
                let _ = std::fs::remove_file(&tmp);
                log!("vozes: a amostra de {id} não baixou");
                let mut t = VZ_TOCA.lock().unwrap();
                if t.0 == id {
                    t.1 = 0;
                }
                return;
            }
        }
        if VZ_TOCA.lock().unwrap().0 == id {
            vz_mci(VzMci::Toca(p));
        }
    });
}

// ---- nomes
fn vz_nome(v: &VozPiper) -> String {
    let n = v.nome.replace('_', " ");
    n.split(' ').map(|p| {
        let mut c = p.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}
fn vz_qualidade(q: &str) -> String {
    tr(match q {
        "high" => "Alta",
        "medium" => "Média",
        "low" => "Baixa",
        "x_low" => "Muito baixa",
        _ => "Importada",
    })
}
fn vz_lingua(cod: &str, nativo: &str, regiao: &str) -> String {
    match cod {
        "pt_BR" => "Português (Brasil)".into(),
        "pt_PT" => "Português (Portugal)".into(),
        "en_US" => "English (US)".into(),
        "en_GB" => "English (UK)".into(),
        "es_ES" => "Español (España)".into(),
        "es_MX" => "Español (México)".into(),
        "es_AR" => "Español (Argentina)".into(),
        "zh_CN" => "中文（普通话）".into(),
        "zh_TW" => "中文（台灣）".into(),
        _ => {
            let mut c = nativo.chars();
            let n = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_else(|| cod.to_string());
            if regiao.is_empty() { n } else { format!("{n} ({regiao})") }
        }
    }
}
fn vz_mb(b: u64) -> String {
    if b >= 1_000_000 { format!("{:.0} MB", b as f64 / 1_000_000.0) } else { format!("{} KB", (b / 1000).max(1)) }
}

// ---- a página
#[derive(Default)]
struct VzUi {
    lingua: String,
    fonte: u8, // 0 oficiais, 1 comunidade, 2 baixadas, 3 a busca
    busca: String,
    barra: RectF,   // a trilha da barra de rolagem, na janela (para arrastar)
    barra_k: f32,   // o tamanho do polegar (0..1)
    vista: f32,
    buscando: bool,
    rascunho: String,
    menu: bool,
    alvo: f32,
    max: f32,
    visiveis: Vec<VozPiper>,
}
static VZ_UI: Global<Option<VzUi>> = Global::new(None);
/// o idioma que abre a página: o do Nova (antes era sempre pt_BR, e quem usa o Nova em chinês/inglês não achava as
/// vozes do seu idioma nem as que já estavam baixadas)
fn vz_lingua_padrao() -> String {
    let l = comum::idioma::locale().to_lowercase();
    if l.starts_with("zh") {
        "zh_CN".into()
    } else if l.starts_with("en") {
        "en_US".into()
    } else if l.starts_with("pt") {
        "pt_BR".into()
    } else {
        String::new() // todos os idiomas: o catálogo mostra as baixadas e as do sistema no topo
    }
}
fn vz_ui() -> &'static mut VzUi {
    VZ_UI.get().get_or_insert_with(|| VzUi {
        lingua: shell::setting("ilha_vozes_lingua", &vz_lingua_padrao()),
        ..Default::default()
    })
}
/// a página das vozes está pedindo quadros (baixando, carregando ou tocando)
fn vz_ocupado() -> bool {
    let st = s();
    if !(st.mode == Mode::Open && st.tab == TAB_IA && ia().sub == SUB_VOZES) {
        return false;
    }
    matches!(vz_bx().fase, 1..=3) || VZ_CAT.lock().unwrap().is_none() || VZ_TOCA.lock().unwrap().1 != 0
}
unsafe fn px_vozes(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF) {
    let f = fonts();
    let u = vz_ui();
    if st_foto() {
        vz_catalogo_foto();
    } else {
        vz_catalogo_pede(false);
    }
    let mut y = ca.top;
    // o título e "Importar"
    quadradinho(dc, br, rf(ca.left, y, ca.left + 22.0, y + 22.0), (0x5ac8fa, 0x2f8fff), "waveform");
    text(dc, br, &tr("Vozes"), &f.val, rf(ca.left + 30.0, y - 1.0, ca.right - 200.0, y + 23.0), WHITE);
    let imp = tr("Importar");
    let iw = largura_texto(&imp, &f.small) + 40.0;
    let ir = rf(ca.right - iw, y, ca.right, y + 22.0);
    chip(dc, br, ir, 11.0, hq(HitId::VzImporta, 0));
    sym(dc, br, "folder.badge.plus", around(ir.left + 14.0, y + 11.0, 13.0, 11.0), GRAY);
    text(dc, br, &imp, &f.small, rf(ir.left + 25.0, ir.top, ir.right, ir.bottom), WHITE);
    add_hit(HitId::VzImporta, ir, 0);
    // a voz em uso
    let em_uso = if shell::setting("ilha_ia_motor", "windows") == "piper" { shell::setting("ilha_ia_voz_piper", crate::voz::voz_local_padrao()) } else { String::new() };
    let nota = if !vz_motor_ok() {
        format!("{} · {}", tr("Roda no PC, sem internet"), tr("o motor Piper (22 MB) baixa junto com a primeira voz"))
    } else if em_uso.is_empty() {
        format!("{} · {}", tr("Roda no PC, sem internet"), tr("nenhuma voz do Piper em uso"))
    } else {
        let nome = VZ_CAT.lock().unwrap().as_ref().and_then(|r| r.as_ref().ok()).and_then(|v| v.iter().find(|x| x.id == em_uso).map(|x| format!("{} ({})", vz_nome(x), vz_qualidade(&x.qual)))).unwrap_or_else(|| em_uso.clone());
        format!("{} · {} {}", tr("Roda no PC, sem internet"), tr("em uso:"), nome)
    };
    // a busca no Hugging Face (o mesmo editor do chat)
    let br_ = rf(ca.left + 30.0 + largura_texto(&tr("Vozes"), &f.val) + 14.0, y - 1.0, ir.left - 8.0, y + 23.0);
    let ativo = u.buscando;
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if ativo { 0.12 } else { 0.06 + 0.05 * hq(HitId::VzBusca, 0).min(1.0) })));
    dc.FillRoundedRectangle(&comum::rr(br_, 12.0, 12.0), br);
    if ativo {
        br.SetColor(&tinta(&alfa(acc(), 0.8)));
        dc.DrawRoundedRectangle(&comum::rr(br_, 12.0, 12.0), br, 1.2, None);
    }
    sym(dc, br, "magnifyingglass", around(br_.left + 14.0, y + 11.0, 12.0, 12.0), GRAY);
    let tx = rf(br_.left + 27.0, br_.top, br_.right - 26.0, br_.bottom);
    let txt = if ativo { ia().escrito.clone() } else { u.busca.clone() };
    if txt.is_empty() && !ativo {
        text(dc, br, &tr("Buscar vozes no Hugging Face (ex.: pt_BR, miro, female)"), &f.small, tx, GRAY2);
    } else {
        text(dc, br, &txt, &f.small, tx, WHITE);
    }
    if ativo && (anim::now() - px().tecla_at) % 1000.0 < 550.0 {
        let antes: String = txt.chars().take(px().cur.min(txt.chars().count())).collect();
        let cx = (tx.left + largura_texto(&antes, &f.small)).min(tx.right);
        br.SetColor(&tinta(&acc()));
        dc.FillRectangle(&rf(cx, y + 4.0, cx + 1.5, y + 18.0), br);
        start_frames();
    }
    add_hit(HitId::VzBusca, br_, 0);
    if !txt.is_empty() || VZ_BUSCA.lock().unwrap().is_some() {
        let xr = rf(br_.right - 24.0, br_.top + 2.0, br_.right - 4.0, br_.bottom - 2.0);
        text(dc, br, "×", &f.sub_c, xr, if hover(HitId::VzLimpa, 0) { WHITE } else { GRAY });
        add_hit(HitId::VzLimpa, xr, 0);
    }
    y += 32.0;
    // o idioma (abre a grade) e "Baixadas"
    let cat = VZ_CAT.lock().unwrap().as_ref().map(|r| r.as_ref().map(|v| v.clone()).map_err(|e| e.clone()));
    let lista: Vec<VozPiper> = match &cat {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    let rot_l = lista.iter().find(|x| x.cod == u.lingua).map(|x| vz_lingua(&x.cod, &x.nativo, &x.regiao)).unwrap_or_else(|| if u.lingua.is_empty() { tr("Todos os idiomas") } else { u.lingua.clone() });
    let lw = largura_texto(&rot_l, &f.sub) + 52.0;
    let lr = rf(ca.left, y, ca.left + lw, y + 26.0);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if u.menu { 0.16 } else { 0.07 + 0.06 * hq(HitId::VzLingua, 0).min(1.0) })));
    dc.FillRoundedRectangle(&comum::rr(lr, 13.0, 13.0), br);
    sym(dc, br, "globe", around(lr.left + 15.0, y + 13.0, 13.0, 13.0), acc());
    text(dc, br, &rot_l, &f.sub, rf(lr.left + 28.0, y, lr.right - 18.0, y + 26.0), WHITE);
    sym(dc, br, "chevron.down", around(lr.right - 12.0, y + 13.5, 8.0, 5.0), GRAY);
    add_hit(HitId::VzLingua, lr, 0);
    // de onde: as oficiais, as da comunidade ou as baixadas
    let mut brr = rf(lr.right, y, lr.right, y + 26.0);
    let busca = VZ_BUSCA.lock().unwrap().clone();
    let abas: &[&str] = if busca.is_some() { &["Oficiais", "Comunidade", "Baixadas", "Resultados"] } else { &["Oficiais", "Comunidade", "Baixadas"] };
    for (k, nome_f) in abas.iter().enumerate() {
        let t = tr(nome_f);
        let bw = largura_texto(&t, &f.sub) + 26.0;
        brr = rf(brr.right + 8.0, y, brr.right + 8.0 + bw, y + 26.0);
        br.SetColor(&tinta(&if u.fonte == k as u8 { col(1.0, 1.0, 1.0, 0.18) } else { col(1.0, 1.0, 1.0, 0.07 + 0.06 * hq(HitId::VzSo, k as i32).min(1.0)) }));
        dc.FillRoundedRectangle(&comum::rr(brr, 13.0, 13.0), br);
        text(dc, br, &t, &f.sub_c, brr, WHITE);
        add_hit(HitId::VzSo, brr, k as i32);
    }
    let bx = vz_bx();
    if bx.fase == 4 && !bx.erro.is_empty() {
        text(dc, br, &bx.erro, &f.small_r, rf(brr.right + 8.0, y, ca.right, y + 26.0), col(1.0, 0.6, 0.45, 1.0));
    } else {
        text(dc, br, &nota, &f.small_r, rf(brr.right + 10.0, y, ca.right, y + 26.0), GRAY2);
    }
    y += 36.0;
    // a lista em cima; embaixo, o rodapé com "1–6 de 190" e as setas de página
    let area = rf(ca.left, y, ca.right, ca.bottom - 30.0);
    // a lista filtrada
    if u.fonte == 3 && busca.is_none() {
        u.fonte = 0;
    }
    u.visiveis = if u.fonte == 3 { busca.as_ref().and_then(|b| b.1.clone()).unwrap_or_default() } else { lista
        .iter()
        .filter(|x| match u.fonte {
            2 => vz_instalada(&x.id),
            1 => !x.repo.is_empty() && (u.lingua.is_empty() || x.cod == u.lingua),
            _ => x.repo.is_empty() && !x.importada && (u.lingua.is_empty() || x.cod == u.lingua),
        })
        .cloned()
        .collect() };
    match &cat {
        None => {
            text(dc, br, &tr("Carregando o catálogo de vozes…"), &f.small_c, area, GRAY);
        }
        Some(Err(e)) => {
            text(dc, br, e, &f.small_c, area, GRAY);
        }
        Some(Ok(_)) if u.fonte == 3 && busca.as_ref().is_some_and(|b| b.1.is_none()) => {
            text(dc, br, &tr("Buscando no Hugging Face…"), &f.small_c, area, GRAY);
        }
        Some(Ok(_)) if u.fonte == 3 && u.visiveis.is_empty() => {
            text(dc, br, &tr("Nenhuma voz do Piper encontrada para essa busca"), &f.small_c, area, GRAY);
        }
        Some(Ok(_)) if u.visiveis.is_empty() => {
            text(dc, br, &tr(if u.fonte == 2 { "Nenhuma voz baixada ainda" } else { "Nenhuma voz neste idioma" }), &f.small_c, area, GRAY);
        }
        _ => {}
    }
    let (rh, gap) = (50.0f32, 6.0f32);
    let n = u.visiveis.len();
    let total = n as f32 * (rh + gap) - gap;
    let vista = area.bottom - area.top;
    u.max = (total - vista).max(0.0);
    u.alvo = u.alvo.clamp(0.0, u.max);
    let off = mola_px(K_VOZES, u.alvo);
    dc.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let larg = area.right - area.left - if u.max > 0.0 { 8.0 } else { 0.0 };
    let tf_nome = fonte_n(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    let ocupado = matches!(bx.fase, 1..=3);
    for i in 0..n {
        let r = rf(area.left, area.top + i as f32 * (rh + gap) - off, area.left + larg, area.top + i as f32 * (rh + gap) - off + rh);
        if r.bottom < area.top || r.top > area.bottom {
            continue;
        }
        let v = &u.visiveis[i];
        let inst = vz_instalada(&v.id);
        let usa = inst && v.id == em_uso;
        cartao(dc, br, r, 14.0, hover(HitId::VzLinha, i as i32));
        add_hit(HitId::VzLinha, r, i as i32);
        // tocar a amostra (a comunidade e as importadas não têm MP3: só depois de baixadas)
        let tc = vz_tocando(&v.id);
        let pc = pt(r.left + 25.0, (r.top + r.bottom) / 2.0);
        let tem_amostra = (inst && vz_frase(&v.familia, "x").is_some()) || (v.repo.is_empty() && !v.importada);
        let qp = hq(HitId::VzPlay, i as i32);
        br.SetColor(&tinta(&if tc != 0 { alfa(acc(), 0.9) } else if tem_amostra { col(1.0, 1.0, 1.0, 0.10 + 0.10 * qp.min(1.0)) } else { col(1.0, 1.0, 1.0, 0.04) }));
        dc.FillEllipse(&ell(pc, 15.0, 15.0), br);
        if !tem_amostra {
            sym(dc, br, "waveform", around(pc.x, pc.y, 13.0, 12.0), GRAY2);
        } else if tc == 1 {
            pensando_pontos(dc, br, pc.x, pc.y, 0.55);
        } else {
            sym(dc, br, if tc != 0 { "pause.fill" } else { "play.fill" }, around(pc.x + if tc != 0 { 0.0 } else { 1.0 }, pc.y, 11.0, 11.0), WHITE);
        }
        if tem_amostra {
            add_hit(HitId::VzPlay, rf(pc.x - 16.0, pc.y - 16.0, pc.x + 16.0, pc.y + 16.0), i as i32);
        }
        // o nome, a qualidade e a linha de baixo
        let nome = vz_nome(v);
        let nw = largura_texto(&nome, &tf_nome).min(200.0);
        text(dc, br, &nome, &tf_nome, rf(r.left + 50.0, r.top + 6.0, r.left + 50.0 + nw + 4.0, r.top + 24.0), WHITE);
        let ql = if v.qual.is_empty() && !v.repo.is_empty() { tr("Comunidade") } else { vz_qualidade(&v.qual) };
        let qw = largura_texto(&ql, &f.small) + 12.0;
        let qr = rf(r.left + 56.0 + nw, r.top + 7.0, r.left + 56.0 + nw + qw, r.top + 23.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.09)));
        dc.FillRoundedRectangle(&comum::rr(qr, 8.0, 8.0), br);
        text(dc, br, &ql, &f.small_c, qr, GRAY);
        let meu = bx.id == v.id;
        let linha2 = if meu && ocupado {
            let pct = if bx.total > 0 { (bx.feito as f64 * 100.0 / bx.total as f64).round() as u32 } else { 0 };
            match bx.fase {
                1 => format!("{} {pct}%", tr("Baixando o motor Piper…")),
                3 => tr("Conferindo os arquivos…"),
                _ if bx.total == 0 => format!("{} {}", tr("Baixando…"), vz_mb(bx.feito)),
                _ => format!("{} {pct}% · {} / {}", tr("Baixando…"), vz_mb(bx.feito), vz_mb(bx.total)),
            }
        } else {
            let mut t = if v.cod.is_empty() { tr("Idioma desconhecido") } else { vz_lingua(&v.cod, &v.nativo, &v.regiao) };
            if !v.repo.is_empty() {
                t += &format!(" · {} · {} {}", v.repo, v.baixados, tr("downloads"));
            }
            if v.onnx.1 > 0 {
                t += &format!(" · {}", vz_mb(v.onnx.1 + v.json.1));
            }
            if v.falantes > 1 {
                t += &format!(" · {} {}", v.falantes, tr("falantes"));
            }
            if usa {
                t += &format!(" · {}", tr("em uso"));
            }
            t
        };
        text(dc, br, &linha2, &f.small, rf(r.left + 50.0, r.top + 25.0, r.right - 130.0, r.top + 43.0), if usa { GREEN } else { GRAY });
        if meu && ocupado && bx.total > 0 {
            let b = rf(r.left + 50.0, r.bottom - 6.0, r.right - 130.0, r.bottom - 3.0);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.12)));
            dc.FillRoundedRectangle(&comum::rr(b, 1.5, 1.5), br);
            let k = mola_k(K_VOZES + 7, (bx.feito as f32 / bx.total as f32).clamp(0.0, 1.0), 0.3, 0.9, 0.002, None).clamp(0.0, 1.0);
            br.SetColor(&tinta(&acc()));
            dc.FillRoundedRectangle(&comum::rr(rf(b.left, b.top, b.left + (b.right - b.left) * k, b.bottom), 1.5, 1.5), br);
        }
        // o botão da direita: Baixar / Cancelar / Usar / Em uso (+ a lixeira)
        let (rot, cor, ativo) = if meu && ocupado {
            (tr("Cancelar"), col(1.0, 1.0, 1.0, 0.12), true)
        } else if usa {
            (tr("Em uso"), alfa(GREEN, 0.22), false)
        } else if inst {
            (tr("Usar"), alfa(acc(), 0.85), true)
        } else if meu && bx.fase == 4 {
            (tr("Tentar de novo"), col(1.0, 1.0, 1.0, 0.12), true)
        } else {
            (if v.onnx.1 > 0 { format!("{} · {}", tr("Baixar"), vz_mb(v.onnx.1 + v.json.1)) } else { tr("Baixar") }, col(1.0, 1.0, 1.0, if ocupado { 0.05 } else { 0.12 }), !ocupado)
        };
        let aw = largura_texto(&rot, &f.small) + 24.0;
        let lixo = inst && !usa && !v.importada;
        let dir = r.right - 10.0 - if lixo { 30.0 } else { 0.0 };
        let ar = rf(dir - aw, r.top + 13.0, dir, r.bottom - 13.0);
        let qa = if ativo { hq(HitId::VzAcao, i as i32) } else { 0.0 };
        br.SetColor(&tinta(&clarear(cor, 0.12 * qa.min(1.0))));
        dc.FillRoundedRectangle(&comum::rr(ar, 12.0, 12.0), br);
        text(dc, br, &rot, &f.small_c, ar, if ativo || usa { WHITE } else { GRAY2 });
        if ativo {
            add_hit(HitId::VzAcao, ar, i as i32);
        }
        if lixo {
            let lr = rf(r.right - 36.0, r.top + 12.0, r.right - 10.0, r.bottom - 12.0);
            let ql = hq(HitId::VzApaga, i as i32);
            sym(dc, br, "trash", around((lr.left + lr.right) / 2.0, (lr.top + lr.bottom) / 2.0, 12.0, 13.0), if ql > 0.5 { col(1.0, 0.5, 0.45, 1.0) } else { GRAY });
            add_hit(HitId::VzApaga, lr, i as i32);
        }
    }
    dc.PopAxisAlignedClip();
    // a barra de rolagem de verdade (02/12/2026: "inclua uma barra pra rolarmos"): larga, arrastável, clicar na trilha
    // pula para lá; e as setas de página embaixo dela
    u.vista = vista;
    if u.max > 0.5 {
        let trilha = rf(area.right - 7.0, area.top + 2.0, area.right, area.bottom - 2.0);
        let altura = trilha.bottom - trilha.top;
        let th = (altura * vista / (vista + u.max)).max(24.0).min(altura);
        let ty = trilha.top + (altura - th) * (off / u.max).clamp(0.0, 1.0);
        let qb = hq(HitId::VzBarra, 0).max(if s().press_hit == HitId::VzBarra { 1.0 } else { 0.0 });
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.06 + 0.05 * qb.min(1.0))));
        dc.FillRoundedRectangle(&comum::rr(trilha, 3.5, 3.5), br);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.35 + 0.3 * qb.min(1.0))));
        dc.FillRoundedRectangle(&comum::rr(rf(trilha.left + 1.0, ty, trilha.right - 1.0, ty + th), 2.5, 2.5), br);
        u.barra = xf_rect(trilha);
        u.barra_k = th / altura;
        add_hit(HitId::VzBarra, rf(trilha.left - 6.0, trilha.top, trilha.right + 2.0, trilha.bottom), 0);
    }
    let pe = rf(ca.left, ca.bottom - 24.0, ca.right, ca.bottom);
    if n > 0 {
        // em que parte da lista: "21–26 de 190"
        let primeira = (off / (rh + gap)).floor().max(0.0) as usize + 1;
        let ultima = (((off + vista) / (rh + gap)).floor() as usize).min(n).max(primeira.min(n));
        let t = format!("{}–{ultima} {} {n}", primeira.min(n), tr("de"));
        text(dc, br, &t, &f.small, rf(pe.left + 4.0, pe.top, pe.right - 80.0, pe.bottom), GRAY);
    }
    if u.max > 0.5 {
        // as setas de página
        for (k, simb) in ["chevron.compact.up", "chevron.down"].iter().enumerate() {
            let b = rf(pe.right - 50.0 + k as f32 * 26.0, pe.top + 1.0, pe.right - 28.0 + k as f32 * 26.0, pe.bottom - 1.0);
            let qp = hq(HitId::VzPagina, k as i32);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.08 + 0.10 * qp.min(1.0))));
            dc.FillEllipse(&ell(pt((b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0), 9.5, 9.5), br);
            sym(dc, br, simb, around((b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0, 9.0, 6.0), WHITE);
            add_hit(HitId::VzPagina, b, k as i32);
        }
    }
    // a grade dos idiomas, por cima da lista
    if u.menu {
        let mut ls: Vec<(String, String, usize)> = Vec::new();
        for v in &lista {
            match ls.iter_mut().find(|x| x.0 == v.cod) {
                Some(x) => x.2 += 1,
                None if !v.cod.is_empty() => ls.push((v.cod.clone(), vz_lingua(&v.cod, &v.nativo, &v.regiao), 1)),
                None => {}
            }
        }
        ls.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        ls.insert(0, (String::new(), tr("Todos os idiomas"), lista.len()));
        let e = surge(K_VOZES ^ 0x77);
        let caixa = rf(ca.left, lr.bottom + 6.0, ca.right, ca.bottom);
        let mut old = Default::default();
        dc.GetTransform(&mut old);
        let k = 0.94 + 0.06 * e;
        dc.SetTransform(&mat::mul(&mat::scale(k, k, caixa.left, caixa.top), &old));
        br.SetColor(&tinta(&col(0.10, 0.10, 0.13, 1.0)));
        dc.FillRoundedRectangle(&comum::rr(caixa, 14.0, 14.0), br);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.12)));
        dc.DrawRoundedRectangle(&comum::rr(caixa, 14.0, 14.0), br, 0.8, None);
        let cols = 5usize;
        let linhas = ls.len().div_ceil(cols).max(1);
        let ch = ((caixa.bottom - caixa.top - 12.0) / linhas as f32).min(24.0);
        let cw = (caixa.right - caixa.left - 12.0) / cols as f32;
        let tf = fonte_n(if ch < 19.0 { 10.5 } else { 11.5 }, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
        for (j, (cod, nome, qtd)) in ls.iter().enumerate() {
            let (c, l) = (j / linhas, j % linhas);
            let r = rf(caixa.left + 6.0 + c as f32 * cw, caixa.top + 6.0 + l as f32 * ch, caixa.left + 6.0 + (c + 1) as f32 * cw - 2.0, caixa.top + 6.0 + (l + 1) as f32 * ch);
            let q = hq(HitId::VzLinguaItem, j as i32);
            let on = *cod == u.lingua;
            if on || q > 0.01 {
                br.SetColor(&tinta(&if on { alfa(acc(), 0.5) } else { alfa(acc(), 0.3 * q.min(1.0)) }));
                dc.FillRoundedRectangle(&comum::rr(r, 6.0, 6.0), br);
            }
            text(dc, br, &format!("{nome}  {qtd}"), &tf, rf(r.left + 7.0, r.top, r.right - 3.0, r.bottom), if on { WHITE } else { col(1.0, 1.0, 1.0, 0.85) });
            add_hit(HitId::VzLinguaItem, r, j as i32);
        }
        dc.SetTransform(&old);
        VZ_LINGUAS.get().clone_from(&ls.into_iter().map(|x| x.0).collect());
    }
    if vz_ocupado() {
        start_frames();
    }
}
static VZ_LINGUAS: Global<Vec<String>> = Global::new(Vec::new());
fn st_foto() -> bool {
    s().foto.is_some()
}
/// na foto: um catálogo pequeno de exemplo (sem internet), com uma voz baixando
fn vz_catalogo_foto() {
    let mut g = VZ_CAT.lock().unwrap();
    if g.is_some() {
        return;
    }
    let ex = |id: &str, nome: &str, q: &str, mb: u64, fal: u32| VozPiper { id: id.into(), nome: nome.into(), cod: "pt_BR".into(), familia: "pt".into(), nativo: "Português".into(), regiao: "BR".into(), qual: q.into(), falantes: fal, onnx: (String::new(), mb * 1_000_000, String::new()), json: (String::new(), 6000, String::new()), importada: false, ..Default::default() };
    *g = Some(Ok(vec![ex("pt_BR-cadu-medium", "cadu", "medium", 63, 1), ex("pt_BR-edresson-low", "edresson", "low", 63, 1), ex("pt_BR-faber-medium", "faber", "medium", 63, 1), ex("pt_BR-jeff-medium", "jeff", "medium", 63, 1), ex("pt_BR-miro-high", "miro", "high", 114, 1), ex("pt_BR-dii-high", "dii", "high", 114, 1), ex("pt_BR-lucas-low", "lucas", "low", 28, 1), ex("pt_BR-ana-medium", "ana", "medium", 63, 1), ex("pt_BR-bia-x_low", "bia", "x_low", 20, 1), ex("pt_BR-coro-medium", "coro", "medium", 77, 12)]));
    *VZ_BX.lock().unwrap() = Some(VzBaixa { id: "pt_BR-jeff-medium".into(), fase: 2, feito: 41_000_000, total: 63_227_000, erro: String::new() });
}
/// arrastou/clicou na barra de rolagem (p na janela)
fn vz_barra_ponto(p: Ponto) {
    let u = vz_ui();
    let (t, k) = (u.barra, u.barra_k.clamp(0.05, 1.0));
    let alt = (t.bottom - t.top).max(1.0);
    let f = (((p.y - t.top) / alt - k / 2.0) / (1.0 - k).max(0.01)).clamp(0.0, 1.0);
    u.alvo = f * u.max;
}
/// as setas: uma tela da lista para cima (0) ou para baixo (1)
fn vz_pagina(k: i32) {
    let u = vz_ui();
    let passo = (u.vista - 56.0).max(56.0);
    u.alvo = (u.alvo + if k == 0 { -passo } else { passo }).clamp(0.0, u.max);
    start_frames();
}
fn vz_rolar(d: f32) -> bool {
    let u = vz_ui();
    if u.menu {
        return true;
    }
    u.alvo = (u.alvo - d * 56.0).clamp(0.0, u.max);
    true
}
fn vz_clique(id: HitId, arg: i32) {
    let u = vz_ui();
    let i = arg.max(0) as usize;
    if s().foto.is_some() {
        return;
    }
    match id {
        HitId::VzLingua => u.menu = !u.menu,
        HitId::VzLinguaItem => {
            if let Some(c) = VZ_LINGUAS.get().get(i).cloned() {
                u.lingua = c.clone();
                if u.fonte == 2 {
                    u.fonte = 0;
                }
                u.alvo = 0.0;
                shell::set_setting("ilha_vozes_lingua", &c);
            }
            u.menu = false;
        }
        HitId::VzSo => {
            u.fonte = (arg.clamp(0, 3)) as u8;
            u.alvo = 0.0;
            u.menu = false;
        }
        HitId::VzImporta => vz_importa(),
        HitId::VzBusca => {
            if !u.buscando {
                vz_busca_comeca();
            }
        }
        HitId::VzLimpa => {
            if u.buscando {
                ia().escrito.clear();
                px().cur = 0;
            }
            u.busca.clear();
            *VZ_BUSCA.lock().unwrap() = None;
            u.fonte = 0;
        }
        HitId::VzPlay => {
            if let Some(v) = u.visiveis.get(i).cloned() {
                vz_amostra(&v);
            }
        }
        HitId::VzApaga => {
            if let Some(v) = u.visiveis.get(i).cloned() {
                if vz_tocando(&v.id) != 0 {
                    vz_para_amostra();
                }
                vz_remove(&v.id);
            }
        }
        HitId::VzAcao => {
            let Some(v) = u.visiveis.get(i).cloned() else { return };
            let bx = vz_bx();
            if bx.id == v.id && matches!(bx.fase, 1..=3) {
                VZ_CANCELA.store(true, std::sync::atomic::Ordering::SeqCst);
            } else if vz_instalada(&v.id) {
                // usar: confere a configuração antes de trocar (a anterior fica valendo se esta não abrir)
                let conf = std::fs::read_to_string(vz_pasta().join("vozes").join(format!("{}.onnx.json", v.id))).unwrap_or_default();
                if !conf.contains("\"sample_rate\"") || !vz_motor_ok() {
                    vz_bx_poe(|b| *b = VzBaixa { id: v.id.clone(), fase: 4, erro: tr("Esta voz não abriu; a anterior continua"), ..Default::default() });
                } else {
                    shell::set_setting("ilha_ia_motor", "piper");
                    shell::set_setting("ilha_ia_voz_piper", &v.id);
                    let a = ia();
                    a.motor = "piper".into();
                    a.voz_nome = v.id.clone();
                    log!("vozes: em uso agora {}", v.id);
                }
            } else {
                vz_baixa(v);
            }
        }
        HitId::VzLinha => u.menu = false,
        _ => {}
    }
    start_frames();
}
/// fecha a grade dos idiomas (clique em outro lugar)
fn vz_fecha_menu() {
    if let Some(u) = VZ_UI.get().as_mut() {
        u.menu = false;
    }
}
