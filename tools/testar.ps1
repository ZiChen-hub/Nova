# Runs Nova's core unit/regression tests without launching the desktop UI.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File tools\testar.ps1
$ErrorActionPreference = 'Continue'
$root = Split-Path $PSScriptRoot -Parent
Set-Location (Join-Path $root 'rust-teste')
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$($env:USERPROFILE)=C:\Users\user", '-C', 'target-feature=+crt-static') -join [char]0x1F
$env:NOVA_EDICAO_UNICA = '1'
$env:CARGO_TARGET_DIR = 'target-unica'
$env:NOVA_RES = 'target\res'
$env:CARGO_TERM_COLOR = 'never'
$casos = @(
    @('-p', 'nova-comum', '--lib'),
    @('-p', 'nova-drive', '--lib'),
    @('-p', 'nova-live', '--lib'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'visao::testes'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'siri::teste_agente_api'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'voz::tests'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'anotacao::tests'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'cdp::testes'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'mcp::testes'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'registro_live::tests'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'ilha_live::tests'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'avaliacao::testes'),
    @('-p', 'nova-shell', '--bin', 'NovaShell', 'assistente::')
)
$falhas = 0
foreach ($c in $casos) {
    Write-Host ("== cargo test " + ($c -join ' ')) -ForegroundColor Cyan
    & cargo test @c --message-format=short 2>&1 | Select-String -Pattern 'test result|FAILED|panicked|error\[|error:'
    if ($LASTEXITCODE -ne 0) { $falhas++ }
}
if ($falhas -gt 0) {
    Write-Host "FALHARAM $falhas casos" -ForegroundColor Red
    exit 1
}
Write-Host 'Todos os testes passaram.' -ForegroundColor Green
