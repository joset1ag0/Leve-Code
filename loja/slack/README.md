# slack

Extensão do leve que lê as mensagens do Slack. Só lê: não envia, não apaga e não marca nada como lido.

No leve, Ctrl-A `k` mostra três comandos: conferir a ligação, ver as conversas e ler uma conversa. Nos terminais do leve o mesmo vale pelo comando `leve-slack`:

```
leve-slack quem              # confere o token
leve-slack canais            # ou: leve-slack canais vendas
leve-slack ler geral         # as últimas 20 mensagens de #geral
leve-slack ler @maria 50     # as últimas 50 da conversa com Maria
```

Um canal aparece como `#nome` e uma conversa direta como `@pessoa`. Respostas dentro de uma thread não são mostradas: a mensagem só diz quantas respostas tem.

Precisa dos programas `curl` e `jq` instalados.

## O token

A extensão usa um token do Slack, lido da variável de ambiente `SLACK_TOKEN`. Ele não é gravado em arquivo: fica no cofre do leve.

1. Em <https://api.slack.com/apps>, crie um app (Create New App, From scratch) no seu workspace.
2. Em OAuth & Permissions, em **User Token Scopes**, acrescente: `channels:read`, `groups:read`, `im:read`, `mpim:read`, `channels:history`, `groups:history`, `im:history`, `mpim:history` e `users:read`.
3. Clique em Install to Workspace e copie o **User OAuth Token** (começa com `xoxp-`).
4. No leve, Ctrl-A `l`: num grupo do cofre, crie o segredo `SLACK_TOKEN` com esse valor e marque o grupo com "Usar nas abas".

Com o token de usuário a extensão lê o que você lê. Um token de bot (`xoxb-`) também serve, mas só enxerga os canais para os quais o app foi convidado.

As abas abertas depois de marcar o grupo, e os comandos de Ctrl-A `k`, nascem com o token. Sem grupo em uso, o comando avisa que falta o token.

## Cuidados

As mensagens lidas aparecem numa aba de terminal, e o texto dos terminais é guardado para a próxima sessão do leve. Os nomes das pessoas ficam em `~/.cache/leve/slack-usuarios.tsv`, para não perguntar ao Slack toda vez.

A skill `slack` (ligue em Ctrl-A `s`) ensina o Claude a ler as mensagens quando você pedir.
