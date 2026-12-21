<div align="center">

<img src="docs/logo-256.png" alt="Logo do Nova" width="128" height="128">

# Nova

**Um ambiente de trabalho no estilo macOS sobre o Windows 11, em Rust nativo.**

![Windows 11](https://img.shields.io/badge/Windows-11-0078D4?style=flat&logo=windows11&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-native-B7410E?style=flat&logo=rust&logoColor=white)
[![Latest release](https://img.shields.io/github/v/release/ZiChen-hub/Nova?style=flat&label=release)](https://github.com/ZiChen-hub/Nova/releases/latest)

[![Download Nova](https://img.shields.io/badge/DOWNLOAD-Nova_for_Windows_11-0A84FF?style=for-the-badge&logo=windows11&logoColor=white)](https://github.com/ZiChen-hub/Nova/releases/latest)

</div>

## O que é

O Nova é uma modificação pessoal, para uso não comercial, baseada no código do WacOS. Ele substitui a interface do Windows 11 por elementos no estilo do macOS: barra de menus, Dock, Finder, Spotlight, Central de Controle, Central de Notificações, Mission Control, Launchpad, Dynamic Island, barras de título das janelas e um conjunto de aplicativos integrados. Roda sobre o Windows: seus programas, jogos e drivers continuam funcionando.

- **Temas:** macOS 27 Golden Gate, macOS Tahoe (Liquid Glass), macOS Sequoia, Mac OS X Leopard e System 1.
- **Rust nativo:** Win32 + Direct2D + DirectComposition, sem Electron e sem WebView; cerca de 1% de um núcleo em repouso.
- **Aplicativos:** Finder, Ajustes do Sistema, Notas, Calendário, Música, Fotos, Pré-Visualização, Terminal, Clima, Mapas, Safari, Calculadora, Relógio, Lembretes, TextEdit, Monitor de Atividade, Time Machine e mais.
- **Nesta modificação:** nome e ícones próprios do Nova; correção do IME chinês no modo completo; fonte de atualização deste repositório (`ZiChen-hub/Nova`); versões `vX.Y` e atualização automática silenciosa.

## Instalação

1. Baixe o `Nova-vX.Y.zip` mais recente em [Releases](https://github.com/ZiChen-hub/Nova/releases/latest) e extraia.
2. Execute `NovaSetup.exe` (ou `instalar.cmd`) e escolha o modo de instalação.
3. Escolha o tema em **Ajustes do Sistema > Aparência > Tema**.

Instala em `%LOCALAPPDATA%\Programs\Nova`; os ajustes ficam em `%APPDATA%\Shell\ajustes.txt`. A instalação é só para o seu usuário, sem administrador. Sair: `Ctrl+Alt+Shift+F12`; saída de emergência (devolve o Explorer): `Ctrl+Alt+Shift+F11`. Para desinstalar, abra o `NovaSetup.exe` de novo ou use **Configurações > Aplicativos > Aplicativos instalados > Nova**.

## Atualização automática

- O Nova verifica 90 segundos após abrir e a cada 6 horas `api.github.com/repos/ZiChen-hub/Nova/releases/latest`.
- Se houver versão nova, baixa o asset `Nova-vX.Y.zip`, confere o SHA-256 do asset da release e executa `instalar.ps1 -Atualizar -Silencioso` do pacote: troca programas, ícones, sons e ferramentas mantendo os seus ajustes.
- Em `%APPDATA%\Shell\ajustes.txt`: `avisar_atualizacao=1` avisa das novidades e `atualizacao_automatica=1` instala sozinho em silêncio.
- Se a verificação falhar (sem SHA-256, `bin\versao.txt` do pacote diferente do tag, sem `instalar.ps1` etc.), nada é instalado.
- Verificação manual: **Ajustes do Sistema > Geral > Atualização de Software** ou `powershell -ExecutionPolicy Bypass -File tools\atualizar-github.ps1 -Verificar`.

## Regra de versão

Começa em `v1.0`, no formato `vMAJOR.MINOR`. Em cada alteração que corrige N bugs:

- N < 5: versão `+0.1 × N` (ex.: v1.0 com 2 correções → v1.2)
- N ≥ 5: versão `+0.2 × N` (ex.: v1.0 com 5 correções → v2.0)

Cada release mantém três pontos iguais: tag `vX.Y`, asset `Nova-vX.Y.zip` e a primeira linha de `bin\versao.txt` dentro do pacote.

## Estrutura do código

- `rust-teste/` — workspace Rust: `shell/` (NovaShell), `comum/` (biblioteca comum e idiomas), `apps/` (Finder, Ajustes, Safari e outros), `janelas/` (DLL das barras de título), `gancho/`, `dialogo/`, `barra/`, `recursos/`, `ferramentas/`
- `instalador/` — scripts de instalação, atualização e desinstalação
- `tools/` — scripts de compilação, empacotamento, recursos e atualização (`recursos.ps1`, `atualizar-github.ps1` etc.)
- `icones/` — ícones; `docs/logo.png` e `docs/logo-256.png` — logo do Nova

## Licença e avisos

O Nova é uma modificação pessoal e não comercial baseada no WacOS. O projeto original usa uma licença source-available (não é código aberto), com direitos autorais de © 2026 renzyxx; veja [LICENSE](LICENSE) (o texto original foi mantido, com uma nota do Nova). Não redistribua, espelhe, reempacote nem use comercialmente. Componentes e materiais de terceiros estão em [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Apple, macOS, Finder e os nomes e ícones relacionados pertencem à Apple Inc.; este projeto não é afiliado à Apple. Ícones, fontes e sons incluídos são para uso pessoal apenas.
