//! Formatos no estilo printf. Os textos traduzidos (idioma_*.inc) trazem %d, %ls, %llu, %.1f... na mesma ordem
//! do português, então o Rust precisa aplicar o formato em tempo de execução, como o swprintf.

#[derive(Debug, Clone)]
pub enum Arg {
    I(i64),
    U(u64),
    F(f64),
    S(String),
}

macro_rules! de_int {
    ($($t:ty),*) => { $(impl From<$t> for Arg { fn from(v: $t) -> Self { Arg::I(v as i64) } })* };
}
de_int!(i8, i16, i32, i64, isize, u8, u16, u32);
impl From<u64> for Arg {
    fn from(v: u64) -> Self {
        Arg::U(v)
    }
}
impl From<usize> for Arg {
    fn from(v: usize) -> Self {
        Arg::U(v as u64)
    }
}
impl From<f32> for Arg {
    fn from(v: f32) -> Self {
        Arg::F(v as f64)
    }
}
impl From<f64> for Arg {
    fn from(v: f64) -> Self {
        Arg::F(v)
    }
}
impl From<&str> for Arg {
    fn from(v: &str) -> Self {
        Arg::S(v.to_string())
    }
}
impl From<String> for Arg {
    fn from(v: String) -> Self {
        Arg::S(v)
    }
}
impl From<&String> for Arg {
    fn from(v: &String) -> Self {
        Arg::S(v.clone())
    }
}
impl From<char> for Arg {
    fn from(v: char) -> Self {
        Arg::S(v.to_string())
    }
}

fn num_i(a: &Arg) -> i64 {
    match a {
        Arg::I(v) => *v,
        Arg::U(v) => *v as i64,
        Arg::F(v) => *v as i64,
        Arg::S(s) => s.parse().unwrap_or(0),
    }
}
fn num_f(a: &Arg) -> f64 {
    match a {
        Arg::I(v) => *v as f64,
        Arg::U(v) => *v as f64,
        Arg::F(v) => *v,
        Arg::S(s) => s.parse().unwrap_or(0.0),
    }
}

pub fn format(f: &str, args: &[Arg]) -> String {
    let c: Vec<char> = f.chars().collect();
    let mut out = String::with_capacity(f.len() + 16);
    let mut i = 0;
    let mut n = 0;
    while i < c.len() {
        if c[i] != '%' {
            out.push(c[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i >= c.len() {
            break;
        }
        if c[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }
        // flags
        let (mut esq, mut zero, mut mais) = (false, false, false);
        while i < c.len() && matches!(c[i], '-' | '0' | '+' | ' ' | '#') {
            match c[i] {
                '-' => esq = true,
                '0' => zero = true,
                '+' => mais = true,
                _ => {}
            }
            i += 1;
        }
        let mut larg = 0usize;
        while i < c.len() && c[i].is_ascii_digit() {
            larg = larg * 10 + c[i].to_digit(10).unwrap() as usize;
            i += 1;
        }
        let mut prec: Option<usize> = None;
        if i < c.len() && c[i] == '.' {
            i += 1;
            let mut p = 0;
            while i < c.len() && c[i].is_ascii_digit() {
                p = p * 10 + c[i].to_digit(10).unwrap() as usize;
                i += 1;
            }
            prec = Some(p);
        }
        while i < c.len() && matches!(c[i], 'l' | 'h' | 'z' | 'I' | 'j' | 't' | 'L' | '6' | '4' | '3' | '2') {
            // l, ll, h, I64, z...
            if c[i] == 'I' || c[i].is_ascii_digit() {
                i += 1;
                continue;
            }
            i += 1;
        }
        if i >= c.len() {
            break;
        }
        let conv = c[i];
        i += 1;
        let a = args.get(n).cloned().unwrap_or(Arg::S(String::new()));
        n += 1;
        let mut s = match conv {
            'd' | 'i' => {
                let v = num_i(&a);
                if mais && v >= 0 { format!("+{v}") } else { v.to_string() }
            }
            'u' => match a {
                Arg::U(v) => v.to_string(),
                _ => (num_i(&a) as u64).to_string(),
            },
            'x' => format!("{:x}", num_i(&a)),
            'X' => format!("{:X}", num_i(&a)),
            'f' | 'F' => {
                let v = num_f(&a);
                let p = prec.unwrap_or(6);
                if mais && v >= 0.0 { format!("+{v:.p$}") } else { format!("{v:.p$}") }
            }
            'g' => format!("{}", num_f(&a)),
            'c' => match a {
                Arg::S(s) => s,
                _ => char::from_u32(num_i(&a) as u32).map(|c| c.to_string()).unwrap_or_default(),
            },
            's' | 'S' => {
                let s = match a {
                    Arg::S(s) => s,
                    Arg::I(v) => v.to_string(),
                    Arg::U(v) => v.to_string(),
                    Arg::F(v) => v.to_string(),
                };
                match prec {
                    Some(p) => s.chars().take(p).collect(),
                    None => s,
                }
            }
            _ => String::new(),
        };
        let len = s.chars().count();
        if len < larg {
            let pad = larg - len;
            if esq {
                s.push_str(&" ".repeat(pad));
            } else if zero && !matches!(conv, 's' | 'S' | 'c') {
                let (sinal, resto) = if s.starts_with('-') || s.starts_with('+') { s.split_at(1) } else { ("", s.as_str()) };
                s = format!("{sinal}{}{resto}", "0".repeat(pad));
            } else {
                s = format!("{}{s}", " ".repeat(pad));
            }
        }
        out.push_str(&s);
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn basicos() {
        assert_eq!(format("%d itens", &[Arg::I(3)]), "3 itens");
        assert_eq!(format("%02d:%02d", &[Arg::I(7), Arg::I(5)]), "07:05");
        assert_eq!(format("%ls  %ls  (%.0f GB %ls)", &["C:".into(), "Disco".into(), 12.7f64.into(), "livres".into()]), "C:  Disco  (13 GB livres)");
        assert_eq!(format("A cada %llu horas", &[Arg::U(3)]), "A cada 3 horas");
        assert_eq!(format("%.1f%%", &[Arg::F(12.345)]), "12.3%");
        assert_eq!(format("%-5s|", &["ab".into()]), "ab   |");
    }
}
