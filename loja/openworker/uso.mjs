#!/usr/bin/env node
// Registro de uso do agente: uma linha por chamada ao modelo, num SQLite em
// ~/.local/share/leve/openworker/uso.db. Rodado direto, mostra os totais.
import { mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

const dir = join(process.env.XDG_DATA_HOME || join(homedir(), '.local', 'share'), 'leve', 'openworker');

function open() {
  mkdirSync(dir, { recursive: true });
  const db = new DatabaseSync(join(dir, 'uso.db'));
  db.exec(`CREATE TABLE IF NOT EXISTS usage (
    id INTEGER PRIMARY KEY,
    at TEXT NOT NULL,
    project TEXT NOT NULL,
    session TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    input_tokens INTEGER NOT NULL,
    output_tokens INTEGER NOT NULL,
    cached_input_tokens INTEGER NOT NULL
  )`);
  return db;
}

/** Devolve a função que grava uma chamada. */
export function recorder() {
  const insert = open().prepare(`INSERT INTO usage
    (at, project, session, provider, model, input_tokens, output_tokens, cached_input_tokens)
    VALUES (?, ?, ?, ?, ?, ?, ?, ?)`);
  return (r) => insert.run(new Date().toISOString(), r.project, r.session, r.provider, r.model, r.input, r.output, r.cached);
}

if (process.argv[1] && import.meta.url.endsWith(process.argv[1].split('/').pop())) {
  const rows = open().prepare(`SELECT substr(at, 1, 10) AS day, project, provider, model, count(*) AS calls,
      sum(input_tokens) AS input, sum(output_tokens) AS output, sum(cached_input_tokens) AS cached
    FROM usage GROUP BY day, project, provider, model ORDER BY day DESC, input DESC LIMIT 200`).all();
  if (!rows.length) console.log('Nenhum uso registrado ainda.');
  for (const r of rows) {
    console.log(`${r.day}  ${r.model} (${r.provider})  ${r.project}`);
    console.log(`            ${r.calls} chamadas · entrada ${r.input} · saída ${r.output} · entrada em cache ${r.cached}`);
  }
  console.log(`\nBanco: ${join(dir, 'uso.db')}`);
}
