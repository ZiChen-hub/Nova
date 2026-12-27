//! Um cliente WebSocket pequeno por cima do WinHTTP (nada de dependencia nova): abre o wss, manda texto
//! e le mensagens com limite de tempo, para o laco do modo em tempo real nunca ficar preso.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::Duration;

use comum::windows::core::PCWSTR;
use comum::windows::Win32::Networking::WinHttp::*;

pub struct Ws {
    sock: *mut c_void,
    /// thread própria de recepção: WinHttpWebSocketReceive bloqueia sem prazo; ela manda cada mensagem inteira por aqui
    rx: Mutex<Receiver<Result<(Vec<u8>, bool), String>>>,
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
            if status != 0 && status != 101 {
                // lê o corpo do erro (ex.: "requested resource not granted", "invalid api key") para mostrar o motivo real
                let mut corpo: Vec<u8> = Vec::new();
                loop {
                    let mut disp = 0u32;
                    if WinHttpQueryDataAvailable(pedido, &mut disp).is_err() || disp == 0 || corpo.len() > 2048 {
                        break;
                    }
                    let mut b = vec![0u8; disp.min(2048) as usize];
                    let mut lido = 0u32;
                    if WinHttpReadData(pedido, b.as_mut_ptr() as *mut c_void, b.len() as u32, &mut lido).is_err() || lido == 0 {
                        break;
                    }
                    corpo.extend_from_slice(&b[..lido as usize]);
                }
                let _ = WinHttpCloseHandle(pedido);
                let _ = WinHttpCloseHandle(conexao);
                let _ = WinHttpCloseHandle(sessao);
                let detalhe = String::from_utf8_lossy(&corpo).trim().to_string();
                return Err(if detalhe.is_empty() {
                    format!("the WebSocket upgrade was refused (HTTP {status}; check endpoint and API key)")
                } else {
                    format!("HTTP {status}: {}", detalhe.chars().take(300).collect::<String>())
                });
            }
            let sock = WinHttpWebSocketCompleteUpgrade(pedido, 0);
            let _ = WinHttpCloseHandle(pedido);
            let _ = WinHttpCloseHandle(conexao);
            let _ = WinHttpCloseHandle(sessao);
            if sock.is_null() {
                return Err(format!("the WebSocket upgrade was refused (HTTP {status}; check endpoint and API key)"));
            }
            // leitura bloqueante em fio proprio: o laço da sessão nunca fica preso e continua mandando áudio/texto
            let (tx, rx) = channel::<Result<(Vec<u8>, bool), String>>();
            let p = sock as usize;
            std::thread::spawn(move || unsafe {
                let sock = p as *const c_void;
                let mut total: Vec<u8> = Vec::new();
                let mut binario = false;
                loop {
                    let mut buf = vec![0u8; 64 * 1024];
                    let mut lido: u32 = 0;
                    let mut tipo = WINHTTP_WEB_SOCKET_BUFFER_TYPE(0);
                    let r = WinHttpWebSocketReceive(sock, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut lido, &mut tipo);
                    if r != 0 {
                        let _ = tx.send(Err(format!("WebSocket receive failed ({r})")));
                        break;
                    }
                    buf.truncate(lido as usize);
                    if tipo == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE {
                        total.extend_from_slice(&buf);
                        if tx.send(Ok((std::mem::take(&mut total), false))).is_err() {
                            break;
                        }
                    } else if tipo == WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE {
                        total.extend_from_slice(&buf);
                    } else if tipo == WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE {
                        total.extend_from_slice(&buf);
                        if tx.send(Ok((std::mem::take(&mut total), true))).is_err() {
                            break;
                        }
                    } else if tipo == WINHTTP_WEB_SOCKET_BINARY_FRAGMENT_BUFFER_TYPE {
                        total.extend_from_slice(&buf);
                        binario = true;
                    } else if tipo == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
                        let _ = tx.send(Err("the server closed the session".into()));
                        break;
                    } else {
                        if tx.send(Ok((std::mem::take(&mut total), binario))).is_err() {
                            break;
                        }
                    }
                }
            });
            Ok(Ws { sock, rx: Mutex::new(rx) })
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
        let rx = self.rx.lock().map_err(|_| "receive channel poisoned".to_string())?;
        match rx.recv_timeout(limite) {
            Ok(r) => r,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err("timeout".into()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err("the server closed the session".into()),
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
