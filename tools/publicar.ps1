# Publishes a new Nova version on GitHub (ZiChen-hub/Nova) with the full package built on this PC:
# programs, icons, sounds, fonts, cursor, scripts and LICENSE.txt.
# Version scheme: vMAJOR.MINOR starting at v1.0. Each change fixes N bugs:
#   N < 5  -> +0.1 * N   (v1.0 + 2 bugs -> v1.2)
#   N >= 5 -> +0.2 * N   (v1.0 + 5 bugs -> v2.0)
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\publicar.ps1 -Bugs 3 -Notas "- ..."
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\publicar.ps1 -TagFixa v1.1
# Steps: 1) builds rust-teste\build-rust.ps1 -Unica -Versao <tag> into rust-teste\dist\Nova-Unica\bin
#        2) tools\empacotar.ps1 -SemAjustes -Bin <bin> -Zip dist\Nova-<tag>.zip
#        3) writes bin\versao.txt (tag, commit, date), pushes main and creates the GitHub release
# Requires gh authenticated for ZiChen-hub/Nova.
param([int]$Bugs = -1, [string]$Notas = '', [string]$TagFixa = '', [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$repo = 'ZiChen-hub/Nova'
$log = Join-Path $root 'dist\publicar.log'
function L($s) { $s | Tee-Object -FilePath $log -Append | Write-Host }
New-Item -ItemType Directory -Force (Join-Path $root 'dist') | Out-Null
"" | Set-Content $log
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw 'gh (GitHub CLI) não encontrado' }

function Get-NovaBuild([string]$Tag) {
    $t = "$Tag".Trim()
    if ($t -match '^v([0-9]+)\.([0-9]+)$') {
        [uint64]$maj = 0; [uint64]$min = 0
        if ([uint64]::TryParse($Matches[1], [ref]$maj) -and [uint64]::TryParse($Matches[2], [ref]$min) -and $min -lt 10) {
            return $maj * 10 + $min
        }
    }
    return $null
}

if ($TagFixa) {
    $tag = $TagFixa.Trim()
    if ($null -eq (Get-NovaBuild $tag)) { throw "Tag inválida: $tag (use vMAJOR.MINOR, ex.: v1.1)" }
} else {
    if ($Bugs -lt 1) { throw 'Informe -Bugs N (bugs corrigidos nesta versão) ou -TagFixa vX.Y' }
    $tags = @(gh release list -R $repo --limit 1000 --json tagName --jq '.[].tagName' 2>$null)
    $maior = $null
    foreach ($t in $tags) {
        $b = Get-NovaBuild $t
        if ($null -ne $b -and ($null -eq $maior -or $b -gt $maior)) { $maior = $b }
    }
    if ($null -eq $maior) { throw 'Nenhuma release vX.Y encontrada para servir de base' }
    $passo = if ($Bugs -lt 5) { $Bugs } else { 2 * $Bugs }
    $total = $maior + $passo
    $tag = 'v{0}.{1}' -f [math]::Floor($total / 10), ($total % 10)
}
L "versão: $tag"

# Regra do projeto: todo release precisa atualizar o README conforme o estado real da nova versão.
# Se o README.md não mudou desde a tag anterior, aborta antes de compilar/publicar.
$tagAnterior = $null
$tagsOrd = @(& git tag --sort=-v:refname)
foreach ($t in $tagsOrd) {
    if ((Get-NovaBuild $t) -ne $null -and (Get-NovaBuild $t) -lt (Get-NovaBuild $tag)) { $tagAnterior = $t; break }
}
if ($tagAnterior) {
    $readmeMudou = (& git diff --name-only "$tagAnterior..HEAD" -- README.md)
    if (-not $readmeMudou) {
        L "ERRO: README.md não foi atualizado desde $tagAnterior. Regra do projeto: todo release deve reescrever/atualizar README.md conforme a nova versão antes de publicar."
        exit 1
    }
}

$rt = Join-Path $root 'rust-teste'
if (-not $SkipBuild) {
    L "compilando edição única ($tag)..."
    # o cargo escreve o progresso na saída de erro: com 'Stop' isso derrubava a publicação no meio
    $eap = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $rt 'build-rust.ps1') -Unica -Versao $tag *>&1 | ForEach-Object { L "$_" }
    $codigo = $LASTEXITCODE; $ErrorActionPreference = $eap
    if ($codigo -ne 0) { L 'ERRO: o build-rust.ps1 -Unica falhou'; exit 1 }
}
$binPacote = Join-Path $rt 'dist\Nova-Unica\bin'
if (-not (Test-Path (Join-Path $binPacote 'NovaShell.exe'))) { throw "build não gerou $binPacote\NovaShell.exe" }
$sha = (& git rev-parse HEAD).Trim()
Set-Content -Encoding utf8 (Join-Path $binPacote 'versao.txt') @($tag, $sha, (Get-Date -Format 'yyyy-MM-dd HH:mm'))

# os ícones do sistema (bin\icones-sistema) para o empacotar.ps1 levar junto
$icDir = Join-Path $root 'bin\icones-sistema'
if (-not (Test-Path $icDir) -and (Get-Command python -ErrorAction SilentlyContinue)) {
    & python -I (Join-Path $PSScriptRoot 'icones-sistema.py') | Out-Null
}
$zip = Join-Path $root "dist\Nova-$tag.zip"
$empArgs = @('-SemAjustes', '-Bin', $binPacote, '-Zip', $zip)
$eap = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'empacotar.ps1') @empArgs *>&1 | ForEach-Object { L "$_" }
$codigoEmp = $LASTEXITCODE; $ErrorActionPreference = $eap
if ($codigoEmp -ne 0 -or -not (Test-Path $zip)) { L 'ERRO: o empacotar.ps1 falhou'; exit 1 }

& git push -q origin main 2>&1 | Out-Null
if ($LASTEXITCODE -ne 0) { L 'ERRO: git push falhou'; exit 1 }

if (-not $Notas) {
    $antes = gh release list -R $repo --limit 1 --json tagName --jq '.[0].tagName'
    $Notas = if ($antes) { (git log --pretty=format:'- %s' "$antes..HEAD") -join "`n" } else { '- Nova release' }
}
$nf = Join-Path $root 'dist\notas.md'
Set-Content -Encoding utf8 $nf $Notas
$assets = @($zip)
# AuthUX (experimental, GPL-3.0): o código-fonte dele vai junto da release, se houver (exigência da licença)
$fonteAuthUX = Get-ChildItem @((Join-Path $env:USERPROFILE 'Documents\AuthUX'), (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'AuthUX')) -Filter 'AuthUX-source*.tar.gz' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($fonteAuthUX) { $assets += $fonteAuthUX.FullName; L "AuthUX: código-fonte anexado ($($fonteAuthUX.Name))" }
& gh release create $tag @assets -R $repo --target $sha --title "Nova $tag" --notes-file $nf --latest 2>&1 | ForEach-Object { L "$_" }
if ($LASTEXITCODE -ne 0) { L 'ERRO: gh release create falhou'; exit 1 }
L "publicado: $tag ($([math]::Round((Get-Item $zip).Length / 1MB)) MB)"
