# Extensões do leve: o contrato

Uma extensão é uma pasta com um arquivo `leve.json` na raiz. O `leve.json` é o contrato: diz ao leve o que a extensão traz. Há um exemplo completo em [`exemplos/extensao-exemplo`](exemplos/extensao-exemplo).

Este documento descreve o **contrato 1**.

## Regras

1. **Tamanho:** a extensão inteira não passa de **1 MB** (1.048.576 bytes). Conta a soma de todos os arquivos da pasta, menos o `.git`.
2. **Contrato:** o `leve.json` tem de ser um JSON válido com `"contract": 1`.
3. **Sem meio-termo:** extensão que quebra uma regra é **recusada inteira**. Nada dela é carregado, e o painel de plugins mostra o motivo.

## O arquivo `leve.json`

```json
{
  "contract": 1,
  "name": "exemplo",
  "description": "O que a extensão faz, em uma linha",
  "commands": [
    { "title": "Contar linhas do arquivo aberto", "run": "sh \"$LEVE_EXT_DIR/contar.sh\"" }
  ],
  "langs": [
    { "ext": ["proto"], "line": ["//"], "block": ["/*", "*/"], "strings": "\"", "keywords": "message enum" }
  ]
}
```

| Campo | Obrigatório | O que é |
|---|---|---|
| `contract` | sim | Versão do contrato. Hoje, `1`. |
| `name` | sim | Nome da extensão. |
| `description` | não | Uma linha que aparece no painel. |
| `commands` | não | Comandos que a extensão oferece. |
| `langs` | não | Linguagens que a extensão ensina o editor a colorir. |

## Comandos

Cada comando tem `title` (o que aparece na lista, em Ctrl-A `k`) e `run` (o que é executado).

O `run` roda com `sh -c`, numa aba de terminal nova, à vista do usuário, na pasta do projeto. O leve passa três variáveis de ambiente:

| Variável | Valor |
|---|---|
| `LEVE_ROOT` | pasta do projeto aberto |
| `LEVE_FILE` | arquivo da aba ativa, ou o selecionado na árvore; pode vir vazio |
| `LEVE_EXT_DIR` | pasta da extensão |

O comando fala com o usuário pela saída do terminal. O código de saída é o do próprio comando.

## Linguagens

Cada item de `langs` ensina o editor a colorir uma linguagem:

| Campo | O que é |
|---|---|
| `ext` | extensões de arquivo, sem o ponto, ou nomes de arquivo inteiros (como `makefile`) |
| `line` | marcas de comentário de linha, como `["//"]` |
| `block` | par que abre e fecha comentário de bloco, como `["/*", "*/"]` |
| `strings` | caracteres que abrem e fecham texto, como `"\"'"` |
| `keywords` | palavras-chave separadas por espaço |
| `nocase` | `true` se as palavras-chave não diferenciam maiúsculas |

Só `ext` é obrigatório. O mesmo formato vale para arquivos soltos em `~/.config/leve/langs/*.json`.

## O que entra por convenção

Além do que o `leve.json` declara, a extensão pode trazer, sem declarar nada:

| Na pasta | O que acontece |
|---|---|
| pastas com `SKILL.md` | aparecem na biblioteca de skills |
| `.claude-plugin/plugin.json` | as abas do Claude Code sobem com `--plugin-dir` apontando para ela |
| `bin/` na raiz | entra no PATH dos terminais novos |

## Instalar e publicar

Uma extensão é instalada como qualquer plugin: no leve, Ctrl-A `g`, depois `a`, e o endereço git do repositório. Ela fica em `~/.config/leve/plugins/<nome>`. Para testar uma extensão local, copie a pasta para lá.

Para publicar, ponha a pasta num repositório git com o `leve.json` na raiz.

## Loja

A loja do leve (Ctrl-A `j`) lista as extensões da pasta [`loja/`](loja) do repositório do leve: cada subpasta é uma extensão, e o nome da subpasta é o nome com que ela é instalada. Para oferecer uma extensão na loja, mande um pull request acrescentando a pasta dela ali.

A instalação pela loja copia a pasta para `~/.config/leve/plugins/<nome>` (sem `.git` nem `target`). Executável compilado vai pronto dentro de `bin/`, e a regra de 1 MB vale do mesmo jeito.

A variável de ambiente `LEVE_LOJA` troca o repositório do catálogo por outro que tenha uma pasta `loja/` na raiz.

## O que o contrato 1 não cobre

Uma extensão não desenha na tela do leve, não cria teclas novas e não roda sozinha: ela só age quando o usuário escolhe um comando. Mudanças que quebrem extensões existentes virão num contrato 2, e o leve continuará dizendo qual contrato entende.
