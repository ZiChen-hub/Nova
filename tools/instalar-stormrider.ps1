# Instala o Stormrider (motor de computer-use do Jarvis) numa venv propria do Nova:
#   %LOCALAPPDATA%\Nova\stormrider
# Requer Python 3.10+ no PATH (ou -Python caminho). Baixa o pacote stormrider-mcp do PyPI
# (tenta o espelho TUNA primeiro). O modelo de visao (Ollama) e opcional: UI Automation + OCR funcionam sem ele.
param([string]$Python = '')
$ErrorActionPreference = 'Stop'
$base = Join-Path $env:LOCALAPPDATA 'Nova\stormrider'

if (-not $Python) {
    foreach ($c in 'python', 'py') {
        $cmd = Get-Command $c -ErrorAction SilentlyContinue
        if ($cmd) { $Python = $cmd.Source; break }
    }
}
if (-not $Python) { throw 'Python 3.10+ nao encontrado. Instale o Python ou passe -Python <caminho do python.exe>.' }

$py = Join-Path $base 'Scripts\python.exe'
if (-not (Test-Path -LiteralPath $py)) {
    & $Python -m venv $base
    if ($LASTEXITCODE -ne 0) { throw 'falhou ao criar a venv do Stormrider' }
    $py = Join-Path $base 'Scripts\python.exe'
} else {
    & $py -m pip --version *> $null
    if ($LASTEXITCODE -ne 0) {
        & $Python -m venv --upgrade $base
        if ($LASTEXITCODE -ne 0) { throw 'venv do Stormrider sem pip' }
    }
}
& $py -m pip install --upgrade pip --disable-pip-version-check --quiet 2>$null
$ok = $false
& $py -m pip install 'stormrider-mcp==0.8.0' --disable-pip-version-check --progress-bar off -i https://pypi.tuna.tsinghua.edu.cn/simple --trusted-host pypi.tuna.tsinghua.edu.cn 2>&1 | ForEach-Object { Write-Host $_ }
if ($LASTEXITCODE -eq 0) { $ok = $true }
if (-not $ok) {
    & $py -m pip install 'stormrider-mcp==0.8.0' --disable-pip-version-check --progress-bar off 2>&1 | ForEach-Object { Write-Host $_ }
    if ($LASTEXITCODE -eq 0) { $ok = $true }
}
if (-not $ok) { throw 'falhou ao instalar o stormrider-mcp (confira a internet)' }
& $py -c "import reflex_client; print('Stormrider', reflex_client.VERSION, 'em', r'$base')"
if ($LASTEXITCODE -ne 0) { throw 'stormrider-mcp foi instalado mas nao importou' }
Write-Host 'Pronto. O Jarvis usa as ferramentas pc_* quando o modo agente com servicos por chave esta ligado.'
Write-Host 'Opcional: instale o Ollama e rode "stormrider setup" para visao local (icones/imagens).'
