# memoria

Extensão do leve que dá uma memória ao projeto: anotações curtas, guardadas na própria pasta, que você e o Claude leem e escrevem. Escrita em Rust, sem dependências.

No leve, Ctrl-A `k` mostra os comandos: anotar, ver as anotações do projeto e ver as gerais.

Nos terminais do leve o mesmo vale pelo comando `leve-memoria`:

```
leve-memoria add O deploy é feito pelo script publicar.sh, nunca à mão
leve-memoria                  # lista, numerada
leve-memoria busca deploy
leve-memoria rm 3
leve-memoria -g add Prefiro respostas curtas   # memória geral, de todos os projetos
```

A memória do projeto fica em `<projeto>/.leve/memoria.md`, e a geral em `~/.local/share/leve/memoria.md`. São arquivos de texto comuns: dá para abrir, editar e pôr no git.

A skill `memoria` (ligue em Ctrl-A `s`) ensina o Claude a ler a memória ao começar e a anotar decisões, descobertas e pendências.

## O executável

`bin/leve-memoria` vem pronto para Linux x86_64 (estático, roda em qualquer distribuição). Em outro sistema, compile e ponha no lugar:

```
cargo build --release
cp target/release/leve-memoria bin/leve-memoria
```

Compile fora da pasta instalada, ou apague a pasta `target` depois: uma extensão do leve não pode passar de 1 MB.
