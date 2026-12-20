<p align="center"><img src="assets/banner.png" alt="Seriema correndo pelo cerrado, mascote do leve, deixando um rastro de terminal"></p>

# leve (leve code)

Editor de código leve e rápido, feito em Rust, com Claude Code embutido: terminal, assistente de IA com memória, cofre de segredos e servidor MCP num binário só. O mascote é a seriema, a ave corredora do cerrado.

**Apoie o projeto:** o leve é mantido por uma pessoa só. Quem quiser contribuir pode mandar um Pix para a chave aleatória `5c8b899b-0acb-46af-8da4-82e2e34fdfbd` ([mais sobre apoiar](#apoie-o-projeto)).

*leve code is a lightweight code editor and terminal written in Rust, with Claude Code built in: AI assistant with memory, secrets vault and MCP server in a single binary under 6 MB. Interface and docs in Brazilian Portuguese.*

Um binário único de menos de 6 MB, com janela própria, que junta árvore de pastas, abas de arquivo, vários terminais com memória, uma biblioteca de skills e plugins vindos do git. Feito para quem acha o VS Code pesado e trabalha com um agente no terminal.

```
 1:README.md  2:build  3:claude 1
▸ src                        │voce@pc:~/projeto/sub$ cargo test
▸ sub                        │running 12 tests
  README.md                  │test result: ok. 12 passed
                             │voce@pc:~/projeto/sub$
 Ctrl-A ? ajuda                                                     /home/voce/projeto
```

## O que faz

- **Janela própria**, escrita em Rust, com a fonte embutida: não depende de nenhum terminal instalado. Dentro de um terminal (ou por SSH), o mesmo `leve` roda ali mesmo.
- **Tela inicial** com as conversas recentes do Claude Code, de qualquer projeto, cada uma com um resumo que o próprio leve pede ao Claude e mantém em dia. Um clique continua a conversa.
- **Cofre de segredos:** senhas e chaves guardadas cifradas no seu computador, em grupos. O grupo escolhido entra como variáveis de ambiente nos terminais e no Claude, no lugar de um arquivo `.env`.
- **Mouse:** clique em aba, arquivo, pasta, lista e no texto; a roda rola; × fecha a aba e + abre um terminal. Todo painel tem botões e todo pedido de texto é um formulário com campos clicáveis.
- **MCP interno:** o Claude das abas opera o próprio leve por ferramentas: abre painéis e arquivos, grava segredos no cofre e instala extensões.
- **Árvore de pastas** na lateral: abrir, criar, renomear e apagar arquivos.
- **Abas de arquivo** com edição, salvar, busca e cores para as linguagens mais usadas.
- **Markdown formatado** para leitura e **imagens** (PNG, JPEG, GIF, WebP, BMP) direto no terminal.
- **Vários terminais**, cada um numa aba, com nome que você escolhe.
- **Memória:** ao abrir de novo na mesma pasta voltam as abas, os nomes, a pasta, o texto e os últimos comandos de cada terminal. Funciona mesmo depois de desligar o computador, porque o estado é salvo sozinho a cada 5 segundos.
- **Claude Code:** uma tecla abre o Claude numa aba. Cada aba guarda a conversa e a retoma na próxima vez. Da árvore, uma tecla manda o arquivo selecionado para o Claude como `@caminho`.
- **Agentes e rotinas:** crie agentes do Claude Code e rotinas (pedidos ou comandos que rodam quando você manda ou de tempos em tempos).
- **Biblioteca de skills:** um painel lista suas skills e liga ou desliga cada uma no projeto atual.
- **Plugins e extensões:** cole o endereço de um repositório git e ele é clonado e ligado ao ambiente. Extensões seguem um [contrato](EXTENSOES.md) e não passam de 1 MB.
- **Loja:** uma lista de extensões prontas, instaladas com uma tecla. Já traz uma para guardar links e uma de memória do projeto.

## Instalar

Linux e macOS, no terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/joset1ag0/Leve-Code/main/install.sh | sh
```

Windows, no PowerShell:

```powershell
irm https://raw.githubusercontent.com/joset1ag0/Leve-Code/main/install.ps1 | iex
```

O instalador baixa o binário pronto: em Linux x86_64 e no macOS (Apple Silicon ou Intel) para `~/.local/bin/leve`; no Windows x86_64 para `%LOCALAPPDATA%\leve\leve.exe`, e acrescenta essa pasta ao PATH do usuário. No Linux o binário precisa de glibc 2.31 ou mais nova (Ubuntu 20.04, Debian 11 e posteriores), e o instalador também põe o ícone no menu de aplicativos e na área de trabalho. No macOS ele cria o `~/Applications/leve.app`, que aparece no Spotlight e no Launchpad e abre o leve na janela própria. Para instalar sem o ícone, rode com `LEVE_SEM_ICONE=1`. Em outros sistemas o `install.sh` compila com o `cargo`, se o [Rust](https://rustup.rs) estiver instalado.

No macOS e no Windows o leve compila, mas ainda não foi usado de verdade (veja [Limites](#limites)).

### Compilar à mão

Precisa do [Rust](https://rustup.rs).

```bash
git clone https://github.com/joset1ag0/Leve-Code.git
cd Leve-Code
cargo build --release
cp target/release/leve ~/.local/bin/
```

Para servidores sem tela há um binário estático, só de terminal (cerca de 2,4 MB), que roda em qualquer Linux da mesma arquitetura. Ele está em cada versão publicada como `leve-x86_64-linux-terminal`, ou compile:

```bash
rustup target add x86_64-unknown-linux-musl
cargo build --release --no-default-features --target x86_64-unknown-linux-musl
```

Claude Code e Codex CLI são opcionais. Para usar cada um, instale o respectivo comando no PATH.

### Contas por aba

Na tela inicial, abra **contas** (Ctrl-A e depois Shift+C). A conta **Principal** de cada serviço usa o login atual. Selecione **Editar apelido** para chamá-la, por exemplo, de Pessoal. Clique em **Novo Claude** ou **Novo Codex**, informe um apelido como Trabalho e faça login na aba que abrir.

Quando houver mais de uma conta do serviço, cada aba nova pergunta qual usar. Um terminal comum pergunta pelos dois serviços que tiverem várias contas. Esc cancela a abertura. As abas abertas mantêm suas contas, inclusive ao restaurar o projeto.

Cada conta adicional usa uma pasta própria em `~/.config/leve/contas` no Linux. O Leve define `CLAUDE_CONFIG_DIR` ou `CODEX_HOME` para o processo da aba. O login fica a cargo do respectivo programa. A lista de conversas da tela inicial e os resumos continuam vinculados ao Claude principal.

Ao restaurar uma aba do Codex, o Leve abre o seletor de conversas do projeto com `codex resume`. No Unix, a aba recebe o MCP do Leve sem gravar alterações no arquivo de configuração do Codex.

## Usar

Pelo ícone, o leve abre na janela própria, na tela inicial. Pelo terminal:

```bash
leve              # roda no terminal atual, na pasta atual
leve ~/projeto    # outra pasta
leve --janela     # abre a janela própria
```

Na janela: arrastar o mouse seleciona e já copia, e dois cliques seguidos copiam o bloco de texto inteiro (as linhas vizinhas até uma linha em branco); um aviso "copiado" aparece ao lado do texto. No arquivo, os números das linhas não entram na cópia. Ctrl-V, o botão direito ou o botão "colar" no canto da barra de abas colam. Sem texto copiado, Ctrl-V vai para o programa do terminal, que é como o Claude cola imagem. Ctrl-C copia quando há texto selecionado. As abas de terminal são amarelas e as de arquivo, cinza. Ctrl `+`, Ctrl `-` e Ctrl `0` mudam o tamanho da letra. Rodando dentro de outro terminal, a seleção de texto é a dele, segurando Shift.

A barra de baixo mostra a versão do leve e quanta memória ele está usando (Ctrl-A `?` também mostra a versão). Numa aba do Claude, ela mostra o comando para continuar a mesma conversa fora do leve (`claude --resume <código>`).

```bash
leve            # abre na pasta atual
leve ~/projeto  # abre em outra pasta
```

Ctrl-A `w` (ou o botão "workspaces" da tela inicial) lista as pastas já usadas, da mais recente para a mais antiga, e aceita um caminho novo.

**Ctrl-A** é a tecla de comando. Depois dela:

| Tecla | Faz |
|---|---|
| `w` | trocar de workspace (a pasta do projeto) |
| `h` | tela inicial, com as conversas recentes |
| `l` | cofres de segredos |
| `j` | loja de extensões |
| `t` | novo terminal |
| `f` | trocar a cor da guia do terminal |
| `c` | nova aba do Claude Code |
| `C` (Shift + c) | cadastrar contas ou editar apelidos |
| `z` | Codex |
| `r` | renomear a sessão |
| `x` | fechar a aba |
| `n` / `p` | próxima aba / aba anterior |
| `1` a `9` | ir para a aba |
| `e` | alternar entre a árvore e a aba |
| `b` | mostrar ou esconder a árvore |
| `s` | biblioteca de skills |
| `g` | plugins e extensões |
| `a` | agentes |
| `o` | rotinas |
| `k` | comandos das extensões |
| `v` | Markdown: alternar entre ler e editar |
| `.` | rodar de novo o último comando do terminal |
| `m` | memória: o Claude resume onde você parou |
| `[` | rolar o terminal |
| `?` | ajuda |
| `q` | sair (tudo fica salvo) |
| `Ctrl-A` | manda Ctrl-A ao terminal |

**Na árvore:** setas movem, Enter abre o arquivo ou a pasta, seta para a esquerda fecha a pasta, `n` cria arquivo (ou pasta, terminando o nome com `/`), F2 renomeia, Delete apaga (pede confirmação e não vai para a lixeira), `a` manda o arquivo à aba ativa do Claude ou Codex (ou à última aberta se outra aba estiver ativa), `r` atualiza.

**No arquivo:** Ctrl-S salva, Ctrl-F busca (Enter com o campo vazio repete a última busca).

**Rolando o terminal:** setas e PgUp/PgDn movem, `g` vai ao topo, qualquer outra tecla volta ao fim.

## Tela inicial

Sem aba aberta, ou com Ctrl-A `h` (ou o ⌂ no começo da barra de abas), o leve mostra as últimas conversas do Claude Code de todos os projetos, lidas de `~/.claude/projects`. Cada cartão traz o título, a pasta, há quanto tempo foi e um resumo.

Setas escolhem e Enter (ou um clique) continua a conversa: o leve abre uma aba com `claude --resume <código>`. Se a conversa é de outra pasta, ele troca de workspace antes. `r` relê a lista; com a tela aberta ela se atualiza sozinha a cada 30 segundos.

O resumo é feito pelo próprio Claude Code, em segundo plano (`claude -p` com o modelo Haiku, sem ferramentas e sem gravar conversa nova), a partir do fim da conversa. Ele é refeito quando a conversa muda e fica parada por 2 minutos. Só as 8 conversas mais recentes ganham resumo; as outras mostram o último pedido. Cada resumo consome um pouco do seu plano do Claude. Os resumos ficam em `~/.local/state/leve/resumos`.

Quem abre o Claude por outro comando (um lançador próprio, como um `claude-local` que aponta para outro modelo) troca o comando de cada conversa no cartão dela: escolha a conversa, clique em "trocar comando" (ao lado de "arquivar") ou tecle `c`, escreva o comando e Enter guarda. Essa conversa passa a continuar com `<comando> --resume <código>`, a aba aberta assim guarda o comando para quando reiniciar, e o campo vazio volta a `claude`. As escolhas ficam em `~/.local/state/leve/comandos-conversas.tsv`.

Conversas disparadas por programa (`claude -p`, como as rotinas agendadas) não aparecem.

### Aparência (temas)

As cores, os cantos arredondados e a altura da linha da janela vêm de um arquivo no jeito do CSS. O padrão está em [`assets/tema.css`](assets/tema.css); o que você puser em `~/.config/leve/tema.css` (vale sempre) ou em `.leve/tema.css` (só no projeto) passa por cima, e a janela se atualiza sozinha em poucos segundos. Os componentes e as propriedades estão em [TEMAS.md](TEMAS.md). No modo terminal o tema não se aplica.

### Projetos em alta

Acima da lista há abas: "conversas" e os projetos que você mais abriu "hoje", "na semana", "no mês" e "no ano" (últimas 24 horas, 7, 30 e 365 dias). Conta uma abertura cada vez que o leve abre uma pasta, ao iniciar ou ao trocar de workspace. ← e → (ou `0` a `4`, ou um clique) trocam de aba; Enter ou um clique abre o projeto. As aberturas ficam em `~/.local/state/leve/aberturas.tsv`, só no seu computador.

### Buscar, arquivar e excluir conversas

O campo de busca (clique nele, ou `/`) procura em todas as conversas do Claude Code, não só nas recentes:

- **buscar** (Enter) acha por palavras, no texto inteiro de cada conversa. O índice é do próprio leve, em Rust: ignora acento e maiúscula, aceita o começo da palavra (`instal` acha "instalação"), dá mais peso a palavra rara e ao título, e só mostra conversas com todas as palavras (se nenhuma tiver todas, as que têm alguma). A primeira busca lê todas as conversas e pode levar alguns segundos; as seguintes são imediatas.
- **buscar com IA** (Tab) é para quando você lembra do assunto e não das palavras: o leve separa as conversas mais parecidas e o Claude escolhe, pelo título e pelo resumo, as que atendem ao pedido. Leva alguns segundos e usa a sua conta do Claude Code.

Esc limpa a busca. Na conversa escolhida aparecem dois botões:

- **arquivar** (`a`) tira a conversa da tela inicial sem mexer nela. "ver as arquivadas" (`v`) mostra essas conversas, e lá o botão vira "desarquivar".
- **excluir** (`d`, duas vezes) tira a conversa do Claude Code: o arquivo dela vai para `~/.local/state/leve/lixeira/`, de onde dá para devolver à mão. O leve não esvazia essa pasta.

## Cofre de segredos

Um cofre guarda senhas, chaves de API e outros segredos em um arquivo cifrado, em `~/.config/leve/cofres/<nome>.cofre`. Dentro dele os segredos ficam em **grupos** (por exemplo `producao` e `testes`), e cada segredo é uma variável: `API_KEY`, `DATABASE_URL`.

Ctrl-A `l` abre os cofres. São três painéis, um dentro do outro, e o título mostra onde você está (`Cofres › nome › grupo`). Cada painel tem os botões do que dá para fazer ali; a tecla de cada botão aparece ao lado dele.

| Painel | Botões |
|---|---|
| Cofres | Abrir (pede a senha) · Novo cofre · Trancar · Apagar |
| Grupos do cofre | Ver os segredos · Usar nas abas · Novo grupo · Apagar · Voltar |
| Segredos do grupo | Novo segredo · Trocar o valor · Mostrar ou esconder os valores · Apagar · Voltar |

Criar um cofre, um grupo ou um segredo abre um formulário: Tab ou um clique muda de campo, Enter ou o botão Confirmar grava, e um erro aparece no próprio formulário, sem perder o que foi digitado. Campos de senha e de valor ficam escondidos, com um botão para mostrar. Apagar pede o botão (ou `d`) duas vezes.

Senha esquecida não tem recuperação, como num KeePass: a senha não fica gravada em lugar nenhum. O formulário de senha tem o botão "Esqueci a senha", que só redefine: apaga tudo o que está naquele cofre e cria um vazio com a senha nova. Para confirmar, é preciso digitar o nome do cofre.

"Usar nas abas" marca o grupo com ●: é ele que entra como variáveis de ambiente.

O grupo em uso aparece no botão "segredos" da tela inicial. As abas de terminal e do Claude abertas depois disso, inclusive as conversas retomadas pela tela inicial e as abas dos comandos de extensão, nascem com os segredos do grupo como variáveis de ambiente. Uma aba que já estava rodando só recebe os segredos quando reiniciar. A escolha fica guardada por workspace e por aba, só com os nomes do cofre e do grupo; os valores nunca saem do cofre para o estado salvo.

O cofre fica aberto até fechar o leve. Ao reabrir, a aba que usa segredos espera a senha do cofre antes de iniciar (Esc abre sem eles).

A senha do cofre não é gravada em lugar nenhum. Dela sai a chave (Argon2id) que cifra o conteúdo (AES-256-GCM). **Senha esquecida não tem recuperação.**

Cuidados: um segredo entregue como variável de ambiente pode ser lido por qualquer programa daquela aba, inclusive pelo Claude. E o texto dos terminais é guardado para a próxima sessão: se você mandar imprimir um segredo (`echo $API_KEY`), ele fica no estado salvo.

## MCP interno

Cada aba do Claude Code aberta pelo leve sobe com um servidor MCP do próprio leve (`leve mcp`), então você pode pedir ao Claude coisas como "guarde esta chave no cofre, no grupo testes" ou "instale a extensão de links". O Claude Code pede a sua permissão antes de usar cada ferramenta, como faz com qualquer MCP.

| Ferramenta | O que faz |
|---|---|
| `leve_estado` | mostra projeto, abas, cofres, grupos, nomes dos segredos, extensões instaladas e as da loja |
| `leve_abrir_painel` | abre um painel na tela (início, cofres, loja, plugins, skills, agentes, rotinas, comandos, workspaces) |
| `leve_abrir_arquivo` | abre um arquivo do projeto numa aba |
| `leve_abrir_terminal` | abre uma aba nova no leve: terminal ou outra conversa do Claude |
| `leve_conectar` | religa as ferramentas depois que você as desligou |
| `cofre_pedir_senha` | abre na tela o formulário de senha de um cofre trancado, para você digitar |
| `cofre_criar_grupo` | cria um grupo num cofre aberto |
| `cofre_definir_segredo` | grava um segredo; só troca um que já existe se for pedido |
| `cofre_pedir_valor` | abre na tela o formulário do valor de uma chave: você digita, o agente não recebe |
| `cofre_rodar` | roda um comando com os segredos de um grupo no ambiente e devolve a saída sem os valores |
| `cofre_usar_grupo` | escolhe o grupo que as abas novas recebem |
| `loja_instalar` | instala uma extensão da loja, ou um repositório do GitHub |
| `skills_listar` | lista a biblioteca de skills: nome, categoria, descrição e estado no projeto |
| `skill_ler` | devolve o `SKILL.md` de uma skill |
| `skill_gravar` | cria uma skill na biblioteca, numa categoria se for dada; só troca uma que já existe se for pedido |
| `skill_ligar` | liga ou desliga no projeto uma skill, ou todas as de uma categoria |
| `projeto_buscar` | procura nos arquivos do projeto e devolve os mais relevantes, com as linhas que batem |
| `extensao_rodar` | roda um comando de uma extensão instalada (salvar um link, por exemplo) e devolve a saída |

Assim dá para trabalhar com chaves sem que elas passem pelo modelo: ao abrir um projeto que precisa de uma variável (um `.env`, um token), o agente cadastra o nome com `cofre_pedir_valor`, você digita o valor na tela, e ele usa com `cofre_rodar`, escrevendo o comando com `$NOME`. Na saída que volta para ele, cada valor aparece como `***NOME***`. Essa troca cobre o valor escrito tal como é; um comando que o transforme (em base64, por exemplo) escaparia dela, e o Claude Code pede a sua permissão a cada comando justamente para você ver o que vai rodar. Para o agente não alcançar os valores por outro caminho, não deixe um grupo "em uso" nas abas do Claude: o que entra como variável de ambiente da aba, o agente consegue ler.

A `projeto_buscar` é a busca do próprio leve, em Rust, com a mesma ordenação da busca das conversas: acha por palavras, sem ligar para acento ou maiúscula, valendo começo de palavra e os pedaços de nomes compostos (`store_install`, `storeInstall`), e respeita o `.gitignore`. O índice fica na memória e só relê o arquivo que mudou. Serve para o modelo saber onde olhar antes de abrir arquivos, gastando menos.

O que o agente não faz por essas ferramentas: ler o valor de um segredo, digitar a senha de um cofre, apagar cofre, grupo, segredo ou extensão. Um agente só alcança os segredos como qualquer programa da aba: pelas variáveis de ambiente do grupo em uso.

O servidor fala com o leve aberto por um soquete local que só o seu usuário acessa. Fora de uma aba do leve, `leve mcp` responde que o leve não está aberto. Só existe em Linux e macOS.

### Como a conversa se liga ao leve

Não há o que configurar. Ao abrir, o leve se cadastra sozinho no Claude Code (`claude mcp add --scope user leve`), então qualquer conversa enxerga as ferramentas: a aberta pelo leve e a de um `claude` digitado num terminal. Com um leve só aberto, a conversa acha esse; com mais de um, vale o que abriu a aba.

As ferramentas só respondem com um cofre aberto. Depois de ligar a máquina, a primeira chamada do agente faz o leve pedir a senha do cofre na tela; se não existe cofre, ele abre o formulário para criar um. A senha é digitada na tela, nunca na conversa. Com o cofre aberto, o leve grava nele a assinatura da ligação (grupo `leve-mcp`, chave `ASSINATURA`) e libera as ferramentas até ser fechado.

Ctrl-A `d` desliga as ferramentas (e liga de novo). Desligadas, o agente avisa e pergunta se você quer ligar; com o seu sim na conversa, ele mesmo religa.

Pedidos que têm a ver com a tela, como um terminal novo, o agente faz primeiro dentro do leve.

## Assistente com memória

Ctrl-A `i` (ou o botão "assistente" da tela inicial) abre o assistente do leve: uma aba do Claude Code com um papel fixo e com memória entre conversas. É um só por pasta de trabalho; se já está aberto, o atalho volta para ele.

A memória são anotações curtas, uma por linha, em dois arquivos de texto que qualquer editor abre: `.leve/memoria.md` na pasta do projeto e `~/.local/share/leve/memoria.md` para o que vale em todos os projetos. São os mesmos arquivos da extensão `memoria` (comando `leve-memoria`). Ao abrir, o assistente recebe as anotações; durante a conversa ele usa três ferramentas do MCP interno:

| Ferramenta | O que faz |
|---|---|
| `memoria_lembrar` | grava uma anotação, do projeto ou geral |
| `memoria_buscar` | procura por palavras, sem ligar para acento e valendo começo de palavra |
| `memoria_esquecer` | apaga a anotação que deixou de valer |

Ele lembra o que foi anotado, não tudo o que foi dito. Qualquer aba do Claude aberta pelo leve tem as mesmas ferramentas; a diferença do assistente é o papel, que manda anotar sem esperar pedido.

**Avisos automáticos.** Com a aba do assistente aberta, o leve conta a ele o que acontece no editor: arquivo salvo, comando digitado num terminal, processo de uma aba que terminou, extensão instalada. Os avisos vão juntos, de tempos em tempos, e só quando ele não está respondendo e você não está na aba dele. Cada aviso é uma mensagem a mais na conversa e gasta do seu plano; fechar a aba do assistente desliga os avisos.

**Quando acorda e quando dorme.** Ctrl-A `y` abre o formulário, que vale para a pasta de trabalho aberta:

| Campo | O que faz |
|---|---|
| Acorda a cada | intervalo mínimo entre dois despertares: `2m` (o padrão), `30m`, `1h`; vazio para nunca |
| Dorme entre | horário em que ele não acorda, como `22:00-07:00`; vazio para não dormir |
| Acordar também com o leve fechado | `sim` liga um temporizador do sistema que funciona sem o editor |

Com o leve fechado não há eventos do editor, então ele olha o git: os últimos commits e os arquivos mexidos. Se nada mudou desde o último despertar, não pergunta nada ao Claude e não gasta. Se mudou, o assistente anota na memória o que merecer e deixa um recado em `.leve/diario.md`, que ele mesmo lê na próxima vez que você abrir a aba. Nesse modo ele só tem as ferramentas de memória: não roda comando nem mexe em arquivo do projeto.

O temporizador é do systemd do usuário (`leve-assistente.timer`, em `~/.config/systemd/user`), chama `leve acordar` a cada minuto e só roda com a sua sessão aberta no computador. Só em Linux. A configuração fica em `~/.config/leve/assistente.json`.

## Acesso de outros agentes

Ctrl-A `u` abre o formulário que liga o MCP do assistente por HTTP, em `http://127.0.0.1:PORTA/mcp`, para um agente de fora do leve usar. Vem desligado. São três travas:

- **Token.** O leve gera um token e guarda no cofre que você indicar, no grupo `leve-mcp` (veja o valor em Ctrl-A `l`). Quem chama manda `Authorization: Bearer <token>`. Com o cofre trancado o acesso não responde: abrir o cofre com a senha é o que destrava.
- **Origens (CORS).** Páginas de navegador só chamam se a origem delas estiver na lista; `*` libera todas. Quem não é navegador não manda origem e passa só pelo token.
- **Pastas de trabalho.** O acesso só vale quando a pasta aberta no leve é uma das liberadas, ou está dentro de uma.

O servidor escuta só neste computador. De fora só existem quatro ferramentas: `assistente_perguntar` (pergunta ao assistente, que responde com a memória e pode anotar), `memoria_buscar`, `memoria_lembrar` e `leve_estado`. Nada de cofre, de rodar comando ou de apagar. Para ligar noutro Claude Code:

```sh
claude mcp add --transport http leve http://127.0.0.1:7333/mcp --header "Authorization: Bearer <token>"
```

## Memória das sessões

O estado de cada pasta fica em `~/.local/state/leve/<pasta>.json` (ou em `$XDG_STATE_HOME/leve`).

Os processos não sobrevivem a desligar o computador. O que volta é o terminal na mesma pasta, com o mesmo nome e o texto anterior acima de uma linha "sessão restaurada". O terminal só é iniciado de novo quando você abre a aba dele.

Cada terminal guarda os últimos 50 comandos digitados. Ao voltar, ele mostra os mais recentes, e Ctrl-A `.` roda o último de novo. O comando é lido da tela, não das teclas, então senha digitada sem eco nunca é guardada.

Ctrl-A `m` abre o Claude com os comandos e o fim da saída de cada terminal e pede um resumo de onde você parou.

Cada aba do Claude Code nasce com `claude --session-id <id>` e volta com `claude --resume <id>`.

## Arquivos, Markdown e imagens

Arquivos de código abrem com cores para comentário, texto, número e palavra-chave. Já vêm regras para Rust, Python, JavaScript/TypeScript, Go, C/C++, Java, Kotlin, C#, Swift, shell, Ruby, PHP, Lua, JSON, YAML, TOML, HTML, CSS e SQL. Para ensinar outra linguagem, ponha um arquivo em `~/.config/leve/langs/` no formato descrito em [EXTENSOES.md](EXTENSOES.md#linguagens).

Arquivo `.md` abre formatado para leitura; Ctrl-A `v` alterna para o texto e de volta.

Imagens são desenhadas com meios-blocos coloridos, então precisam de um terminal com cores de 24 bits. O detalhe é limitado pelo tamanho da janela.

## Agentes

Um agente é um arquivo em `.claude/agents/<nome>.md`, no formato do Claude Code. O painel (Ctrl-A `a`) lista os do projeto e os de `~/.claude/agents`. `n` cria um novo e abre para editar; Enter abre uma aba do Claude com aquele agente (`claude --agent <nome>`).

## Rotinas

Uma rotina é um arquivo em `.leve/rotinas/<nome>.md`: um pedido para o Claude, ou um comando, que roda quando você manda ou de tempos em tempos.

```
---
every: 30m
agent: revisor
---
Olhe os PRs abertos e me diga quais estão prontos para merge.
```

| Cabeçalho | O que faz |
|---|---|
| `every` | repete nesse intervalo enquanto o leve estiver aberto: `30s`, `5m`, `2h`, `1d` |
| `agent` | roda o pedido com esse agente |
| `command` | roda um comando de shell em vez de pedir ao Claude |

O painel (Ctrl-A `o`) lista as rotinas; Enter roda agora, `n` cria uma. Cada rotina tem a própria aba, e uma execução agendada não começa enquanto a anterior ainda está rodando.

Rotina agendada roda o Claude sem conversa (`claude -p`): ele responde e termina, e só usa as ferramentas que as permissões do projeto já liberam. Rodada à mão, abre a conversa normal.

## Skills

Uma skill é uma pasta com um arquivo `SKILL.md` (nome e descrição no cabeçalho, instruções no corpo), o formato comum que o Claude Code e outros agentes leem.

O painel (Ctrl-A `s`) lista as skills de três lugares:

- `~/.config/leve/skills`, onde o próprio painel cria skills novas com `n`;
- `~/.agents/skills`;
- os plugins instalados.

Espaço liga ou desliga a skill no projeto atual, criando ou removendo um link em `<projeto>/.claude/skills/<nome>`. Skills que já estão em `~/.claude/skills` aparecem marcadas com ∞, porque valem em todo projeto.

### Categorias

Na biblioteca do leve uma skill pode ficar dentro de uma pasta de categoria: `~/.config/leve/skills/<categoria>/<skill>/SKILL.md`. O formulário de skill nova pede o nome e, se quiser, a categoria; o painel mostra `categoria/nome`. A categoria é só a pasta: o `SKILL.md` não muda, e a skill continua servindo a qualquer agente. O nome da skill é único na biblioteca, em qualquer categoria, porque é ele que vira o link no projeto. Para mudar uma skill de categoria, mova a pasta dela.

Pelo MCP interno um agente faz o mesmo que o painel: `skills_listar`, `skill_ler`, `skill_gravar` (cria já com descrição e instruções) e `skill_ligar`, que também liga de uma vez todas as skills de uma categoria. Essas quatro funcionam sem o editor aberto (`leve mcp` com `LEVE_ROOT` apontando para o projeto), porque só mexem em arquivos.

## Plugins e extensões

Um plugin é um repositório git. No painel (Ctrl-A `g`), `a` pede o endereço (https ou ssh) e o clone roda numa aba de terminal, à vista, para que senha e erro apareçam.

O repositório fica em `~/.config/leve/plugins/<nome>` e entra no ambiente conforme o que traz:

| O repositório tem | O que acontece |
|---|---|
| pastas com `SKILL.md` | aparecem na biblioteca de skills |
| `.claude-plugin/plugin.json` | as abas do Claude sobem com `--plugin-dir` apontando para ele |
| pasta `bin/` na raiz | entra no PATH dos terminais novos |

No painel, `u` atualiza com `git pull`, Enter abre um terminal na pasta do plugin e `d` duas vezes apaga.

Uma **extensão** é um plugin com um arquivo `leve.json` na raiz. Além do que a tabela acima mostra, ela declara comandos (Ctrl-A `k`) e linguagens para o editor colorir. A regra: uma extensão não passa de 1 MB; a que passa, ou que tem o `leve.json` errado, é recusada inteira. O contrato está em [EXTENSOES.md](EXTENSOES.md) e há uma extensão de exemplo em [`exemplos/extensao-exemplo`](exemplos/extensao-exemplo).

Um plugin ou extensão é código de terceiros rodando nos seus terminais e no Claude. Adicione só repositório em que você confia.

## Loja

Ctrl-A `j` (ou o botão "loja" da tela inicial) abre a loja: as extensões que ficam na pasta [`loja/`](loja) deste repositório. Na primeira vez o leve baixa o catálogo com o git, numa aba à vista; depois é só abrir a loja de novo.

O botão "Instalar e usar" (Enter, ou dois cliques na extensão) instala a extensão e abre os comandos dela; numa já instalada, só abre os comandos. Depois eles ficam no botão "comandos" da tela inicial e em Ctrl-A `k`. "Atualizar esta" (`a`) troca pela versão do catálogo. "Atualizar o catálogo" (`u`) baixa a lista de novo. "Instalados" (`i`) leva ao painel de plugins, onde se remove (`d` duas vezes).

"Instalar do GitHub" (`g`) abre um formulário: cole o endereço de qualquer repositório do GitHub (a página, `github.com/dono/repo` ou só `dono/repo`) e ele é clonado numa aba, à vista, e entra no ambiente como qualquer plugin.

| Extensão | O que faz |
|---|---|
| [`links`](loja/links) | guarda links para ver depois: salvar, listar e abrir, pelo painel de comandos ou por `leve-link` no terminal |
| [`memoria`](loja/memoria) | memória do projeto: anotações em `.leve/memoria.md` que você e o Claude leem e escrevem com `leve-memoria` (escrita em Rust) |
| [`miniagente`](loja/miniagente) | reúne perguntas do Claude Code, escolhe Sim quando disponível e envia `continue` uma vez ao fim do turno |
| [`openworker`](loja/openworker) | agente de código numa aba de terminal, por API (OpenWorker), para quem não usa o Claude Code; recebe as ferramentas do MCP do leve |
| [`slack`](loja/slack) | lê as mensagens do Slack: conversas em que você está e as últimas de cada uma, com `leve-slack`; o token fica no cofre |

As extensões de links, memória e Slack trazem skills que podem ser ligadas em Ctrl-A `s`.

## Limites

- Não tem desfazer.
- A janela usa fontes embutidas (DejaVu Sans Mono e, nos títulos, DejaVu Sans ExtraLight): emoji e alguns símbolos raros não aparecem.
- No editor não há seleção com o teclado; copiar é arrastando o mouse ou com dois cliques no bloco.
- As cores vêm de regras simples (comentário, texto, número, palavra-chave); não é uma análise completa da linguagem.
- Arquivos de texto acima de 5 MB e binários que não são imagem não abrem; arquivo que não é UTF-8 abre somente para leitura.
- Rotinas agendadas só rodam com o leve aberto.
- Só foi usado de verdade em Linux x86_64. Para macOS e Windows há binário pronto, compilado a cada versão, mas ninguém usou lá ainda. No Windows ficam de fora o MCP interno, o assistente, a busca no projeto e o acesso de outros agentes.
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
| `src/syntax.rs` | cores das linguagens |
| `src/md.rs` | Markdown formatado |
| `src/img.rs` | imagens |
| `src/janela.rs` | janela própria: desenho das letras, teclado e mouse |
| `src/auto.rs` | agentes e rotinas |
| `src/skills.rs` | biblioteca de skills |
| `src/plugins.rs` | plugins, extensões e a loja |
| `src/state.rs` | estado salvo em disco |
| `src/home.rs` | tela inicial |
| `src/sessions.rs` | conversas recentes do Claude e os resumos |
| `src/vault.rs` | cofres de segredos |
| `src/panel.rs` | painéis de lista com botões e formulários |
| `src/screen.rs` | telas desenhadas por extensões |
| `src/theme.rs` | tema da janela e componentes |
| `src/mcp.rs` | MCP interno, para o Claude das abas operar o leve |
| `src/search.rs` | busca nos arquivos do projeto, para o modelo |
| `src/memory.rs` | memória e papel do assistente |
| `src/web.rs` | acesso de outros agentes ao MCP, por HTTP |

## Apoie o projeto

O leve é feito por uma pessoa só, no tempo livre. Se ele te ajuda e você quiser contribuir para manter o projeto, o Pix é:

```
5c8b899b-0acb-46af-8da4-82e2e34fdfbd
```

É uma chave aleatória: copie e cole no aplicativo do seu banco. Qualquer valor ajuda. Estrela no repositório, relato de erro e extensão nova para a loja também são contribuição.

## Licença

[MIT](LICENSE).

As fontes embutidas na janela são a DejaVu Sans Mono e a DejaVu Sans ExtraLight, distribuídas sob a licença própria delas, em [assets/DejaVu-LICENCA.txt](assets/DejaVu-LICENCA.txt).
