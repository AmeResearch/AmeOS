// SPDX-License-Identifier: BSD-2-Clause
// Tests for ameos/scripts/ame-term-idle and overlay parity.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const shell = process.env.AMEOS_SH || (process.platform === 'win32'
  ? path.join(process.env.ProgramFiles || 'C:\\Program Files', 'Git/bin/sh.exe')
  : 'sh');
const posix = v => process.platform === 'win32'
  ? v.replaceAll('\\', '/').replace(/^([A-Za-z]):/, (_, d) => `/${d.toLowerCase()}`)
  : v;

const scriptPath = path.join(source, 'scripts/ame-term-idle');
const overlayPath = path.join(source, 'overlay/usr/local/bin/ame-term-idle');
const script = posix(scriptPath);
let passed = 0;

function run(args, env = {}) {
  const fullEnv = { ...process.env, ...env };
  if (process.platform === 'win32') {
    fullEnv.PATH = `/mingw64/bin:/usr/bin:/bin:${fullEnv.PATH}`;
  }
  const result = spawnSync(shell, args, {
    cwd: path.dirname(source), encoding: 'utf8', timeout: 15000, env: fullEnv,
  });
  if (result.error) throw result.error;
  assert.equal(result.signal, null, `process interrupted: ${result.stderr}`);
  return result;
}

function check(name, fn) {
  fn();
  passed += 1;
  console.log(`ok ${passed} - ${name}`);
}

check('POSIX syntax, LF endings, and overlay parity for ame-term-idle', () => {
  const r = run(['-n', script]);
  assert.equal(r.status, 0, r.stderr);
  assert.equal(Buffer.compare(fs.readFileSync(scriptPath), fs.readFileSync(overlayPath)), 0,
    'overlay/usr/local/bin/ame-term-idle drifted from scripts/ame-term-idle');
  assert.doesNotMatch(fs.readFileSync(scriptPath, 'utf8'), /\r/);
});

check('stays silent below idle threshold and prints Teto prompt at/above threshold', () => {
  const quiet = run([script, '--idle-secs', '300', '--check-idle', '299', '--no-color']);
  assert.equal(quiet.status, 0, quiet.stderr);
  assert.equal(quiet.stdout, '');

  const idle = run([script, '--idle-secs', '300', '--check-idle', '300', '--no-color']);
  assert.equal(idle.status, 0, idle.stderr);
  assert.equal(idle.stdout.trim(), "do you listening to Teto's music?");
});

check('hook subcommand prints interactive shell integration snippet', () => {
  const r = run([script, 'hook']);
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /ame-term-idle --tty/);
});

check('rejects invalid numeric thresholds', () => {
  for (const args of [
    [script, '--idle-secs', '0'],
    [script, '--idle-secs', 'abc'],
    [script, '--check-idle', '-5'],
  ]) {
    const r = run(args);
    assert.notEqual(r.status, 0);
  }
});
