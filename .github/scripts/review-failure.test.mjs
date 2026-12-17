import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('./review-failure.mjs', import.meta.url));
const secret = 'SYNTHETIC_PRIVATE_VALUE\n::warning::untrusted';
const failure = result => ({ type: 'result', is_error: true, result: result + secret });
const assistant = error => ({ type: 'assistant', error, message: { content: secret } });

for (const [name, input, expected] of [
  ['SDK authentication', [assistant('authentication_failed')], 'authentication'],
  ['SDK limit', [assistant('rate_limit')], 'quota'],
  ['SDK billing', [assistant('billing_error')], 'billing'],
  ['SDK server', [assistant('server_error')], 'provider-error'],
  ['expired', [failure('OAuth token has expired')], 'authentication'],
  ['quota', [failure("You've hit your limit")], 'quota'],
  ['balance', [failure('Credit balance is too low')], 'billing'],
  ['SDK missing model', [assistant('model_not_found'), { type: 'result', is_error: true }], 'model-unavailable'],
  ['errors only', [{ type: 'result', is_error: true, errors: [secret, 'model abc unavailable ' + secret] }], 'model-unavailable'],
  ['ignore malformed errors', [{ type: 'result', is_error: true, errors: [{ message: 'model abc unavailable' }, null] }], 'unknown'],
  ['missing model', [assistant('invalid_request'), failure('model abc not found')], 'model-unavailable'],
  ['untrusted fields', [assistant(secret), failure(secret)], 'unknown'],
  ['ignore prompt and tools', [{ type: 'user', message: 'invalid api key' + secret },
    { type: 'tool_result', result: 'usage limit' + secret, is_error: true }], 'unknown'],
  ['successful result', [{ type: 'result', result: 'invalid api key' + secret, is_error: false }], 'unknown'],
  ['wrong schema', { error: secret }, 'unknown'],
  ['invalid JSON', secret, 'unknown'],
  ['missing file', undefined, 'unknown'],
  ['wrong path', [assistant('rate_limit')], 'unknown'],
  ['oversized', [assistant('rate_limit'), 'x'.repeat(8 * 1024 * 1024)], 'unknown'],
]) {
  test(name, t => {
    const dir = mkdtempSync(join(tmpdir(), 'review-error-'));
    t.after(() => rmSync(dir, { recursive: true, force: true }));
    const file = join(dir, name === 'wrong path' ? 'unexpected' : 'claude-execution-output.json');
    if (input !== undefined) writeFileSync(file, typeof input === 'string' ? input : JSON.stringify(input));
    const run = spawnSync(process.execPath, [script], {
      encoding: 'utf8', env: { RUNNER_TEMP: dir, EXECUTION_FILE: file },
    });
    assert.equal(run.status, 0);
    assert.equal(run.stderr, '');
    assert.equal(run.stdout, 'Claude review failure category: ' + expected + '\n');
  });
}
