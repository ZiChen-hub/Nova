# Falso positivo do Microsoft Defender: Trojan:Win32/Malgent

Em 01/12/2026 às 21:55 o Defender marcou `bin\obj\mj\WacOSGancho-b09aaf8088056d1a.dll` como
`Trojan:Win32/Malgent` (Severe) e pôs em quarentena às 21:56 (`Get-MpThreatDetection`: ThreatID 2147794830,
CleaningActionID 2 = quarentena, ActionSuccess True, DidThreatExecute False). Era uma cópia da carregadora do gancho
(`WacOSGancho.dll`) que o Shell criava em tempo de execução com um hash no nome. O WacOS continuou funcionando: o Shell
usava outra cópia (`WacOSGancho-1d6113c2ef0cfb2e.dll`), que não foi tocada.

Correção (branch `claude/rust-port-teste-23da8b`): o Shell não copia mais a carregadora; usa `bin\WacOSGancho.dll` com
o nome fixo. As cópias da `WacOSWindow.dll` (necessárias para trocar de versão sem fechar os apps) saem de `bin\obj\mj`
com nome hexadecimal para `bin\janelas\WacOSWindow-AAAAMMDD-HHMMSS-mmm.dll`, e a pasta velha é limpa. A `DialogoMac.dll`
(64 e 32 bits) ganhou VERSIONINFO (empresa e produto WacOS), como as outras DLLs que entram nos programas.

## Enviar o falso positivo à Microsoft (você faz; não enviei)

1. Abra https://www.microsoft.com/wdsi/filesubmission e entre com sua conta Microsoft.
2. Escolha **Home customer** (ou **Software developer**, se quiser acompanhar como autor do WacOS; pede conta da
   Microsoft/Entra, mas dá prioridade maior).
3. Produto: **Microsoft Defender Antivirus (Windows 10/11)**.
4. Arquivo: compacte em .zip os arquivos instalados
   `%LOCALAPPDATA%\Programs\WacOS\bin\WacOSGancho.dll`, `WacOSGancho32.dll`, `WacOSWindow.dll` e `WacOSWindow32.dll`
   (o arquivo detectado já está na quarentena, mas é a mesma carregadora; não precisa restaurá-lo).
5. "What do you believe this file is?": **Incorrectly detected as malware/malicious**.
6. Detection name: `Trojan:Win32/Malgent`. Definition version: `1.463.558.0` (engine 4.18.26100.4).
7. Cole o texto abaixo em "Additional information" e envie.

### Texto para colar (em inglês)

```
These files are part of WacOS, an open-source macOS-style shell for Windows
(https://github.com/renzyxx/WacOS). WacOSGancho.dll is a tiny loader built from
src/janelas/gancho.cpp in that repository: the WacOS shell installs it with
SetWindowsHookEx(WH_GETMESSAGE) on the threads of the user's own app windows so
WacOSWindow.dll can draw a macOS-style title bar (traffic-light buttons). It only
reads a named shared memory section created by the shell (Local\WacOSGanchoMapa1)
to know which WacOSWindow.dll to load. It does not download anything, does not
contact the network, does not run commands and does not persist itself; it is
installed per user in %LOCALAPPDATA%\Programs\WacOS by the WacOS installer and is
removed by its uninstaller.

The detected file (bin\obj\mj\WacOSGancho-b09aaf8088056d1a.dll, Trojan:Win32/Malgent,
definitions 1.463.558.0) was a runtime copy of this loader. Newer builds no longer
copy it and load it from its fixed install path. All files carry VERSIONINFO
(CompanyName/ProductName "WacOS"). Please review and remove the detection.
```

Depois da análise (normalmente de algumas horas a alguns dias), a Microsoft responde no próprio site; se ela
reclassificar, atualize as definições (`Update-MpSignature`).

## Se o Defender apagar arquivos instalados

Não adicione exclusão sem pensar: o melhor é a Microsoft corrigir a definição. Se o WacOS parar de pôr a barra do Mac
nos apps, veja em Segurança do Windows > Proteção contra vírus e ameaças > Histórico de proteção, escolha o item do
WacOS e **Restaurar**; ou reinstale com o `WacOSSetup.exe`.
