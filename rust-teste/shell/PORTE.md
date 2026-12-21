# Porte do Shell (src/shell → rust-teste/shell)

Um módulo Rust por arquivo C++ (mesmo nome). Todos os módulos do src/shell estão portados (o `pendente.rs`, que guardava
a interface dos que faltavam, saiu em 26/11/2026). Exceções: o modo nativo (Shell dentro do explorer.exe) e o que só roda
nele (`barras.rs` fica só com a interface, sem efeito, como o C++ fora do nativo).

| C++ | linhas | Rust | estado |
|---|---:|---|---|
| anim.cpp | 131 | anim.rs | portado |
| ui.cpp | 1029 | ui.rs | portado (+ modo foto) |
| liquid.cpp | 37 | liquid.rs | portado |
| backdrop.cpp | 1925 | backdrop.rs | portado, menos o vidro real (refração pela captura de tela) |
| leve.cpp | 75 | leve.rs | portado |
| sentinela.cpp | 124 | sentinela.rs | portado |
| ajudante.cpp | 66 | ajudante.rs | portado |
| main.cpp (shell::*) | | shell.rs | ajustes, log, abrir, na_interface |
| (comum) vidro.h, squircle.h | | vidro.rs | portado |
| (comum) jogos.h | 148 | jogos.rs | portado |
| menubar.cpp | 2027 | menubar.rs | portado |
| tray.cpp | 237 | tray.rs | portado (sem o modo nativo) |
| apps.cpp | 1315 | apps.rs | portado |
| dock.cpp | 2139 | dock.rs | portado |
| central.cpp | 2347 | central.rs | portado (Sequoia, Tahoe com módulos expandidos e Editar Controles, Leopard) |
| spotlight.cpp | 3116 | spotlight.rs | portado (busca de arquivos por nome nas pastas do usuário até o índice ser portado; menu do shell do Windows no botão direito não) |
| launchpad.cpp | 1117 | launchpad.rs | portado (Sequoia/Leopard quadro a quadro, sem o caminho pelo compositor; menu do shell do Windows não) |
| ilha.cpp | 2328 | ilha.rs | portado (notch/ilha/aviso nos 4 temas, mídia, microfone/câmera, downloads, Transferência com DPAPI, Estante, Sistema, tela cheia) |
| mesa.cpp | 2281 | mesa.rs | portado (ícones, Pilhas, posição livre/grade, arrastar/soltar, renomear, papel de parede animado, Explorador no fundo/0/1, vigia com pulso, apps de inicialização; menu do shell do Windows no ícone não: menu próprio) |
| seletor.cpp | 336 | seletor.rs | portado |
| alertas (confirmações e caixas de mensagem no alerta do Mac, 4 desenhos), menus (menus #32768 dos programas no visual do Mac, vidro dos menus de contexto), progresso (janela de cópia do Finder pela UI Automation), siri (pergunta aos serviços de IA, painel com o brilho, campo e ditado), genio (gênio pelo compositor e quadro a quadro; só roda de verdade), dialogs (Abrir/Salvar trocado pelo Finder por fora; sem o modo nativo), palco (Organizador Visual, motor do stage-manager-for-windows; só roda de verdade), pilhas (Leque, Grade, Lista, Aplicativos do Leopard), indice (índice de arquivos do Spotlight, mesmo indice.db do C++; --teste-indice=), dashboard (Dashboard do Leopard), janelas (gancho da barra de título pela carregadora fixa, regras de jogo), atalhos (listas de atalhos, recentes e mídia do menu do Dock), tempo (Time Machine do Leopard), espacos (Spaces do Leopard), sombras, memoria (pressão, Soneca de Apps), voz (ditado), som (menu Som, volume por app, aviso de volume), sobre, revelar (sem as fotos do compositor), abrir, mesas, pastas, notarapida, boot, brilho, instalados, cantos, jogo, migrar, limites, atualizacao, encaixe, ponteiro, missioncontrol, widgets, fotojanela (foto.cpp + fotogpu.cpp: PrintWindow e Windows.Graphics.Capture), bloqueio (tela do Mac guardada como no C++; ativo: política do Win+L, vigia e bloqueio do Windows) | ~1500 | mesmo nome .rs | portados |
| (comum) composicao.h | | composicao.rs | portado |
| main.cpp | 1609 | principal.rs + main.rs | portado (gancho do teclado, barra do Windows escondida, área de trabalho, ShellMensagens, tela cheia, saída/queda); modo nativo não. **Nunca testado rodando de verdade** (só o modo foto) |
| quicklook.cpp + comum/dica.h | 1572 | quicklook.rs + dica.rs | portado (texto com rolagem, fotos com zoom e girar, PDF, SVG, vídeo/música no MFPlay com a barra do QuickTime, Office pelo preview handler, Golden Gate/Leopard) |
| barras.cpp | 1289 | barras.rs | só a interface: roda apenas no modo nativo, que não foi portado |

## Teste

Nunca rodar o Shell de verdade no PC. Só o modo foto, que desenha a tela num PNG sem criar janela, sem ganchos, sem
esconder a barra do Windows e sem gravar nada (ajustes.txt, dock.txt, log, registro):

```
NovaShell --foto=<png> [--tema=sequoia|tahoe|golden|leopard] [--escuro|--claro] [--tamanho=LxA] [--escala=N]
           [--mouse=<n do app no Dock>] [--mesa] [--painel=central[:wifi|bluetooth|foco|tela|som|editar] | notificacoes | banner
            | spotlight[:apps|arquivos|acoes|circulos|<texto>] | seletor | nota | sobre | som[:aviso] | espacos | tempo | dashboard[:barra] | pilhas[:grade|apps] | siri[:campo] | progresso | menu | alerta[:tres] | bloqueio[:senha|erro] | missioncontrol[:aberta] | quicklook:<arquivo> | widgets[:todos] | boot[:0..1] | launchpad[:tremendo|<texto>]
            | ilha[:notch|ilha|aviso[:parada|musica|aberta|timer|volume|aviso|ola|sistema]]]
```
