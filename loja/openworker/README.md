# openworker

Extensão do leve que abre um agente de código numa aba de terminal, usando o modelo por API. Serve para quem não quer usar o Claude Code. Ela não mexe no Claude Code: não traz plugin, hook nem comando no PATH, e as abas do Claude seguem iguais com ela instalada.

O agente é o do [OpenWorker harness SDK](https://github.com/andrewyng/openworker/tree/main/harness): lê, busca e edita arquivos do projeto, vê o git e roda comandos. Ele também recebe as ferramentas do MCP do leve (abrir arquivo e painel, cofre, memória, busca no projeto, extensões).

No leve, Ctrl-A `k` mostra o comando **OpenWorker: agente de código (API)**. O botão **openworker** da barra de abas abre o **OpenWorker: agente com modelo local**.

- **Enter** envia a mensagem.
- **/nova** começa outra conversa; **/sair** fecha.
- **Ctrl-C** interrompe o turno. Fora de um turno, fecha.
- O motor fecha o turno a cada 100 chamadas ao modelo. Quando isso acontece, o agente segue sozinho até terminar ou até o Ctrl-C.
- O agente executa sem pedir aprovação: lê, edita, roda comandos e usa as ferramentas do leve direto, mostrando cada ação na tela (`→ ferramenta argumentos`). Só as perguntas que ele mesmo faz chegam a você.
- Arquivos fora da pasta do projeto são recusados pelas ferramentas de arquivo. Os comandos de shell rodam com as suas permissões, sem sandbox e sem confirmação.

## Skills

O agente recebe as skills ligadas, as mesmas que o Claude Code vê: as de `.claude/skills` do projeto e as de `~/.claude/skills`, no formato comum de pasta com `SKILL.md`. Ele vê só o nome e a descrição de cada uma e carrega as instruções e os arquivos de apoio quando o pedido bate com a descrição.

O motor aceita até 32 skills por agente, cada `SKILL.md` com até 60 KB e até 128 arquivos de apoio. As do projeto entram primeiro; o comando avisa quais ficaram de fora. Para escolher, ponha os nomes em `OPENWORKER_SKILLS`, separados por vírgula.

## Memória e conversas

O agente tem memória própria por projeto: guarda e busca fatos com as ferramentas `memory_*` do motor, e o que guarda vale nas conversas seguintes daquele projeto.

Ao abrir, o comando oferece continuar a última conversa do projeto. Se as skills, as ferramentas ou as instruções mudaram desde então, o motor exige conversa nova e a oferta não aparece; a memória continua.

## A chave

A extensão usa a API da Anthropic, com a chave lida da variável `ANTHROPIC_API_KEY`. Guarde a chave no cofre do leve e marque o grupo com "Usar nas abas": a aba do comando nasce com ela no ambiente, sem gravar em arquivo.

| Variável | O que muda |
|---|---|
| `ANTHROPIC_API_KEY` | chave da API; obrigatória |
| `OPENWORKER_MODEL` | modelo; o padrão é `claude-fable-5-2` |
| `OPENWORKER_SKILLS` | nomes das skills que entram, separados por vírgula |
| `ANTHROPIC_BASE_URL` | outro endereço compatível com a API de mensagens da Anthropic |

### Modelo local, sem chave

O comando **OpenWorker: agente com modelo local** usa um servidor nesta máquina que fale Chat Completions (`/v1/chat/completions`), como llama.cpp, vLLM ou Ollama. Não precisa de chave nem de cofre: ele chama `http://127.0.0.1:8080/v1` e usa o modelo que o servidor estiver servindo. Outro endereço vai em `OPENWORKER_LOCAL_URL`, terminando em `/v1`; outro modelo, em `OPENWORKER_MODEL`.

## Uso de tokens

Cada chamada ao modelo fica registrada num SQLite, `~/.local/share/leve/openworker/uso.db`, tabela `usage`: data, projeto, conversa, provedor, modelo, tokens de entrada, de saída e de entrada em cache. Os números são os que o provedor informa; chamada sem número informado não é registrada. O comando **OpenWorker: ver uso de tokens** mostra os totais por dia, projeto e modelo. Precisa do Node 22.5 ou mais novo; em versão anterior o agente roda sem registrar.

## O que ela baixa e grava

Precisa do Node.js 20 ou mais novo e do `npm`. O motor do agente tem cerca de 35 MB e não cabe na extensão: na primeira vez o comando pergunta e baixa o pacote `@openworkerai/harness-sdk` (versão fixa, 0.1.0-beta.6) para `~/.local/share/leve/openworker`.

O estado fica em `~/.local/state/leve/openworker`, uma pasta por projeto: conversas, memória e a cópia das skills que o agente usa.

## Limites

- O SDK está em beta.
- Subagentes do motor ficam desligados: com o agente montado desta forma, criar um derruba o motor nesta versão.
- Com mais de um leve aberto no mesmo projeto, as ferramentas do leve falam com o leve em que o comando rodou por último.
