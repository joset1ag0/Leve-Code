# Temas do leve

A aparência da janela do leve vem de um arquivo no jeito do CSS. Não é CSS de navegador: é um formato pequeno, lido pelo próprio leve (`src/theme.rs`), com os mesmos blocos `nome { propriedade: valor; }`.

## Onde fica

Valem três arquivos, cada um por cima do anterior:

1. o tema padrão, embutido no leve: [`assets/tema.css`](assets/tema.css);
2. o seu, para todos os projetos: `~/.config/leve/tema.css`;
3. o do projeto: `.leve/tema.css`.

Você só escreve o que quer mudar. Salvou o arquivo, a janela se atualiza sozinha em até 5 segundos. O tema vale na janela própria; no modo terminal as cores são as do terminal.

## Componentes

| Nome | O que é |
|---|---|
| `janela` | fundo e texto de tudo; `linha` é a altura da linha |
| `barra` | faixa das abas, no topo |
| `rodape` | faixa de baixo |
| `lateral` | fundo da árvore de arquivos (com ele, some o traço que a separa) |
| `aba-terminal`, `aba-terminal:ativa` | abas de terminal e do Claude |
| `aba-arquivo`, `aba-arquivo:ativa` | abas de arquivo |
| `botao` | todo botão clicável |
| `botao:principal` | o botão em destaque da tela inicial (+ Claude) |
| `cartao`, `cartao:escolhido` | cartões da tela inicial e linha escolhida nos painéis |
| `campo` | campos de digitar |
| `painel` | painéis e formulários que abrem por cima |
| `destaque` | cor de destaque (aba da tela inicial, caminho, marca do campo ativo) |
| `apagado` | texto secundário |

## Propriedades

| Propriedade | Valor | Vale em |
|---|---|---|
| `fundo` | cor `#rrggbb` ou `#rgb` | todos |
| `texto` | cor | `janela`, `rodape`, abas, `botao`, `destaque`, `apagado` |
| `raio` | canto arredondado, em pixels (`6` ou `6px`) | `botao`, `cartao`, `campo`, `painel` |
| `linha` | altura da linha, de `1.0` a `2.0` | `janela` |

Variáveis: declare em `:root { --nome: #cor; }` e use com `var(--nome)`. Trocar uma variável do tema padrão (`--fundo`, `--superficie`, `--superficie-alta`, `--texto`, `--apagado`, `--destaque`, `--amarelo`) já muda todos os componentes que a usam.

O que o leve não entender, ele ignora, sem quebrar o resto.

## Componentes de extensões

Uma extensão pode trazer componentes próprios num `tema.css` na raiz dela e usá-los nas telas que desenha (veja "Telas" no [EXTENSOES.md](EXTENSOES.md)). Eles aceitam `fundo`, `texto` e `raio`, e o estado `:escolhido`. Para mudar um deles, repita o nome no seu `tema.css`.

## Exemplo: tema claro

```css
:root {
  --fundo: #f6f7f9;
  --fundo-fundo: #e6e8ec;
  --superficie: #ffffff;
  --superficie-alta: #dfe3ea;
  --texto: #1d2129;
  --apagado: #6b7280;
  --destaque: #2563eb;
}
botao { raio: 10; }
janela { linha: 1.35; }
```

## Pedindo para a IA

Numa aba do Claude dentro do leve, peça, por exemplo: "crie um tema roxo escuro em `.leve/tema.css`, seguindo o TEMAS.md". O arquivo é texto comum; a janela mostra o resultado assim que ele for salvo.
