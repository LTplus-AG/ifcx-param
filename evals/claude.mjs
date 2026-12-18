/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Runs one task through the Claude Code CLI signed in on this machine, in a sandbox that holds the
// MCP server and nothing else of this repository. Linux with bubblewrap.
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { request } from 'node:https';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const NPM = fileURLToPath(new URL('../npm/', import.meta.url));
const SERVER = 'ifcx-param';
const PREFIX = `mcp__${SERVER}__`;
/** What the server needs of the package. The skill reaches the agent as its system prompt. */
const PACKAGE = ['index.js', 'package.json', 'pkg', 'server', 'tools'];

const API = 'api.anthropic.com';

const found = {};
const which = (name) => (found[name] ??= realpathSync(execFileSync('which', [name]).toString().trim()));

/** Writes the package to `dir`/package without the examples `heldOut`, and the bundle beside it. */
async function stage(dir, heldOut, bundle) {
  const to = join(dir, 'package');
  for (const name of PACKAGE) cpSync(join(NPM, name), join(to, name), { recursive: true });
  const data = join(to, 'pkg', 'tool-data.js');
  const { registry, examples } = await import(pathToFileURL(join(NPM, 'pkg', 'tool-data.js')));
  const kept = examples.filter((e) => !heldOut.includes(e.id));
  if (kept.length !== examples.length - heldOut.length) throw new Error(`not an example: ${heldOut.join(', ')}`);
  writeFileSync(data, `export const registry = ${JSON.stringify(registry)};\nexport const examples = ${JSON.stringify(kept)};\n`);
  mkdirSync(join(dir, 'bundle'));
  for (const { name, text } of bundle) writeFileSync(join(dir, 'bundle', name), text);
}

/**
 * Passes the CLI's Messages requests on and answers any other with 404, on a port of this machine.
 * The sandbox resolves the API's own name to nowhere, so this is its only way out. Otherwise the CLI
 * fetches the account's profile and, when that answer is early enough, writes the account's address
 * into the context of the session. Nothing is read or kept here.
 */
export async function messagesOnly() {
  const server = createServer((from, to) => {
    if (from.method !== 'POST' || !/^\/v1\/messages(\?|$)/.test(from.url)) {
      to.writeHead(404).end();
      return;
    }
    const on = request({ host: API, path: from.url, method: 'POST', headers: { ...from.headers, host: API } }, (answer) => {
      to.writeHead(answer.statusCode, answer.headers);
      answer.pipe(to);
    });
    on.on('error', () => to.destroy());
    to.on('close', () => on.destroy());
    from.pipe(on);
  });
  await new Promise((resolve) => { server.listen(0, '127.0.0.1', resolve); });
  return { url: `http://127.0.0.1:${server.address().port}`, close: () => { server.close(); server.closeAllConnections(); } };
}

/** The bubblewrap arguments: the system's programs, node, the CLI and its sign-in read-only, the
 * staged files, a fresh configuration directory and an empty folder to work in. */
function sandbox(dir, api) {
  const config = process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude');
  const readOnly = {
    '/usr': '/usr', '/node': dirname(dirname(which('node'))), '/claude': which('claude'),
    '/package': join(dir, 'package'), '/bundle': join(dir, 'bundle'), '/mcp.json': join(dir, 'mcp.json'),
    '/etc/hosts': join(dir, 'hosts'),
    ...Object.fromEntries(['/etc/resolv.conf', '/etc/nsswitch.conf', '/etc/ssl', '/etc/pki'].filter(existsSync).map((p) => [p, p])),
  };
  const env = {
    HOME: '/work', PATH: '/node/bin:/usr/bin', LANG: 'C.UTF-8', CLAUDE_CONFIG_DIR: '/config',
    ANTHROPIC_BASE_URL: api, CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
  };
  return [
    '--unshare-all', '--share-net', '--die-with-parent', '--clearenv',
    ...Object.entries(env).flatMap(([k, v]) => ['--setenv', k, v]),
    ...Object.entries(readOnly).flatMap(([to, from]) => ['--ro-bind', from, to]),
    ...['bin', 'lib', 'lib64'].flatMap((d) => ['--symlink', `usr/${d}`, `/${d}`]),
    '--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp', '--bind', join(dir, 'config'), '/config',
    '--ro-bind', join(config, '.credentials.json'), '/config/.credentials.json',
    '--dir', '/work', '--chdir', '/work',
  ];
}

/** Throws unless the session has the tools `names` of the server alone and no API key. */
function checkSession({ tools, mcp_servers: servers, skills, apiKeySource }, names) {
  if (tools.toSorted().join() !== names.map((n) => PREFIX + n).sort().join() || servers.length !== 1 || servers[0].status !== 'connected' || skills.length || apiKeySource !== 'none') {
    throw new Error(`the session is not the one to test: ${JSON.stringify({ tools, servers, skills, apiKeySource })}`);
  }
}

/** Throws unless the session's own record in `config` shows that the CLI added nothing of the
 * account to the context. `messagesOnly` is what prevents it; this is the check. */
function checkPrivate(config) {
  const projects = join(config, 'projects');
  const logs = existsSync(projects) ? readdirSync(projects, { recursive: true }).filter((f) => f.endsWith('.jsonl')) : [];
  const contexts = logs.flatMap((f) => readFileSync(join(projects, f), 'utf8').split('\n').filter((l) => l.includes('"session_context"')).map((l) => JSON.parse(l)));
  const given = contexts.map((c) => c.attachment?.context).filter((c) => c && Object.keys(c).length);
  if (!contexts.length || given.length) throw new Error('the session context is not known to be free of account details');
}

/** The reply, calls, tokens and time of the events of a `stream-json` session. */
export function readSession(events) {
  const calls = {};
  for (const e of events) {
    for (const part of (e.type === 'assistant' && e.message.content) || []) {
      if (part.type !== 'tool_use') continue;
      const name = part.name.replace(PREFIX, '');
      calls[name] = (calls[name] ?? 0) + 1;
    }
  }
  const end = events.findLast((e) => e.type === 'result');
  const usage = end?.usage ?? {};
  return {
    reply: end && !end.is_error ? end.result : undefined,
    ...((!end || end.is_error) && { error: end?.result ?? end?.subtype ?? 'no result' }),
    calls, turns: end?.num_turns ?? 0,
    tokens: {
      input: usage.input_tokens ?? 0, cacheWrite: usage.cache_creation_input_tokens ?? 0,
      cacheRead: usage.cache_read_input_tokens ?? 0, output: usage.output_tokens ?? 0,
    },
    seconds: Math.round((end?.duration_ms ?? 0) / 100) / 10,
  };
}

/** Whether a failed session means that no more can be started. */
export const isLimit = (error) => /usage limit|rate.?limit|limit reached|hit your .*limit|\b429\b|overloaded|credit/i.test(error ?? '');

/** The CLI's version. */
export const cliVersion = () => execFileSync(which('claude'), ['--version']).toString().trim();

/** Runs `prompt` with `system` as the system prompt and the server's `tools` by name, and resolves to what `readSession` gives and
 * the raw `events`. The process is stopped after `seconds`. */
export async function run({ prompt, heldOut = [] }, { system, tools, bundle, model, effort, seconds, api }) {
  const dir = mkdtempSync(join(tmpdir(), 'ifcx-eval-'));
  try {
    await stage(dir, heldOut, bundle);
    mkdirSync(join(dir, 'config'));
    writeFileSync(join(dir, 'mcp.json'), JSON.stringify({ mcpServers: { [SERVER]: { command: '/node/bin/node', args: ['/package/server/cli.js', '--bundle', '/bundle'] } } }));
    writeFileSync(join(dir, 'hosts'), `127.0.0.1 localhost\n127.0.0.2 ${API} platform.claude.com console.anthropic.com claude.ai\n`);
    const child = spawn('bwrap', [
      ...sandbox(dir, api), '/claude', '--print', '--model', model, '--effort', effort, '--system-prompt', system,
      '--tools', '', '--restricted', '--setting-sources', '', '--disable-slash-commands',
      '--strict-mcp-config', '--mcp-config', '/mcp.json', '--allowedTools', `mcp__${SERVER}`,
      '--output-format', 'stream-json', '--verbose',
    ], { stdio: ['pipe', 'pipe', 'pipe'] });
    child.stdin.end(prompt);
    const stop = setTimeout(() => child.kill('SIGKILL'), seconds * 1000);
    let out = '';
    let err = '';
    child.stdout.setEncoding('utf8').on('data', (d) => { out += d; });
    child.stderr.setEncoding('utf8').on('data', (d) => { err += d; });
    await new Promise((resolve, reject) => { child.on('error', reject).on('close', resolve); });
    clearTimeout(stop);
    const events = out.split('\n').flatMap((l) => { try { return [JSON.parse(l)]; } catch { return []; } });
    const init = events.find((e) => e.subtype === 'init');
    if (!init) throw new Error(`the CLI did not start: ${err.slice(0, 500)}`);
    checkSession(init, tools);
    checkPrivate(join(dir, 'config'));
    return { ...readSession(events), events };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
