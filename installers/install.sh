#!/usr/bin/env sh
# Instalador de Wrench para Linux y macOS.
# Descarga el binario del release oficial, lo instala en ~/.local/bin (o
# WRENCH_INSTALL_DIR), lo agrega al PATH de tu shell y verifica que funcione.
#
# Variables opcionales:
#   WRENCH_VERSION=v0.1.0      Versión a instalar (por defecto: latest)
#   WRENCH_INSTALL_DIR=...     Directorio de instalación (por defecto: ~/.local/bin)
#   WRENCH_LOCAL_BIN=/ruta     Instala este binario local ya compilado (sin red)

set -eu

REPO="Lott-Campuzano/wrench"
VERSION="${WRENCH_VERSION:-latest}"
INSTALL_DIR="${WRENCH_INSTALL_DIR:-$HOME/.local/bin}"
LOCAL_BIN="${WRENCH_LOCAL_BIN:-}"
ASSET=""

say() {
    printf '[wrench-installer] %s\n' "$*"
}

fail() {
    printf '[wrench-installer] ERROR: %s\n' "$*" >&2
    exit 1
}

detect_platform() {
    OS_RAW="$(uname -s 2>/dev/null || echo unknown)"
    case "$OS_RAW" in
        Linux*) PLATFORM="linux" ;;
        Darwin*) PLATFORM="macos" ;;
        *) fail "Sistema operativo no soportado por este instalador: $OS_RAW (usa Windows con install.ps1/install.cmd)" ;;
    esac
    ARCH_RAW="$(uname -m 2>/dev/null || echo unknown)"
    case "$ARCH_RAW" in
        x86_64|amd64) ARCH="x86_64" ;;
        arm64|aarch64) ARCH="aarch64" ;;
        *) fail "Arquitectura no soportada: $ARCH_RAW" ;;
    esac
    ASSET="wrench-${PLATFORM}-${ARCH}.tar.gz"
}

download() {
    url="$1"
    dest="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 3 --connect-timeout 20 -o "$dest" "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$dest" "$url"
    else
        fail "Se necesita curl o wget para descargar Wrench."
    fi
}

sha256_of() {
    file="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$file" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$file" | awk '{print $1}'
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$file" | awk '{print $NF}'
    else
        printf ''
    fi
}

verify_checksum() {
    file="$1"
    sums_file="$2"
    expected="$(grep -E "[ *]${ASSET}\$" "$sums_file" 2>/dev/null | awk '{print $1}' | head -n 1 || true)"
    if [ -z "$expected" ]; then
        say "Aviso: no se encontró checksum para $ASSET; se omite la verificación."
        return 0
    fi
    actual="$(sha256_of "$file")"
    if [ -z "$actual" ]; then
        say "Aviso: no hay sha256sum/shasum/openssl para verificar; se omite."
        return 0
    fi
    if [ "$actual" != "$expected" ]; then
        fail "Checksum SHA-256 inválido para $ASSET (esperado $expected, obtenido $actual)."
    fi
    say "Checksum SHA-256 verificado."
}

add_to_path() {
    marker_begin="# >>> wrench installer >>>"
    marker_end="# <<< wrench installer <<<"
    shell_name="$(basename "${SHELL:-sh}")"
    rc_files=""
    case "$shell_name" in
        zsh) rc_files="$HOME/.zshrc $HOME/.profile" ;;
        bash) rc_files="$HOME/.bashrc $HOME/.profile" ;;
        *) rc_files="$HOME/.profile" ;;
    esac
    for rc in $rc_files; do
        if [ -f "$rc" ] && grep -Fq "$marker_begin" "$rc" 2>/dev/null; then
            continue
        fi
        {
            printf '\n%s\n' "$marker_begin"
            printf 'export PATH="%s:$PATH"\n' "$INSTALL_DIR"
            printf '%s\n' "$marker_end"
        } >> "$rc"
        say "PATH actualizado en $rc"
    done

    if [ "$shell_name" = "fish" ] && [ -d "$HOME/.config/fish" ]; then
        fish_rc="$HOME/.config/fish/config.fish"
        if ! grep -Fq "$marker_begin" "$fish_rc" 2>/dev/null; then
            {
                printf '\n%s\n' "$marker_begin"
                printf 'fish_add_path "%s"\n' "$INSTALL_DIR"
                printf '%s\n' "$marker_end"
            } >> "$fish_rc"
            say "PATH actualizado en $fish_rc"
        fi
    fi
}

main() {
    detect_platform
    say "Plataforma detectada: $PLATFORM/$ARCH"

    tmp_dir="$(mktemp -d 2>/dev/null || mktemp -d -t wrench-install)"
    trap 'rm -rf "$tmp_dir"' EXIT INT TERM

    bin_src=""
    if [ -n "$LOCAL_BIN" ]; then
        [ -f "$LOCAL_BIN" ] || fail "WRENCH_LOCAL_BIN no existe: $LOCAL_BIN"
        bin_src="$LOCAL_BIN"
        say "Usando binario local: $LOCAL_BIN"
    else
        if [ "$VERSION" = "latest" ]; then
            base_url="https://github.com/$REPO/releases/latest/download"
        else
            case "$VERSION" in
                v*) ;;
                *) VERSION="v$VERSION" ;;
            esac
            base_url="https://github.com/$REPO/releases/download/$VERSION"
        fi
        say "Descargando $ASSET ($VERSION)..."
        download "$base_url/$ASSET" "$tmp_dir/$ASSET"
        if download "$base_url/SHA256SUMS" "$tmp_dir/SHA256SUMS" 2>/dev/null; then
            verify_checksum "$tmp_dir/$ASSET" "$tmp_dir/SHA256SUMS"
        else
            say "Aviso: el release no publica SHA256SUMS; se omite la verificación."
        fi
        mkdir -p "$tmp_dir/extract"
        tar -xzf "$tmp_dir/$ASSET" -C "$tmp_dir/extract"
        bin_src="$(find "$tmp_dir/extract" -type f -name wrench | head -n 1)"
        [ -n "$bin_src" ] || fail "El archivo $ASSET no contiene el binario 'wrench'."
    fi

    mkdir -p "$INSTALL_DIR"
    dest="$INSTALL_DIR/wrench"
    tmp_dest="$INSTALL_DIR/.wrench.tmp.$$"
    cp "$bin_src" "$tmp_dest"
    chmod 0755 "$tmp_dest"
    mv -f "$tmp_dest" "$dest"
    if [ "$PLATFORM" = "macos" ] && command -v xattr >/dev/null 2>&1; then
        xattr -d com.apple.quarantine "$dest" 2>/dev/null || true
    fi
    say "Binario instalado en $dest"

    add_to_path

    # Verificación funcional con el binario ya instalado.
    version_out="$("$dest" --version 2>&1)"
    "$dest" list --json >/dev/null 2>&1 || fail "El binario instalado no pudo cargar el registry embebido."
    say "Wrench funcional: $version_out"

    case ":${PATH}:" in
        *":$INSTALL_DIR:"*)
            say "Listo. Ya puedes ejecutar: wrench doctor"
            ;;
        *)
            say "Listo. Abre una terminal nueva o ejecuta:"
            say "  export PATH=\"$INSTALL_DIR:\$PATH\""
            say "Después prueba: wrench doctor"
            ;;
    esac
}

main "$@"
