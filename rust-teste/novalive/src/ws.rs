//! Um cliente WebSocket pequeno por cima do WinHTTP (nada de dependencia nova): abre o wss, manda texto
//! e le mensagens com limite de tempo, para o laco do modo em tempo real nunca ficar preso.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use comum::windows::core::PCWSTR;
use comum::windows::Win32::Networking::WinHttp::*;

pub struct Ws {
    sock: *mut c_void,
}

// o ponteiro do WinHTTP e usado por uma thread so (a da sessao)
unsafe impl Send for Ws {}

fn sz(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Ws {
    /// abre o WebSocket: `url` e wss://host/caminho?consulta
    pub fn conectar(url: &str, cabecalhos: &str) -> Result<Self, String> {
        let (host, caminho) = divide(url)?;
        unsafe {
            let sessao = WinHttpOpen(
                PCWSTR(sz("Nova-Live").as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
            if sessao.is_null() {
                return Err("WinHttpOpen failed".into());
            }
            let _ = WinHttpSetTimeouts(sessao, 15000, 15000, 20000, 20000);
            let host_w = sz(&host);
            let conexao = WinHttpConnect(sessao, PCWSTR(host_w.as_ptr()), 443, 0);
            if conexao.is_null() {
                let _ = WinHttpCloseHandle(sessao);
                return Err(format!("could not reach {host}"));
            }
            let caminho_w = sz(&caminho);
            let pedido = WinHttpOpenRequest(
                conexao,
                PCWSTR(sz("GET").as_ptr()),
                PCWSTR(caminho_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            );
            if pedido.is_null() {
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                return Err("WinHttpOpenRequest failed".into());
            }
            if WinHttpSetOption(Some(pedido as *const c_void), WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, None).is_err() {
                let _ = WinHttpCloseHandle(pedido);
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                return Err("this Windows cannot upgrade to a WebSocket".into());
            }
            let cab = if cabecalhos.trim().is_empty() { String::new() } else { format!("{}\r\n", cabecalhos.trim_end()) };
            let cab_w: Vec<u16> = if cab.is_empty() { Vec::new() } else { cab.encode_utf16().collect() };
            let hdr: Option<&[u16]> = if cab_w.is_empty() { None } else { Some(&cab_w) };
            if let Err(e) = WinHttpSendRequest(pedido, hdr, None, 0, 0, 0) {
                let _ = WinHttpCloseHandle(pedido);
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                return Err(format!("send request failed: {e}"));
            }
            if let Err(e) = WinHttpReceiveResponse(pedido, std::ptr::null_mut()) {
                let _ = WinHttpCloseHandle(pedido);
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                return Err(format!("the server refused the connection: {e}"));
            }
            let mut status = 0u32;
            let mut sz = 4u32;
            let _ = WinHttpQueryHeaders(pedido, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut _ as *mut c_void), &mut sz, std::ptr::null_mut());
            let sock = WinHttpWebSocketCompleteUpgrade(pedido, 0);
            let _ = WinHttpCloseHandle(pedido);
            let _ = WinHttpCloseHandle(conexao);
            let _ = WinHttpCloseHandle(sessao);
            if sock.is_null() {
                return Err(format!("the WebSocket upgrade was refused (HTTP {status}; check endpoint and API key)"));
            }
            // 118 = WINHTTP_OPTION_WEB_SOCKET_RECEIVE_TIMEOUT: sem isso o receber trava para sempre
            let ms: u32 = 60;
            let _ = WinHttpSetOption(Some(sock as *const c_void), 118, Some(&ms.to_le_bytes()));
            Ok(Ws { sock })
        }
    }

    pub fn enviar_texto(&self, texto: &str) -> Result<(), String> {
        let bytes = texto.as_bytes();
        let r = unsafe {
            WinHttpWebSocketSend(self.sock, WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE, Some(bytes))
        };
        if r != 0 {
            return Err(format!("WebSocket send failed ({r})"));
        }
        Ok(())
    }

    /// le uma mensagem inteira ate `limite`; devolve Err("timeout") quando nao chegou nada
    pub fn receber_com_limite(&self, limite: Duration) -> Result<(Vec<u8>, bool), String> {
        let fim = Instant::now() + limite;
        let mut total: Vec<u8> = Vec::new();
        let mut binario = false;
        loop {
            if Instant::now() > fim {
                return Err("timeout".into());
            }
            let mut buf = vec![0u8; 64 * 1024];
            let mut lido: u32 = 0;
            let mut tipo = WINHTTP_WEB_SOCKET_BUFFER_TYPE(0);
            let r = unsafe {
                WinHttpWebSocketReceive(
                    self.sock,
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len() as u32,
                    &mut lido,
                    &mut tipo,
                )
            };
            if r != 0 {
                // 12002 = ERROR_WINHTTP_TIMEOUT; qualquer outro erro encerra
                if r == 12002 {
                    return Err("timeout".into());
                }
                return Err(format!("WebSocket receive failed ({r})"));
            }
            buf.truncate(lido as usize);
            if tipo == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE {
                total.extend_from_slice(&buf);
                return Ok((total, false));
            }
            if tipo == WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE {
                total.extend_from_slice(&buf);
                continue;
            }
            if tipo == WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE {
                total.extend_from_slice(&buf);
                return Ok((total, true));
            }
            if tipo == WINHTTP_WEB_SOCKET_BINARY_FRAGMENT_BUFFER_TYPE {
                total.extend_from_slice(&buf);
                binario = true;
                continue;
            }
            if tipo == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
                return Err("the server closed the session".into());
            }
            let _ = binario;
            return Ok((total, binario));
        }
    }

    pub fn fechar(&self) -> Result<(), String> {
        unsafe {
            let _ = WinHttpWebSocketClose(self.sock, 1000u16, None, 0);
            let _ = WinHttpCloseHandle(self.sock);
        }
        Ok(())
    }
}

fn divide(url: &str) -> Result<(String, String), String> {
    let resto = url.strip_prefix("wss://").ok_or("only wss:// is supported")?;
    match resto.find('/') {
        Some(i) => Ok((resto[..i].to_string(), resto[i..].to_string())),
        None => Err("the address has no path".into()),
    }
}

#[cfg(test)]
mod testes {
    use super::divide;

    #[test]
    fn divide_endereco() {
        let (h, c) = divide("wss://exemplo.com/a/b?x=1").unwrap();
        assert_eq!(h, "exemplo.com");
        assert_eq!(c, "/a/b?x=1");
        assert!(divide("https://exemplo.com/x").is_err());
    }
}
