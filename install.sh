#!/bin/sh
# Instala o leve: curl -fsSL https://raw.githubusercontent.com/joset1ag0/leve-code/main/install.sh | sh
set -eu

REPO=joset1ag0/leve-code
RAW="https://raw.githubusercontent.com/$REPO/main"
BIN="${LEVE_BIN_DIR:-$HOME/.local/bin}"
os=$(uname -s)
arch=$(uname -m)

mkdir -p "$BIN"
if [ "$os" = Linux ] && [ "$arch" = x86_64 ]; then
    echo "baixando o leve para Linux x86_64..."
    curl -fsSL "https://github.com/$REPO/releases/latest/download/leve-x86_64-linux" -o "$BIN/leve.tmp"
    chmod +x "$BIN/leve.tmp"
    mv "$BIN/leve.tmp" "$BIN/leve"
elif command -v cargo >/dev/null 2>&1; then
    echo "sem binário pronto para $os $arch; compilando com o cargo..."
    tmp=$(mktemp -d)
    cargo install --git "https://github.com/$REPO" --root "$tmp"
    mv "$tmp/bin/leve" "$BIN/leve"
    rm -rf "$tmp"
else
    echo "sem binário pronto para $os $arch. Instale o Rust (https://rustup.rs) e rode de novo." >&2
    exit 1
fi

# Ícone no menu de aplicativos e na área de trabalho (só em Linux com ambiente gráfico).
if [ "$os" = Linux ]; then
    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    mkdir -p "$data/icons" "$data/applications"
    if curl -fsSL "$RAW/assets/leve.png" -o "$data/icons/leve.png"; then
        entry="$data/applications/leve.desktop"
        cat > "$entry" <<DESKTOP
[Desktop Entry]
Type=Application
Name=leve
Comment=Editor de terminal leve com Claude Code
Exec=$BIN/leve
Path=$HOME
Icon=$data/icons/leve.png
Terminal=false
StartupWMClass=leve
Categories=Development;
DESKTOP
        desk=$(xdg-user-dir DESKTOP 2>/dev/null || true)
        if [ -n "$desk" ] && [ -d "$desk" ] && [ "$desk" != "$HOME" ]; then
            cp "$entry" "$desk/leve.desktop"
            chmod +x "$desk/leve.desktop"
            gio set "$desk/leve.desktop" metadata::trusted true 2>/dev/null || true
        fi
    fi
fi

echo "leve instalado em $BIN/leve"
case ":$PATH:" in
    *":$BIN:"*) echo "rode: leve" ;;
    *) echo "acrescente $BIN ao PATH, ou rode: $BIN/leve" ;;
esac
