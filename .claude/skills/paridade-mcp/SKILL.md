---
name: paridade-mcp
description: "Use sempre que mexer em algo que a pessoa faz pela tela do leve (painel, botão, tecla, formulário, comando): a mesma ação tem de existir no MCP interno, na mesma mudança."
---

# Paridade entre a tela e o MCP

Regra do projeto: **tudo o que a pessoa faz pela tela do leve um agente tem de conseguir fazer pelo MCP interno.** O leve vai rodar sem tela, numa instância, servindo um agente; o que só existe na tela não existe para ele.

## Quando vale

Ao criar, mudar ou remover qualquer ação da tela: item de painel, botão, tecla do Ctrl-A, formulário, comando. Vale também para mudança de nome ou de campo: a ferramenta do MCP acompanha.

## O que fazer, na mesma mudança

1. **Lógica fora da tela.** A ação mora numa função do módulo dela (`src/skills.rs`, `src/vault.rs`, `src/plugins.rs`...), que recebe a pasta do projeto e os dados e devolve `Result<String, String>`. O painel e o MCP chamam a mesma função. Não escreva a regra dentro do tratamento de tecla.
2. **Ferramenta em `src/mcp.rs`.** Acrescente em `tools()` o nome, a descrição (o agente escolhe por ela: diga o que faz e quando usar) e o esquema dos argumentos. Atenda em `ctl()`. Nomes em português, no padrão `<assunto>_<verbo>` (`skill_gravar`, `cofre_criar_grupo`).
3. **Sem editor.** Se a ação é só arquivo (não precisa de cofre aberto nem de tela), atenda também no trecho sem soquete de `forward()`, para funcionar com `LEVE_ROOT` e sem o leve aberto. As de skill fazem isso por `skills::tool`.
4. **Tela aberta mostra a mudança.** Depois de uma ferramenta que altera o que um painel lista, recarregue o painel se ele estiver na tela, como `ctl()` faz com `Mode::Skills`.
5. **Documentação.** Acrescente a ferramenta na tabela "MCP interno" do `README.md` e ajuste a seção do assunto.

## Limites que não mudam

- O agente nunca lê valor de segredo, não digita senha de cofre e não apaga cofre, grupo, segredo nem extensão. Ação da tela que faz isso fica só na tela; diga na resposta que ficou de fora e por quê.
- O acesso por HTTP (`src/web.rs`) tem a lista própria `TOOLS`, curta de propósito. Não acrescente nada nela sem a pessoa pedir.

## Conferir

```sh
cargo build
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | target/debug/leve mcp
```

A ferramenta nova aparece na lista. Para as que funcionam sem editor, chame com `tools/call`, `LEVE_ROOT` numa pasta de teste e `XDG_CONFIG_HOME` numa pasta vazia, e confira o arquivo que ela gravou.
