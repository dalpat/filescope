import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const hooks = fileURLToPath(new URL('.', import.meta.url));
const env = {
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_'))),
  GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1', PATH: '/usr/bin:/bin',
};

function repository(t) {
  const cwd = mkdtempSync(join(tmpdir(), 'rex-commit-hook-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) => spawnSync('git', [
    '-c', `core.hooksPath=${hooks}`, '-c', 'commit.gpgsign=false',
    '-c', 'user.name=Hook Test', '-c', 'user.email=hook-test@example.invalid', ...args,
  ], { cwd, env, encoding: 'utf8', timeout: 10000 });
  const run = (...args) => {
    const result = git(...args);
    assert.equal(result.status, 0, result.stderr || String(result.error));
    return result.stdout;
  };
  const write = (name, lines, text = 'line') => writeFileSync(join(cwd, name), `${text}\n`.repeat(lines));
  const stage = () => run('add', '--all');
  const commit = () => run('commit', '--quiet', '-m', 'Test change');
  const blocked = () => {
    const head = run('rev-parse', 'HEAD');
    const staged = run('diff', '--cached', '--binary');
    const result = git('commit', '--quiet', '-m', 'Must be blocked');
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /Commit blocked: 301 changed lines/);
    assert.equal(run('rev-parse', 'HEAD'), head);
    assert.equal(run('diff', '--cached', '--binary'), staged);
  };
  run('init', '--quiet');
  run('commit', '--quiet', '--allow-empty', '-m', 'Test baseline');
  return { cwd, git, run, write, stage, commit, blocked };
}

test('300 additions pass through Git, including commits started in a subdirectory', t => {
  const repo = repository(t);
  repo.write('source.ts', 300);
  repo.stage();
  mkdirSync(join(repo.cwd, 'nested'));
  repo.run('-C', 'nested', 'commit', '--quiet', '-m', 'Exactly 300 lines');
  assert.equal(repo.run('show', 'HEAD:source.ts').split('\n').length - 1, 300);
});

test('301 additions block without changing HEAD or staging', t => {
  const repo = repository(t);
  repo.write('source.ts', 301);
  repo.stage();
  repo.blocked();
});

test('additions and deletions are summed rather than counted as net growth', t => {
  const repo = repository(t);
  repo.write('source.ts', 150, 'before');
  repo.stage(); repo.commit();
  repo.write('source.ts', 151, 'after');
  repo.stage(); repo.blocked();
});

test('301 deletions also block', t => {
  const repo = repository(t);
  repo.write('source.ts', 300);
  repo.stage(); repo.commit();
  repo.write('source.ts', 301);
  repo.stage(); repo.commit();
  rmSync(join(repo.cwd, 'source.ts'));
  repo.stage(); repo.blocked();
});

test('unstaged changes do not affect the staged version being committed', t => {
  const repo = repository(t);
  repo.write('source.ts', 1);
  repo.stage();
  repo.write('source.ts', 600);
  repo.commit();
  assert.equal(repo.run('show', 'HEAD:source.ts'), 'line\n');
  assert.equal(readFileSync(join(repo.cwd, 'source.ts'), 'utf8'), 'line\n'.repeat(600));
});

test('root package-lock.json and binary files have no counted text lines', t => {
  const repo = repository(t);
  repo.write('package-lock.json', 1500);
  writeFileSync(join(repo.cwd, 'image.bin'), Buffer.alloc(1024));
  repo.stage(); repo.commit();
  repo.write('package-lock.json', 2000);
  repo.write('source.ts', 301);
  repo.stage(); repo.blocked();
});

test('unusual filenames count correctly and pure renames add no changed lines', t => {
  const repo = repository(t);
  const name = 'spaces tabs\tand newlines\n.ts';
  repo.write(name, 300);
  repo.stage(); repo.commit();
  repo.run('mv', '--', name, 'renamed.ts');
  repo.commit();
  repo.write(name, 301);
  repo.stage(); repo.blocked();
});

test('Git failures block instead of being mistaken for an empty diff', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'rex-hook-no-git-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const result = spawnSync(join(hooks, 'pre-commit'), [], { cwd, env, encoding: 'utf8' });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /error:|fatal:/);
});
