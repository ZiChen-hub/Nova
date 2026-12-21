//! Porte de src\comum\temperatura.h: a unidade da temperatura (issues #247 e #264), ajustes.txt temperatura=auto|c|f.
//! Automático segue a região do Windows, como o Mac: sistema de medidas dos EUA (LOCALE_IMEASURE = 1) em Fahrenheit,
//! o resto em Celsius. A previsão continua vindo e ficando guardada em Celsius; só o número mostrado muda.

use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IMEASURE, LOCALE_RETURN_NUMBER};

pub fn fahrenheit(ajuste: &str) -> bool {
    match ajuste {
        "f" => true,
        "c" => false,
        _ => unsafe {
            // LOCALE_RETURN_NUMBER: o número vem nos 2 primeiros u16 do buffer
            let mut b = [0u16; 2];
            if GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_IMEASURE | LOCALE_RETURN_NUMBER, Some(&mut b)) == 0 {
                return false;
            }
            if (b[0] as u32 | (b[1] as u32) << 16) != 1 {
                return false;
            }
            // Issue #328: muita gente fora dos EUA usa o formato "Inglês (Estados Unidos)" no Windows, e o Automático
            // mostrava Fahrenheit na Eslováquia e no Vietnã. Com o local do Windows fora dos países que usam Fahrenheit,
            // fica em Celsius; sem local conhecido, segue o sistema de medidas como antes.
            let mut geo = [0u16; 8];
            let n = windows::Win32::Globalization::GetUserDefaultGeoName(&mut geo);
            if n > 1 {
                let g = String::from_utf16_lossy(&geo[..(n - 1) as usize]).to_uppercase();
                return ["US", "PR", "GU", "VI", "AS", "MP", "UM", "LR", "BS", "BZ", "KY", "PW", "FM", "MH"].contains(&g.as_str());
            }
            true
        },
    }
}

pub fn mostra(celsius: f32, f: bool) -> f32 {
    if f {
        celsius * 9.0 / 5.0 + 32.0
    } else {
        celsius
    }
}
