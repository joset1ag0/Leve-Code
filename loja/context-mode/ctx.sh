#!/bin/sh
# Liga e desliga o Context Mode (github.com/mksglu/context-mode) no Claude Code.
#   ctx.sh ativar local|user      local: só o projeto aberto; user: todos os projetos
#   ctx.sh desativar local|user
#   ctx.sh estado
PLUGIN=context-mode@context-mode
REPO=mksglu/context-mode
NODE_MIN=24.15.0

cd "${LEVE_ROOT:-.}" || exit 1

node_ok() {
    node -e '
        const min = process.argv[1].split(".").map(Number);
        const tem = process.versions.node.split(".").map(Number);
        for (let i = 0; i < 3; i++) if (tem[i] !== min[i]) process.exit(tem[i] > min[i] ? 0 : 1);
    ' "$NODE_MIN" 2>/dev/null
}

# Troca o Node do sistema pelo 24, quando ele veio do repositório apt da NodeSource.
# Explica antes e só segue com Enter; a senha é a do sudo.
atualizar_node() {
    fonte=/etc/apt/sources.list.d/nodesource.list
    trava=/etc/apt/preferences.d/nodesource
    if [ ! -f "$fonte" ] || ! command -v apt-get >/dev/null; then
        echo "Atualize o Node e rode este comando de novo."
        return
    fi
    echo
    echo "Posso atualizar o Node para o 24. O que vou fazer, como administrador:"
    echo "  1. em $fonte, trocar o repositório node_22.x pelo node_24.x"
    [ -f "$trava" ] && echo "  2. em $trava, trocar a trava da versão 22 pela 24"
    echo "  3. rodar apt-get update e apt-get install nodejs"
    echo "O Node 24 passa a valer para tudo nesta máquina, não só para o Context Mode."
    echo "Para voltar atrás, troque 24 por 22 nesses arquivos e instale o nodejs de novo."
    echo
    printf "Enter para continuar (o sudo vai pedir a sua senha), Ctrl-C para desistir: "
    read -r _ || exit 1
    sudo sh -c '
        sed -i "s#node_[0-9]*\.x#node_24.x#" "$1" &&
        { [ ! -f "$2" ] || sed -i "s/^Pin: version .*/Pin: version 24.*/" "$2"; } &&
        apt-get update && apt-get install -y nodejs
    ' sh "$fonte" "$trava"
    hash -r
    echo
}

# Diz "sim" ou "nao" para o escopo pedido (local olha só o projeto aberto).
ligado() {
    claude plugin list --json | node -e '
        const [id, escopo, pasta] = process.argv.slice(1);
        const lista = JSON.parse(require("fs").readFileSync(0, "utf8"));
        const achou = lista.some(p => p.id === id && p.scope === escopo && p.enabled !== false
            && (escopo === "user" || p.projectPath === pasta));
        console.log(achou ? "sim" : "nao");
    ' "$PLUGIN" "$1" "$PWD"
}

case "$2" in
    local) onde="neste projeto ($PWD)" ;;
    user) onde="em todos os projetos" ;;
    *) [ "$1" = estado ] || { echo "uso: ctx.sh ativar|desativar local|user, ou ctx.sh estado"; exit 2; } ;;
esac

case "$1" in
    ativar)
        if ! node_ok; then
            echo "O Context Mode precisa do Node $NODE_MIN ou mais novo; aqui o node é $(node --version 2>/dev/null || echo 'nenhum')."
            atualizar_node
            if ! node_ok; then
                echo "O Node continua sem servir. Nada foi mudado no Claude."
                exit 1
            fi
        fi
        if ! claude plugin marketplace list | grep -q "$REPO"; then
            claude plugin marketplace add "$REPO" || exit 1
        fi
        claude plugin install "$PLUGIN" --scope "$2" || exit 1
        echo
        echo "Context Mode ligado $onde. Abra uma conversa nova do Claude para valer."
        ;;
    desativar)
        claude plugin uninstall "$PLUGIN" --scope "$2" || exit 1
        echo
        echo "Context Mode desligado $onde. Vale para as conversas novas do Claude."
        [ "$2" = local ] && [ "$(ligado user)" = sim ] &&
            echo "Atenção: ele continua ligado em todos os projetos, inclusive neste."
        ;;
    estado)
        if node_ok; then
            echo "Node $(node --version): serve"
        else
            echo "Node $(node --version 2>/dev/null || echo 'nenhum'): não serve, o Context Mode precisa do $NODE_MIN ou mais novo"
        fi
        echo "Neste projeto ($PWD): $(ligado local)"
        echo "Em todos os projetos: $(ligado user)"
        ;;
    *)
        echo "uso: ctx.sh ativar|desativar local|user, ou ctx.sh estado"
        exit 2
        ;;
esac
