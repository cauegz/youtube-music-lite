$ErrorActionPreference = "Continue"

function Has-Binary([string]$Name) {
    if (Get-Command $Name -ErrorAction SilentlyContinue) {
        return $true
    }
    $exe = "$Name.exe"
    $wingetLinks = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Links\$exe"
    if (Test-Path $wingetLinks) {
        return $true
    }
    $wingetPkgs = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
    if (Test-Path $wingetPkgs) {
        $found = Get-ChildItem -Path $wingetPkgs -Filter $exe -Recurse -Depth 2 -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) {
            return $true
        }
    }
    return $false
}

$needMpv = -not (Has-Binary "mpv")
$needYtDlp = -not (Has-Binary "yt-dlp")

if (-not $needMpv -and -not $needYtDlp) {
    Write-Host "mpv e yt-dlp ja estao instalados."
    exit 0
}

if (-not (Get-Command "winget" -ErrorAction SilentlyContinue)) {
    Write-Warning "winget nao encontrado. Instale manualmente 'mpv' e 'yt-dlp' e adicione-os ao PATH."
    exit 0
}

if ($needYtDlp) {
    Write-Host "Instalando yt-dlp via winget..."
    winget install --id yt-dlp.yt-dlp -e --accept-source-agreements --accept-package-agreements
}

if ($needMpv) {
    Write-Host "Instalando mpv via winget..."
    winget install --id shinchiro.mpv -e --accept-source-agreements --accept-package-agreements
    if ($LASTEXITCODE -ne 0) {
        Write-Host "Tentando pacote alternativo do mpv via winget..."
        winget install --id mpv-player.mpv-CI.MSVC -e --accept-source-agreements --accept-package-agreements
    }
}
