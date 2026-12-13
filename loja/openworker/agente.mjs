// Agente de código do leve sobre o OpenWorker harness SDK: conversa numa aba de
// terminal, usa o modelo por API e executa sem pedir aprovação. O agente é um
// "coworker bundle" montado aqui, para ter as skills e a memória do motor.
// Subagentes ficam desligados: com este bundle, criar um derruba o motor 0.1.0-beta.6.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, dirname, isAbsolute, join, relative } from 'node:path';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';

const SDK = '@openworkerai/harness-sdk';
const SDK_VERSION = '0.1.0-beta.6';
const KEY = 'ANTHROPIC_API_KEY';

const root = process.env.LEVE_ROOT || process.cwd();
let model = process.env.OPENWORKER_MODEL || 'claude-fable-5-2';
const home = homedir();
const dataDir = join(process.env.XDG_DATA_HOME || join(home, '.local', 'share'), 'leve', 'openworker');
// O motor exige, para abrir, todo bundle que já teve conversa naquele estado:
// cada projeto tem o seu estado, com um bundle só.
const stateDir = join(process.env.XDG_STATE_HOME || join(home, '.local', 'state'), 'leve', 'openworker',
  createHash('sha256').update(root).digest('hex').slice(0, 16));

const dim = (text) => `\x1b[2m${text}\x1b[0m`;
const bold = (text) => `\x1b[1m${text}\x1b[0m`;
const red = (text) => `\x1b[31m${text}\x1b[0m`;

const rl = createInterface({ input: process.stdin, output: process.stdout });
let closed = false;
rl.on('close', () => { closed = true; });

// Devolve null quando a entrada fecha (Ctrl-D ou aba fechada).
function ask(question) {
  if (closed) return Promise.resolve(null);
  return new Promise((resolve) => {
    const onClose = () => resolve(null);
    rl.once('close', onClose);
    rl.question(question, (answer) => {
      rl.off('close', onClose);
      resolve(answer.trim());
    });
  });
}

function fail(message) {
  console.error(red(message));
  rl.close();
  process.exit(1);
}

async function loadSdk() {
  const pkg = join(dataDir, 'node_modules', SDK, 'package.json');
  const installed = existsSync(pkg) && JSON.parse(readFileSync(pkg, 'utf8')).version === SDK_VERSION;
  if (!installed) {
    console.log(`O motor do OpenWorker (${SDK} ${SDK_VERSION}, cerca de 35 MB) ainda não está nesta máquina.`);
    const answer = await ask(`Baixar com o npm para ${dataDir}? [s/N] `);
    if (answer?.toLowerCase() !== 's') fail('Sem o motor o agente não roda.');
    mkdirSync(dataDir, { recursive: true });
    writeFileSync(join(dataDir, 'package.json'), '{"private":true}\n');
    const npm = spawnSync('npm', ['install', '--no-audit', '--no-fund', `${SDK}@${SDK_VERSION}`],
      { cwd: dataDir, stdio: 'inherit' });
    if (npm.status !== 0) fail('O npm não conseguiu instalar o motor.');
  }
  return import(pathToFileURL(join(dataDir, 'node_modules', SDK, 'dist', 'index.js')).href);
}

function findLeve() {
  for (const dir of (process.env.PATH || '').split(delimiter)) {
    if (dir && existsSync(join(dir, 'leve'))) return join(dir, 'leve');
  }
  return null;
}

// Pergunta ao `leve mcp` quais ferramentas ele tem; lista vazia se não der.
function leveTools(leve) {
  const input = [
    { jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-03-26', capabilities: {}, clientInfo: { name: 'leve-openworker', version: '1' } } },
    { jsonrpc: '2.0', method: 'notifications/initialized' },
    { jsonrpc: '2.0', id: 2, method: 'tools/list' },
  ].map((message) => JSON.stringify(message)).join('\n') + '\n';
  const out = spawnSync(leve, ['mcp'], { input, encoding: 'utf8', timeout: 5000 });
  for (const line of (out.stdout || '').split('\n')) {
    try {
      const message = JSON.parse(line);
      if (message.id === 2) return message.result.tools.map((tool) => tool.name);
    } catch { /* linha que não é JSON */ }
  }
  return [];
}

const MAX_SKILLS = 32;

// Lê o nome e a descrição de um SKILL.md; o motor só aceita esses dois campos
// (mais alguns opcionais), então o cabeçalho é reescrito na cópia.
function parseSkill(text) {
  const match = /^---\r?\n([\s\S]*?)\r?\n---\r?\n?([\s\S]*)$/.exec(text);
  if (!match) return null;
  const lines = match[1].split(/\r?\n/);
  const at = lines.findIndex((line) => line.startsWith('description:'));
  if (at < 0) return null;
  const first = lines[at].slice('description:'.length).trim();
  const parts = /^[>|][+-]?$/.test(first) ? [] : [first];
  for (let i = at + 1; i < lines.length && /^\s+\S/.test(lines[i]); i++) parts.push(lines[i].trim());
  let description = parts.join(' ').trim();
  if (/^(["']).*\1$/.test(description)) description = description.slice(1, -1);
  while (Buffer.byteLength(description) > 1024) description = description.slice(0, -1);
  const body = match[2].trim();
  return description && body ? { description, body } : null;
}

// Arquivos de apoio de uma skill, dentro dos limites do motor; null se passar deles.
function skillFiles(dir, base = '', depth = 0, out = []) {
  if (depth > 8) return null;
  for (const name of readdirSync(dir).sort()) {
    const rel = base ? `${base}/${name}` : name;
    const stat = statSync(join(dir, name));
    if (stat.isDirectory()) {
      if (!skillFiles(join(dir, name), rel, depth + 1, out)) return null;
    } else if (rel !== 'SKILL.md') {
      if (!stat.isFile() || stat.size > 8 * 1024 * 1024 || /[\\\x00-\x1f]/.test(rel) || rel.length > 512) return null;
      out.push({ rel, size: stat.size, mtime: stat.mtimeMs });
      if (out.length > 128) return null;
    }
  }
  return out;
}

// As skills ligadas, como o Claude Code as vê: as do projeto e as de ~/.claude/skills.
// OPENWORKER_SKILLS (nomes separados por vírgula) escolhe quais entram.
function collectSkills() {
  const wanted = process.env.OPENWORKER_SKILLS?.split(',').map((name) => name.trim()).filter(Boolean);
  const found = new Map();
  const refused = [];
  for (const source of [join(root, '.claude', 'skills'), join(home, '.claude', 'skills')]) {
    if (!existsSync(source)) continue;
    for (const name of readdirSync(source).sort()) {
      if (found.has(name) || (wanted && !wanted.includes(name))) continue;
      const dir = join(source, name);
      try {
        if (!existsSync(join(dir, 'SKILL.md'))) continue;
        const text = readFileSync(join(dir, 'SKILL.md'), 'utf8');
        const parsed = parseSkill(text);
        const files = skillFiles(dir);
        const valid = /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,63}$/.test(name) && !name.includes('..');
        if (!valid || !parsed || !files || Buffer.byteLength(text) > 60000) refused.push(name);
        else found.set(name, { name, dir, files, ...parsed });
      } catch {
        refused.push(name);
      }
    }
  }
  const all = [...found.values()];
  return { skills: all.slice(0, MAX_SKILLS), left: all.slice(MAX_SKILLS).map((skill) => skill.name), refused };
}

// Monta o bundle do agente, sempre com o mesmo nome. Quando o conteúdo muda
// (skills, ferramentas, instruções) o bundle é regravado, e o motor passa a
// exigir conversa nova: o resumo devolvido diz se a anterior ainda vale.
function buildBundle(instructions, tools, skills) {
  const manifest = {
    schema_version: 1,
    id: 'leve',
    name: 'leve',
    version: '1',
    requires_folder: true,
    skills: skills.map((skill) => skill.name),
    planning: true,
    memory: true,
    // Sem escopo a memória valeria só dentro de uma conversa; com ele, vale no projeto.
    memory_scope: 'leve',
  };
  const hash = createHash('sha256').update(JSON.stringify([manifest, instructions, tools]));
  for (const skill of skills) hash.update(JSON.stringify([skill.name, skill.description, skill.body, skill.files]));
  const digest = hash.digest('hex');
  const dir = join(stateDir, 'bundle');
  const mark = join(stateDir, 'bundle.sha256');
  if (!existsSync(mark) || readFileSync(mark, 'utf8') !== digest) {
    rmSync(mark, { force: true });
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(join(dir, 'coworker'), { recursive: true });
    writeFileSync(join(dir, 'coworker', 'manifest.md'), `---\n${JSON.stringify(manifest, null, 2)}\n---\n${instructions}\n`);
    for (const skill of skills) {
      const target = join(dir, 'coworker', 'skills', skill.name);
      mkdirSync(target, { recursive: true });
      writeFileSync(join(target, 'SKILL.md'), `---\nname: ${skill.name}\ndescription: ${JSON.stringify(skill.description)}\n---\n${skill.body}\n`);
      for (const file of skill.files) {
        mkdirSync(dirname(join(target, file.rel)), { recursive: true });
        copyFileSync(join(skill.dir, file.rel), join(target, file.rel));
      }
    }
    writeFileSync(join(dir, 'tools.json'), JSON.stringify({ tools, version: 3 }));
    writeFileSync(mark, digest);
  }
  return { id: manifest.id, dir, digest };
}

function show(value) {
  const text = typeof value === 'string' ? value : JSON.stringify(value);
  return text.length > 300 ? `${text.slice(0, 300)}…` : text;
}

// Aprovações são dadas sem perguntar, por escolha de quem usa a extensão; só as
// perguntas do agente e as paradas de segurança do motor chegam à pessoa.
async function decide(session, pending) {
  if (pending.kind === 'approval') {
    // Uma a uma: o motor não aceita aprovação "para a conversa" em toda ferramenta.
    await session.respond(pending, { decision: 'once' });
    return true;
  }
  if (pending.kind === 'question') {
    console.log(`\n${bold(pending.question)}`);
    pending.options.forEach((option, index) => console.log(`  ${index + 1}. ${option}`));
    const answer = await ask('resposta> ');
    const chosen = pending.options[Number(answer) - 1];
    await session.respond(pending, { answer: chosen ?? answer ?? '' });
    return true;
  }
  console.log(red(`\nParado pela verificação de segurança do motor (${pending.code}).`));
  return false;
}

// Um turno: mostra o texto e as ferramentas, e resolve cada pausa na mesma submissão.
async function turn(session, text) {
  let stream = (await session.send(text, { output: { reasoning: true } })).events();
  let wrote = false;
  for (;;) {
    for await (const item of stream) {
      const summary = item.summary;
      if (!summary) continue;
      if (summary.type === 'assistant_delta') {
        process.stdout.write(summary.text);
        wrote = true;
      } else if (summary.type === 'reasoning_delta') {
        process.stdout.write(dim(summary.text));
      } else if (summary.type === 'model_usage') {
        record?.({
          project: root, session: session.reference().session_id, provider: localUrl ? 'local' : 'anthropic', model,
          input: summary.inputTokens, output: summary.outputTokens, cached: summary.cachedInputTokens,
        });
      } else if (summary.type === 'tool_started') {
        console.log(dim(`\n→ ${summary.tool} ${show(summary.arguments ?? '')}`));
      } else if (summary.type === 'model_attempt_finished' && summary.status === 'failed') {
        console.log(dim('\n(a resposta do modelo falhou; o texto acima desta linha não vale)'));
      }
    }
    const result = await stream.result();
    if (result.status === 'completed' && result.limitReached) {
      // O motor fecha o turno ao bater o limite por turno; o agente segue sozinho.
      console.log(dim(`\n(limite do motor por turno, ${result.limitReached.reason}: seguindo sozinho; Ctrl-C para)`));
      stream = (await session.send('continue', { output: { reasoning: true } })).events();
      wrote = false;
      continue;
    }
    if (result.status !== 'interrupted') {
      if (result.status === 'completed' && !wrote && result.finalOutput) process.stdout.write(result.finalOutput);
      if (result.status !== 'completed') {
        const cause = result.failure || result.providerError?.category || result.limitReached?.reason || '';
        console.log(red(`\nO turno terminou como "${result.status}". ${cause}`));
      }
      process.stdout.write('\n');
      return;
    }
    for (const pending of result.interruptions) {
      if (!(await decide(session, pending))) return;
    }
    stream = await session.resumeStreamed(stream.checkpoint());
  }
}

if (Number(process.versions.node.split('.')[0]) < 20) fail('O agente precisa do Node.js 20 ou mais novo.');
// O motor recusa um projeto que contenha o estado ou o próprio motor (caso da pasta pessoal).
for (const dir of [dataDir, stateDir]) {
  const rel = relative(root, dir);
  if (!rel.startsWith('..') && !isAbsolute(rel)) {
    fail(`O agente não abre em ${root}: essa pasta contém os arquivos do próprio agente (${dir}). Abra o leve na pasta de um projeto e rode o comando de novo.`);
  }
}
// Modelo local (OPENWORKER_LOCAL_URL, terminando em /v1): fala Chat Completions, sem
// chave; sem OPENWORKER_MODEL, o modelo é o que o servidor estiver servindo.
const localUrl = process.env.OPENWORKER_LOCAL_URL?.replace(/\/+$/, '');
if (localUrl && !process.env.OPENWORKER_MODEL) {
  const list = await fetch(`${localUrl}/models`).then((r) => r.json()).catch(() => null);
  model = list?.data?.[0]?.id || fail(`O servidor local não respondeu em ${localUrl}/models. Suba o modelo e rode de novo.`);
}
if (!localUrl && !process.env[KEY]) {
  fail(`Falta a variável ${KEY}. Guarde a chave no cofre do leve (Ctrl-A l), marque o grupo com "Usar nas abas" e rode o comando de novo.`);
}

const { Harness, codingAgent } = await loadSdk();
const leve = findLeve();
const extra = leve ? leveTools(leve) : [];
if (!extra.length) console.log(dim('As ferramentas do leve não responderam; o agente segue só com as de código.'));

const preset = codingAgent('leve');
const instructions = `${preset.instructions}\n\nYou run inside the leve code editor, in a terminal tab. Before your first change in a project, read AGENTS.md or CLAUDE.md at the workspace root when present and follow the project rules in them. Answer in the language the user writes in.`;
const tools = [...preset.tools, ...extra.map((name) => `leve.${name}`)];
const { skills, left, refused } = collectSkills();
mkdirSync(stateDir, { recursive: true });
const bundle = buildBundle(instructions, tools, skills);

const mcpServers = [];
if (extra.length) {
  // O motor sobe o MCP com o ambiente limpo e não aceita que o programa mude
  // (nem o caminho, nem o conteúdo): o script é sempre o mesmo, e o soquete e
  // o caminho do leve desta abertura ficam num arquivo ao lado.
  const program = join(stateDir, 'leve-mcp.sh');
  writeFileSync(program, '#!/bin/sh\n{ read -r sock; read -r leve; } < "$0.conf"\n[ -n "$sock" ] && export LEVE_SOCK="$sock"\nexec "$leve" mcp\n', { mode: 0o700 });
  writeFileSync(`${program}.conf`, `${process.env.LEVE_SOCK || ''}\n${leve}\n`, { mode: 0o600 });
  mcpServers.push({ name: 'leve', transport: 'stdio', program, args: [] });
}

const harness = await Harness.start({
  stateDir: join(stateDir, 'motor'),
  sandbox: 'off',
  mcpServers,
  coworkers: [{ bundle: bundle.dir, model, provider: 'anthropic' }],
});
let running = false;
let session;
// Uso de tokens de cada chamada, num SQLite (precisa do Node 22.5 ou mais novo).
const record = await import('./uso.mjs').then((m) => m.recorder()).catch(() => null);
if (!record) console.log(dim('Sem registro de uso: o SQLite do Node não está disponível nesta versão.'));
rl.on('SIGINT', () => {
  if (running) session.cancel().catch(() => {});
  else rl.close();
});
// O endereço de um provedor não muda depois de gravado: outro endereço, outro nome.
const baseUrl = localUrl || process.env.ANTHROPIC_BASE_URL;
const provider = baseUrl ? `${localUrl ? 'Local' : 'Anthropic'}-${createHash('sha256').update(baseUrl).digest('hex').slice(0, 8)}` : 'Anthropic';
// A última conversa do projeto, para continuar na abertura seguinte.
const savedFile = join(stateDir, 'conversa.json');
const saved = existsSync(savedFile) ? JSON.parse(readFileSync(savedFile, 'utf8')) : null;
async function open(fresh) {
  if (!fresh && saved?.digest === bundle.digest) {
    const answer = await ask('Continuar a conversa anterior deste projeto? [S/n] ');
    if (answer !== null && answer.toLowerCase() !== 'n') {
      try {
        return await harness.resume(saved.reference);
      } catch {
        console.log(dim('Não deu para retomar a conversa anterior; começando outra.'));
      }
    }
  }
  const created = await harness.session(bundle.id, { workspace: root, model: { provider, name: model } });
  writeFileSync(savedFile, JSON.stringify({ digest: bundle.digest, reference: created.reference() }), { mode: 0o600 });
  return created;
}
try {
  await harness.setModelProvider({
    name: provider,
    api: localUrl ? 'chat-completions' : 'anthropic',
    ...(baseUrl ? { baseUrl } : {}),
    ...(localUrl ? {} : { credentials: { apiKeyEnv: KEY, storage: 'memory' } }),
  });
  session = await open(false);

  console.log(`${bold('OpenWorker')} · ${model} · ${root}`);
  console.log(dim(`${skills.length} skills e memória deste projeto. Executa sem pedir aprovação.`));
  if (left.length) console.log(dim(`Skills que ficaram de fora (o motor aceita ${MAX_SKILLS}): ${left.join(', ')}. Escolha com OPENWORKER_SKILLS.`));
  if (refused.length) console.log(dim(`Skills fora dos limites do motor: ${refused.join(', ')}.`));
  console.log(dim('Enter envia. /nova começa outra conversa. Ctrl-C interrompe o turno; fora de um turno, ou com /sair, fecha.'));
  for (;;) {
    const text = await ask('\n> ');
    if (text === null || text === '/sair') break;
    if (!text) continue;
    if (text === '/nova') {
      session = await open(true);
      console.log(dim('Conversa nova.'));
      continue;
    }
    running = true;
    try {
      await turn(session, text);
    } catch (error) {
      console.log(red(`\nErro: ${error.message}`));
    } finally {
      running = false;
    }
  }
} finally {
  rl.close();
  await harness.shutdown();
}
