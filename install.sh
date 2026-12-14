#!/bin/sh
# Instala o leve: curl -fsSL https://raw.githubusercontent.com/joset1ag0/Leve-Code/main/install.sh | sh
set -eu

REPO=joset1ag0/Leve-Code
RAW="https://raw.githubusercontent.com/$REPO/main"
BIN="${LEVE_BIN_DIR:-$HOME/.local/bin}"
os=$(uname -s)
arch=$(uname -m)

# Binário pronto de cada sistema, como está nas versões publicadas.
case "$os $arch" in
    "Linux x86_64") file=leve-x86_64-linux ;;
    "Darwin arm64") file=leve-aarch64-macos ;;
    "Darwin x86_64") file=leve-x86_64-macos ;;
    *) file='' ;;
esac

mkdir -p "$BIN"
if [ -n "$file" ]; then
    echo "baixando o leve para $os $arch..."
    curl -fsSL "https://github.com/$REPO/releases/latest/download/$file" -o "$BIN/leve.tmp"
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

# Ícone para abrir o leve na janela própria. LEVE_SEM_ICONE=1 pula esta parte.
if [ -n "${LEVE_SEM_ICONE:-}" ]; then
    :
elif [ "$os" = Darwin ]; then
    # macOS: um leve.app em ~/Applications (Spotlight, Launchpad, Dock) que chama o binário.
    app="${LEVE_APP_DIR:-$HOME/Applications}/leve.app"
    tmp=$(mktemp -d)
    if curl -fsSL "$RAW/assets/leve.png" -o "$tmp/leve.png"; then
        mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$tmp/leve.iconset"
        for s in 16 32 128 256 512; do
            sips -z "$s" "$s" "$tmp/leve.png" --out "$tmp/leve.iconset/icon_${s}x${s}.png" >/dev/null 2>&1 || true
            sips -z "$((s * 2))" "$((s * 2))" "$tmp/leve.png" --out "$tmp/leve.iconset/icon_${s}x${s}@2x.png" >/dev/null 2>&1 || true
        done
        iconutil -c icns "$tmp/leve.iconset" -o "$app/Contents/Resources/leve.icns" 2>/dev/null || true
        # Aberto pelo ícone não há o PATH do terminal: o zsh de login o recupera.
        cat > "$app/Contents/MacOS/leve" <<LANCADOR
#!/bin/zsh -l
export PATH="$BIN:/opt/homebrew/bin:/usr/local/bin:\$PATH"
cd "\$HOME"
exec "$BIN/leve" --janela
LANCADOR
        chmod +x "$app/Contents/MacOS/leve"
        cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>leve</string>
  <key>CFBundleDisplayName</key><string>leve</string>
  <key>CFBundleIdentifier</key><string>io.github.joset1ag0.leve</string>
  <key>CFBundleExecutable</key><string>leve</string>
  <key>CFBundleIconFile</key><string>leve</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
        # Faz o Finder e o Dock relerem o ícone de um app que já existia.
        touch "$app"
        echo "ícone do leve em $app"
    fi
    rm -rf "$tmp"
elif [ "$os" = Linux ]; then
    # Linux com ambiente gráfico: menu de aplicativos e área de trabalho.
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
