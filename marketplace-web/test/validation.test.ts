import assert from 'node:assert/strict';
import { test } from 'node:test';
import { localPath } from '../src/server/modules/auth/path.ts';
import { aboutSchema, nameSchema, readLink } from '../src/server/modules/projects/project.validation.ts';

test('links', () => {
  const at = (owner: string, repo: string, ref: string | null = null, dir = '') => ({ owner, repo, ref, dir });
  assert.deepEqual(readLink('a/b'), at('a', 'b'));
  assert.deepEqual(readLink(' https://github.com/a/b.git '), at('a', 'b'));
  assert.deepEqual(readLink('git@github.com:a/b.git'), at('a', 'b'));
  assert.deepEqual(readLink('https://www.github.com/a/b/?tab=readme'), at('a', 'b'));
  assert.deepEqual(readLink('https://github.com/a/b/tree/main/apps/web'), at('a', 'b', 'main', 'apps/web'));
  assert.deepEqual(readLink('a/b#v1.2:web'), at('a', 'b', 'v1.2', 'web'));
  assert.deepEqual(readLink('a/b#:web'), at('a', 'b', null, 'web'));
  for (const bad of ['', 'a', 'https://gitlab.com/a/b', 'https://evil.com/github.com/a/b', 'a/b/issues', 'a/..', 'a/b#x:../../etc', 'a/b#-x', 'a/b#x:a//b', 'a/b/tree', "a/b#x:$(id)", 'a/b#x\n:y'])
    assert.equal(readLink(bad), null, bad);
});

test('names and texts', () => {
  for (const ok of ['my-app', 'n8n', 'ab']) assert.ok(nameSchema.safeParse(ok).success, ok);
  for (const bad of ['a', 'My-App', '-a', 'a-', 'a--b', 'a b', 'a/b', 'stop', 'search', 'x'.repeat(41)]) assert.ok(!nameSchema.safeParse(bad).success, bad);
  const about = (what: string) => aboutSchema.safeParse({ what, note: '', open: null }).success;
  assert.ok(about('A list of things to do'));
  assert.ok(!about('Clears the\u001b[2J screen'));
  assert.ok(!about('two lines\nof text'));
});

test('where to go after signing in', () => {
  assert.equal(localPath('/p/n8n?x=1'), '/p/n8n?x=1');
  for (const bad of [null, '', 'https://evil.com', '//evil.com', '/\\evil.com', '/a\\b', '/a\n']) assert.equal(localPath(bad), '/', String(bad));
});
