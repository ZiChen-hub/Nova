# Writes bin\versao.txt on every build: line 1 is the latest published version (vMAJOR.MINOR on GitHub),
# line 2 the commit compiled, line 3 the date. System Settings > Software Update and the update notice read it,
# so a PC that compiles and installs by hand no longer shows an old version. Without gh or the network it keeps
# the version already in the file.
$ErrorActionPreference = 'SilentlyContinue'
$root = Split-Path $PSScriptRoot -Parent
$f = Join-Path $root 'bin\versao.txt'
$tag = ''
function Get-NovaBuild([string]$Tag) {
    $t = "$Tag".Trim()
    if ($t -match '^v([0-9]+)\.([0-9]+)$') {
        [uint64]$maj = 0; [uint64]$min = 0
        if ([uint64]::TryParse($Matches[1], [ref]$maj) -and [uint64]::TryParse($Matches[2], [ref]$min) -and $min -lt 1000000) {
            return $maj * 1000000 + $min
        }
    }
    return $null
}
if (Get-Command gh) {
    $tags = @(gh release list -R ZiChen-hub/Nova --limit 100 --json tagName --jq '.[].tagName' 2>$null)
    $melhor = $null
    foreach ($t in $tags) {
        $b = Get-NovaBuild $t
        if ($null -ne $b -and ($null -eq $melhor -or $b -gt $melhor)) {
            $melhor = $b
            $tag = "$t".Trim()
        }
    }
}
if (-not $tag -and (Test-Path $f)) { $tag = (@(Get-Content $f))[0].Trim() }
if (-not $tag) { exit 0 }
$sha = (git -C $root rev-parse HEAD 2>$null)
if ($sha) { $sha = $sha.Trim() } else { $sha = '' }
Set-Content -Encoding utf8 $f @($tag, $sha, (Get-Date -Format 'yyyy-MM-dd HH:mm'))
