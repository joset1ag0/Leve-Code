<p align="center"><img src="assets/leve.svg" width="128" alt="Seriema correndo, mascote do leve"></p>

# leve

Editor de terminal leve, com Claude Code embutido. O mascote é a seriema, a ave corredora do cerrado.

Um binário único de cerca de 1 MB que junta árvore de pastas, abas de arquivo, vários terminais com memória, uma biblioteca de skills e plugins vindos do git. Feito para quem acha o VS Code pesado e trabalha com um agente no terminal.

```
 1:README.md  2:build  3:claude 1
▸ src                        │tiago@pc:~/projeto/sub$ cargo test
▸ sub                        │running 12 tests
  README.md                  │test result: ok. 12 passed
                             │tiago@pc:~/projeto/sub$
 Ctrl-A ? ajuda                                                    /home/tiago/projeto
```

## O que faz

- **Árvore de pastas** na lateral, com navegação por teclado.
- **Abas de arquivo** com edição, salvar e busca.
- **Vários terminais**, cada um numa aba, com nome que você escolhe.
- **Memória:** ao abrir de novo na mesma pasta voltam as abas, os nomes, a pasta em que cada terminal estava e o texto que havia nele. Funciona mesmo depois de desligar o computador, porque o estado é salvo sozinho a cada 5 segundos.
- **Claude Code:** uma tecla abre o Claude numa aba. Cada aba guarda a conversa e a retoma na próxima vez. Da árvore, uma tecla manda o arquivo selecionado para o Claude como `@caminho`.
- **Biblioteca de skills:** um painel lista suas skills e liga ou desliga cada uma no projeto atual.
- **Plugins do git:** cole o endereço de um repositório e ele é clonado e ligado ao ambiente.

## Instalar

```bash
curl -fsSL https://raw.githubusercontent.com/joset1ag0/leve-code/main/install.sh | sh
```

Em Linux x86_64 o instalador baixa o binário pronto para `~/.local/bin/leve`. Em outros sistemas ele compila com o `cargo`, se o [Rust](https://rustup.rs) estiver instalado. No Linux ele também põe o ícone no menu de aplicativos e na área de trabalho.

### Compilar à mão

Precisa do [Rust](https://rustup.rs).

```bash
git clone https://github.com/joset1ag0/leve-code.git
cd leve-code
cargo build --release
cp target/release/leve ~/.local/bin/
```

Para um binário estático, que roda em qualquer Linux da mesma arquitetura sem depender de bibliotecas do sistema:

```bash
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```

O Claude Code é opcional: sem ele instalado, só a aba do Claude deixa de funcionar.

## Usar

```bash
leve            # abre na pasta atual
leve ~/projeto  # abre em outra pasta
```

**Ctrl-A** é a tecla de comando. Depois dela:

| Tecla | Faz |
|---|---|
| `t` | novo terminal |
| `c` | novo Claude Code |
| `r` | renomear a sessão |
| `x` | fechar a aba |
| `n` / `p` | próxima aba / aba anterior |
| `1` a `9` | ir para a aba |
| `e` | alternar entre a árvore e a aba |
| `b` | mostrar ou esconder a árvore |
| `s` | biblioteca de skills |
| `g` | plugins do git |
| `[` | rolar o terminal |
| `?` | ajuda |
| `q` | sair (tudo fica salvo) |
| `Ctrl-A` | manda Ctrl-A ao terminal |

**Na árvore:** setas movem, Enter abre o arquivo ou a pasta, seta para a esquerda fecha a pasta, `a` manda o arquivo ao Claude, `r` atualiza.

**No arquivo:** Ctrl-S salva, Ctrl-F busca (Enter com o campo vazio repete a última busca).

**Rolando o terminal:** setas e PgUp/PgDn movem, `g` vai ao topo, qualquer outra tecla volta ao fim.

## Memória das sessões

O estado de cada pasta fica em `~/.local/state/leve/<pasta>.json` (ou em `$XDG_STATE_HOME/leve`).

Os processos não sobrevivem a desligar o computador. O que volta é o terminal na mesma pasta, com o mesmo nome e o texto anterior acima de uma linha "sessão restaurada". O terminal só é iniciado de novo quando você abre a aba dele.

Cada aba do Claude Code nasce com `claude --session-id <id>` e volta com `claude --resume <id>`.

## Skills

Uma skill é uma pasta com um arquivo `SKILL.md`, no formato do Claude Code.

O painel (Ctrl-A `s`) lista as skills de três lugares:

- `~/.config/leve/skills`, onde o próprio painel cria skills novas com `n`;
- `~/.agents/skills`;
- os plugins instalados.

Espaço liga ou desliga a skill no projeto atual, criando ou removendo um link em `<projeto>/.claude/skills/<nome>`. Skills que já estão em `~/.claude/skills` aparecem marcadas com ∞, porque valem em todo projeto.

## Plugins

Um plugin é um repositório git. No painel (Ctrl-A `g`), `a` pede o endereço (https ou ssh) e o clone roda numa aba de terminal, à vista, para que senha e erro apareçam.

O repositório fica em `~/.config/leve/plugins/<nome>` e entra no ambiente conforme o que traz:

| O repositório tem | O que acontece |
|---|---|
| pastas com `SKILL.md` | aparecem na biblioteca de skills |
| `.claude-plugin/plugin.json` | as abas do Claude sobem com `--plugin-dir` apontando para ele |
| pasta `bin/` na raiz | entra no PATH dos terminais novos |

No painel, `u` atualiza com `git pull`, Enter abre um terminal na pasta do plugin e `d` duas vezes apaga.

Um plugin é código de terceiros rodando nos seus terminais e no Claude. Adicione só repositório em que você confia.

## Limites

- Não tem desfazer, realce de sintaxe nem mouse.
- Arquivos acima de 5 MB e arquivos binários não abrem; arquivo que não é UTF-8 abre somente para leitura.
- Só foi testado em Linux x86_64. As bibliotecas usadas existem para macOS e Windows, mas ninguém rodou lá ainda.
- Ligar skill por link não funciona no Windows.
- A pasta em que o terminal estava só é lembrada no Linux; em outros sistemas ele volta na pasta em que foi aberto.

## Como é feito

Rust, com [ratatui](https://ratatui.rs) para a tela, [portable-pty](https://crates.io/crates/portable-pty) para os terminais e [vt100](https://crates.io/crates/vt100) para interpretar a saída deles.

| Arquivo | Cuida de |
|---|---|
| `src/main.rs` | tela, teclas e o laço principal |
| `src/term.rs` | terminais, teclado e histórico |
| `src/editor.rs` | abas de arquivo |
| `src/tree.rs` | árvore de pastas |
| `src/skills.rs` | biblioteca de skills |
| `src/plugins.rs` | plugins do git |
| `src/state.rs` | estado salvo em disco |

## Licença

[MIT](LICENSE).
