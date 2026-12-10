# Miniagente do Leve

Abra uma nova aba do Claude Code no Leve, ou digite `claude` num terminal novo do Leve. O miniagente usa os eventos da conversa e a ferramenta local `extensao_rodar` do MCP. No botão **miniagente** da barra de abas, ou em **Ctrl-A k → Perguntas do Claude Code**, você pode ver as últimas 50 perguntas e pausas do projeto, atualizar o painel e pausar ou ligar as respostas automáticas. As conversas aparecem pelos oito primeiros caracteres do identificador da sessão.

- Para perguntas de escolha única, o miniagente escolhe a opção escrita `Yes` ou `Sim`. Em um grupo, todas as perguntas precisam oferecer essa opção. As demais ficam na aba para você responder.
- Nos pedidos de permissão, ele confirma automaticamente a busca do MCP do Leve no projeto. As demais ferramentas pedem sua confirmação na aba. O painel registra apenas o nome da ferramenta.
- Ao fim de uma resposta, o miniagente envia `continue` pelo evento `Stop` do Claude. Isso retoma a mesma conversa uma vez por turno. Uma interrupção pelo teclado, uma falha de API ou uma tarefa em segundo plano fica a cargo do Claude.

Requer Python 3.9 ou posterior, o comando `leve` no PATH e o MCP local disponível (Linux ou macOS). Se o editor pedir para abrir o cofre, abra-o no Leve. Enquanto o MCP estiver indisponível, a conversa segue com as perguntas normais. O histórico fica em `$XDG_STATE_HOME/leve/miniagente` (por padrão, `~/.local/state/leve/miniagente`).
