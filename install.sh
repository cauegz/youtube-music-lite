#!/usr/bin/env bash
set -euo pipefail

REPO="cauegz/youtube-music-lite"
APP_NAME="ytm-lite"
BIN_DIR="${HOME}/.local/bin"
ICON_DIR="${HOME}/.local/share/icons/hicolor/256x256/apps"
APP_DIR="${HOME}/.local/share/applications"

info()  { printf '\033[1;34m[info]\033[0m %s\n' "$*"; }
ok()    { printf '\033[1;32m[ok]\033[0m %s\n' "$*"; }
warn()  { printf '\033[1;33m[aviso]\033[0m %s\n' "$*"; }
err()   { printf '\033[1;31m[erro]\033[0m %s\n' "$*" >&2; }

need_cmd() {
    command -v "$1" >/dev/null 2>&1
}

if [[ "$(uname -s)" != "Linux" ]]; then
    err "Este script e apenas para Linux."
    exit 1
fi

ARCH="$(uname -m)"
if [[ "${ARCH}" != "x86_64" && "${ARCH}" != "amd64" ]]; then
    warn "Arquitetura detectada: ${ARCH}. O binario oficial e compilado para x86_64."
fi

if ! need_cmd curl; then
    err "'curl' e necessario para baixar a release."
    exit 1
fi

install_deps() {
    local missing=()
    need_cmd mpv || missing+=("mpv")
    need_cmd yt-dlp || missing+=("yt-dlp")

    if [[ ${#missing[@]} -eq 0 ]]; then
        ok "Dependencias externas ja instaladas (mpv e yt-dlp)."
        return 0
    fi

    info "Dependencias ausentes: ${missing[*]}"
    local sudo_cmd=""
    if [[ "$(id -u)" -ne 0 ]] && need_cmd sudo; then
        sudo_cmd="sudo"
    fi

    if need_cmd apt-get; then
        info "Instalando ${missing[*]} via apt..."
        ${sudo_cmd} apt-get update -qq
        ${sudo_cmd} apt-get install -y "${missing[@]}"
    elif need_cmd dnf; then
        info "Instalando ${missing[*]} via dnf..."
        ${sudo_cmd} dnf install -y "${missing[@]}"
    elif need_cmd pacman; then
        info "Instalando ${missing[*]} via pacman..."
        ${sudo_cmd} pacman -Sy --noconfirm "${missing[@]}"
    elif need_cmd zypper; then
        info "Instalando ${missing[*]} via zypper..."
        ${sudo_cmd} zypper install -y "${missing[@]}"
    else
        warn "Gerenciador de pacotes nao reconhecido. Instale manualmente: ${missing[*]}"
    fi
}

fetch_release_asset_url() {
    local api_url
    if [[ -n "${VERSION:-}" ]]; then
        api_url="https://api.github.com/repos/${REPO}/releases/tags/${VERSION}"
    else
        api_url="https://api.github.com/repos/${REPO}/releases/latest"
    fi

    local json
    json="$(curl -fsSL "${api_url}")"

    # Extrai URLs de assets ignorando arquivos Windows/checksums
    local urls
    urls="$(printf '%s\n' "${json}" | grep -oE '"browser_download_url":[[:space:]]*"[^"]+"' | cut -d'"' -f4)"

    local candidate=""
    # 1. Prefere pacote Linux (.tar.gz / .tgz / .zip) ou binario com "linux" no nome
    candidate="$(printf '%s\n' "${urls}" | grep -iE 'linux' | grep -viE '\.(exe|msi|iss|sha256|sig)$' | head -n1 || true)"
    # 2. Fallback: binario "ytm-lite" sem extensao Windows
    if [[ -z "${candidate}" ]]; then
        candidate="$(printf '%s\n' "${urls}" | grep -iE '/ytm-lite([^/]*)$' | grep -viE '\.(exe|msi|iss|sha256|sig|ps1)$' | head -n1 || true)"
    fi

    printf '%s' "${candidate}"
}

install_binary() {
    local url
    url="$(fetch_release_asset_url)"
    if [[ -z "${url}" ]]; then
        err "Nao foi possivel encontrar um asset Linux na release de ${REPO}."
        err "Verifique https://github.com/${REPO}/releases"
        exit 1
    fi

    info "Baixando ${url}..."
    local tmpdir
    tmpdir="$(mktemp -d)"
    trap 'rm -rf "${tmpdir}"' EXIT

    local filename="${url##*/}"
    local download_path="${tmpdir}/${filename}"
    curl -fsSL -o "${download_path}" "${url}"

    mkdir -p "${BIN_DIR}"

    case "${filename}" in
        *.tar.gz|*.tgz)
            tar -xzf "${download_path}" -C "${tmpdir}"
            ;;
        *.zip)
            if ! need_cmd unzip; then
                err "'unzip' e necessario para extrair ${filename}."
                exit 1
            fi
            unzip -q "${download_path}" -d "${tmpdir}"
            ;;
        *)
            mv "${download_path}" "${tmpdir}/${APP_NAME}"
            ;;
    esac

    local found_bin
    found_bin="$(find "${tmpdir}" -type f -name "${APP_NAME}" | head -n1 || true)"
    if [[ -z "${found_bin}" ]]; then
        found_bin="$(find "${tmpdir}" -type f -executable | head -n1 || true)"
    fi
    if [[ -z "${found_bin}" ]]; then
        err "Binario '${APP_NAME}' nao encontrado dentro de ${filename}."
        exit 1
    fi

    install -m 0755 "${found_bin}" "${BIN_DIR}/${APP_NAME}"
    ok "Instalado em ${BIN_DIR}/${APP_NAME}"
}

install_desktop_entry() {
    mkdir -p "${ICON_DIR}" "${APP_DIR}"
    local icon_url="https://raw.githubusercontent.com/${REPO}/main/assets/ytm-lite.png"
    if curl -fsSL -o "${ICON_DIR}/${APP_NAME}.png" "${icon_url}"; then
        ok "Icone salvo em ${ICON_DIR}/${APP_NAME}.png"
    else
        warn "Nao foi possivel baixar o icone; criando atalho sem icone customizado."
    fi

    cat > "${APP_DIR}/${APP_NAME}.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=YTM-Lite
Comment=Player de audio desktop ultraleve para YouTube Music
Exec=${BIN_DIR}/${APP_NAME}
Icon=${APP_NAME}
Terminal=false
Categories=AudioVideo;Audio;Player;
StartupWMClass=YTM-Lite
EOF
    ok "Atalho criado em ${APP_DIR}/${APP_NAME}.desktop"
}

main() {
    info "Instalando ${APP_NAME}..."
    install_deps
    install_binary
    install_desktop_entry

    if [[ ":${PATH}:" != *":${BIN_DIR}:"* ]]; then
        warn "${BIN_DIR} nao esta no seu PATH atual."
        echo "Adicione ao seu ~/.bashrc ou ~/.zshrc:"
        echo "  export PATH=\"\${HOME}/.local/bin:\${PATH}\""
    fi

    ok "Concluido! Execute '${APP_NAME}' ou abra pelo menu de aplicativos."
}

main "$@"
