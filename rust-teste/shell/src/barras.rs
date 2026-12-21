//! barras.cpp: a barra de título do Mac nas janelas dos outros programas, POR FORA (faixas em camadas por cima da barra
//! do Windows, sem nada carregado nos outros programas). Só roda no modo nativo (o Shell dentro do explorer.exe:
//! `barras::Start` começa com `if (!shell::nativo) return;`), que não foi portado e está abandonado desde 12/11/2026.
//! Fora do modo nativo quem faz a barra é a NovaWindow.dll (src\janelas), que o Shell em Rust também usa (janelas.rs).
//! Aqui fica só a interface que o resto do Shell chama, com o mesmo efeito do C++ fora do nativo: nenhum.

/// nativo: começa a thread das faixas. Fora do nativo (sempre, no porte) não faz nada, como no C++.
pub fn start() {}
/// Shell saindo: as faixas somem (não há faixas fora do nativo)
pub fn stop() {}
