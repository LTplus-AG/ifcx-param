// The pinned action saves SDK messages as a JSON array, including the PR prompt
// and tool output. Only inspect error fields. Never log data or exceptions.
import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';

function classify(messages) {
  if (!Array.isArray(messages)) return 'unknown';
  const assistant = messages.findLast(m => m?.type === 'assistant');
  switch (assistant?.error) {
    case 'authentication_failed': return 'authentication';
    case 'billing_error': return 'billing';
    case 'rate_limit': return 'quota';
    case 'model_not_found': return 'model-unavailable';
    case 'server_error': return 'provider-error';
  }
  const result = messages.findLast(m => m?.type === 'result' && m.is_error === true);
  if (typeof result?.result === 'string' && result.result) return classifyText(result.result);
  if (Array.isArray(result?.errors)) {
    for (const error of result.errors) {
      if (typeof error !== 'string') continue;
      const category = classifyText(error);
      if (category !== 'unknown') return category;
    }
  }
  return 'unknown';
}

function classifyText(text) {
  const reason = text.slice(0, 2048);
  if (/invalid (api key|oauth token)|authentication_error|not logged in|oauth token (has )?expired/i.test(reason)) return 'authentication';
  if (/rate_limit_error|rate limit exceeded|usage limit|hit your .*limit|quota exceeded/i.test(reason)) return 'quota';
  if (/credit balance is too low|billing_error/i.test(reason)) return 'billing';
  if (/model .*?(not found|unavailable|does not exist)|not_found_error.*model|no access to (the )?model/i.test(reason)) return 'model-unavailable';
  return 'unknown';
}

function diagnostic() {
  try {
    const file = process.env.EXECUTION_FILE;
    if (!file || file !== join(process.env.RUNNER_TEMP, 'claude-execution-output.json')) return 'unknown';
    const stat = statSync(file);
    if (!stat.isFile() || stat.size > 8 * 1024 * 1024) return 'unknown';
    return classify(JSON.parse(readFileSync(file, 'utf8')));
  } catch {
    // Missing or malformed output must not expose paths or JSON excerpts.
    return 'unknown';
  }
}

console.log('Claude review failure category: ' + diagnostic());
