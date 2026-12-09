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
| `commands` | não | Comandos que a extensão oferece. Com `"screen": true`, o comando abre uma tela (veja Telas). Com `"chat": true`, ganha um botão na barra de abas (veja Comandos). |
| `langs` | não | Linguagens que a extensão ensina o editor a colorir. |

## Comandos

Cada comando tem `title` (o que aparece na lista, em Ctrl-A `k`) e `run` (o que é executado).

O `run` roda com `sh -c`, numa aba de terminal nova, à vista do usuário, na pasta do projeto. O leve passa três variáveis de ambiente:

| Variável | Valor |
|---|---|
| `LEVE_ROOT` | pasta do projeto aberto |
| `LEVE_FILE` | arquivo da aba ativa, ou o selecionado na árvore; pode vir vazio |
| `LEVE_EXT_DIR` | pasta da extensão |

Se há um grupo de segredos em uso (o do cofre, marcado com "Usar nas abas"), a aba do comando nasce também com os segredos dele como variáveis de ambiente, como qualquer terminal do leve. É assim que uma extensão recebe um token sem gravá-lo em arquivo. As telas não recebem os segredos.

O comando fala com o usuário pela saída do terminal. O código de saída é o do próprio comando.

Um comando com `"chat": true` ganha também um botão no canto direito da barra de abas, com o nome da extensão, sempre que a aba ativa é um terminal ou uma conversa do Claude. Um clique roda o comando, como em Ctrl-A `k`.

## Telas

Um comando com `"screen": true` não abre terminal: o leve roda o `run` em segundo plano (até 20 segundos) e desenha a tela que a saída descreve, em JSON:

```json
{
  "title": "Tarefas",
  "items": [
    { "type": "text", "text": "Tarefas deste projeto." },
    { "type": "card", "title": "Publicar a release", "text": "precisa sair hoje", "class": "tarefa-urgente", "run": "sh \"$LEVE_EXT_DIR/tela.sh\" abrir 1" },
    { "type": "field", "name": "tarefa", "label": "Nova tarefa" },
    { "type": "button", "text": "Acrescentar", "run": "sh \"$LEVE_EXT_DIR/tela.sh\" nova" }
  ]
}
```

| `type` | Campos | O que é |
|---|---|---|
| `title` | `text` | uma linha em negrito |
| `text` | `text` | parágrafo, quebrado na largura da tela |
| `card` | `title`, `text`, `run` | cartão; com `run`, dá para escolher e acionar |
| `field` | `name`, `label`, `value` | campo de digitar |
| `button` | `text`, `run` | botão; botões seguidos ficam na mesma linha |

A pessoa anda com Tab ou as setas, aciona com Enter ou um clique e fecha com Esc. Enter num campo aciona o primeiro botão da tela.

Acionar roda o `run` do item, com as mesmas variáveis dos comandos e mais uma por campo: `LEVE_CAMPO_<NOME>`, com o nome em maiúsculas (o campo `tarefa` chega como `LEVE_CAMPO_TAREFA`). O nome do campo só pode ter letras, números e `_`. Se a saída for outro JSON de tela, ela troca a atual; se for texto comum, a tela fecha e a primeira linha aparece no rodapé; se o comando falhar, a primeira linha aparece em vermelho na tela.

### Componentes da própria extensão

Cada item aceita `class`, o nome de um componente. A extensão define os seus num arquivo `tema.css` na raiz dela, no formato do [TEMAS.md](TEMAS.md):

```css
tarefa-urgente { fundo: #4a2326; texto: #ffb3b8; raio: 8; }
tarefa-urgente:escolhido { fundo: #6a2f33; }
```

A extensão só acrescenta componentes: uma regra com nome de componente do leve (`botao`, `cartao`…) é ignorada. Quem usa a extensão pode mudar esses componentes no próprio `tema.css`. Sem `class`, o item usa o componente padrão do tipo (`cartao`, `campo`, `botao`). O `tema.css` das extensões é lido quando o leve abre.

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
| `.claude-plugin/plugin.json` | as abas do Claude Code sobem com `--plugin-dir` apontando para ela; o `claude` digitado num terminal do leve também (Linux e macOS), menos com `-p` |
| `bin/` na raiz | entra no PATH dos terminais novos |

## Instalar e publicar

Uma extensão é instalada como qualquer plugin: no leve, Ctrl-A `g`, depois `a`, e o endereço git do repositório. Ela fica em `~/.config/leve/plugins/<nome>`. Para testar uma extensão local, copie a pasta para lá.

Para publicar, ponha a pasta num repositório git com o `leve.json` na raiz.

## Loja

A loja do leve (Ctrl-A `j`) lista as extensões da pasta [`loja/`](loja) do repositório do leve: cada subpasta é uma extensão, e o nome da subpasta é o nome com que ela é instalada. Para oferecer uma extensão na loja, mande um pull request acrescentando a pasta dela ali.

A instalação pela loja copia a pasta para `~/.config/leve/plugins/<nome>` (sem `.git` nem `target`). Executável compilado vai pronto dentro de `bin/`, e a regra de 1 MB vale do mesmo jeito.

A variável de ambiente `LEVE_LOJA` troca o repositório do catálogo por outro que tenha uma pasta `loja/` na raiz.

## O que o contrato 1 não cobre

Uma extensão não cria teclas novas e não roda sozinha: ela só age quando o usuário escolhe um comando, na lista ou pelo botão dele. Na tela do leve ela desenha só as telas descritas acima, com os tipos de item listados. Mudanças que quebrem extensões existentes virão num contrato 2, e o leve continuará dizendo qual contrato entende.
