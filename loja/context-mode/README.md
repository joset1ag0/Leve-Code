# context-mode

Extensão do leve que liga e desliga o [Context Mode](https://github.com/mksglu/context-mode) no Claude Code. O Context Mode roda as ferramentas num sandbox local e guarda a saída num índice SQLite em `~/.context-mode`, para ela não encher o contexto da conversa.

No leve, Ctrl-A `k` mostra cinco comandos:

- **ativar neste projeto**: liga só na pasta aberta. Fica anotado em `.claude/settings.local.json` do projeto.
- **desativar neste projeto**
- **ativar em todos os projetos**: liga para o usuário inteiro, em `~/.claude/settings.json`.
- **desativar em todos os projetos**
- **ver o estado**: mostra se o Node serve e onde o Context Mode está ligado.

Vale para as conversas novas do Claude, dentro e fora do leve.

A extensão não traz o Context Mode: ela chama `claude plugin marketplace add mksglu/context-mode` e `claude plugin install context-mode@context-mode`, com o escopo `local` ou `user`. O código vem do GitHub na primeira ativação.

Requer o comando `claude` e o Node 24.15.0 ou mais novo no PATH. Com Node mais velho, o comando de ativar explica o que falta e, se o Node veio do repositório apt da NodeSource, oferece atualizar para o 24: mostra o que vai mudar, espera um Enter e o `sudo` pede a senha.
