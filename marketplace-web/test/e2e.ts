/** The whole site against a real MongoDB and a stand-in for GitHub: MONGODB_URI=mongodb://localhost:27017 npm run e2e (after npm run build). STAY=1 leaves it running, to look at. */
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { MongoClient } from 'mongodb';
import * as gh from './github.ts';

const uri = process.env.MONGODB_URI ?? 'mongodb://localhost:27017';
const site = 'http://localhost:3111';
const name = 'marketplace-e2e';
const github = 'http://127.0.0.1:3112';

const mongo = await new MongoClient(uri).connect();
await mongo.db(name).dropDatabase();
await gh.start(3112);
const next = spawn(process.execPath, ['node_modules/next/dist/bin/next', 'start', '--port', '3111'], {
  stdio: ['ignore', 'inherit', 'inherit'],
  env: { ...process.env, MONGODB_URI: uri, MONGODB_DB: name, SITE_URL: site, GITHUB_CLIENT_ID: 'test', GITHUB_CLIENT_SECRET: 'test-secret', GITHUB_URL: github, GITHUB_API_URL: github, ADMIN_GITHUB_IDS: '1', ...(process.env.OFFICIAL_APPS_URL && { OFFICIAL_APPS_URL: process.env.OFFICIAL_APPS_URL }) },
});

class Browser {
  jar = new Map<string, string>();
  async go(path: string, init: RequestInit = {}) {
    const r = await fetch(path.startsWith('http') ? path : site + path, { redirect: 'manual', ...init, headers: { origin: site, cookie: [...this.jar].map((c) => c.join('=')).join('; '), ...init.headers } });
    for (const c of r.headers.getSetCookie()) {
      const [, k, v] = /^([^=]+)=([^;]*)/.exec(c)!;
      if (v && !/max-age=0|1970/i.test(c)) this.jar.set(k!, v);
      else this.jar.delete(k!);
    }
    return r;
  }
  async call(method: string, path: string, body?: unknown, status = 200) {
    const r = await this.go(`/api${path}`, { method, ...(body !== undefined && { body: JSON.stringify(body) }) });
    const answer = await r.json();
    assert.equal(r.status, status, `${method} ${path}: ${r.status} ${JSON.stringify(answer)}`);
    return answer;
  }
  async signIn(who: string, to = '/mine') {
    gh.github.who = who;
    const a = await this.go(`/api/auth/login?to=${encodeURIComponent(to)}`);
    const b = await this.go(a.headers.get('location')!);
    return (await this.go(b.headers.get('location')!)).headers.get('location');
  }
}

try {
  for (let i = 0; ; i++) {
    if (await fetch(`${site}/submit`).then((r) => r.ok, () => false)) break;
    assert.ok(i < 60, 'the site does not start');
    await new Promise((r) => setTimeout(r, 500));
  }
  const [boss, alice, mallory, newbie, nobody] = [new Browser(), new Browser(), new Browser(), new Browser(), new Browser()];

  // signing in
  assert.equal(await alice.signIn('alice'), `${site}/mine`);
  assert.equal(await boss.signIn('boss', 'https://evil.com'), `${site}/`);
  await mallory.signIn('mallory');
  await newbie.signIn('newbie');
  assert.equal((await alice.call('GET', '/me')).user.login, 'alice');
  assert.equal((await nobody.call('GET', '/me')).user, null);
  gh.github.who = 'alice';
  const begun = await nobody.go('/api/auth/login');
  const back = await nobody.go(begun.headers.get('location')!);
  assert.match((await new Browser().go(back.headers.get('location')!)).headers.get('location')!, /signin=failed/, 'someone else finishes a sign-in');

  // adding a project: listed at once
  const draft = { link: 'https://github.com/alice/todo', what: 'A list of things to do', note: 'Log in with demo / demo', open: 3000 };
  await nobody.call('POST', '/projects', { name: 'todo', ...draft }, 401);
  await newbie.call('POST', '/projects', { name: 'todo', ...draft }, 403);
  assert.equal((await alice.go('/api/projects', { method: 'POST', body: '{}', headers: { origin: 'https://evil.com' } })).status, 403);
  assert.equal((await alice.call('POST', '/projects', { name: 'Bad Name', ...draft }, 400)).field, 'name');
  for (const link of ['nonsense', 'alice/private', 'alice/nothing', 'alice/todo#nope', 'alice/todo#main:missing']) assert.equal((await alice.call('POST', '/projects', { name: 'todo', ...draft, link }, 400)).field, 'link', link);
  assert.match((await mallory.call('POST', '/projects', { name: 'stolen', ...draft }, 400)).error, /belongs to alice/);
  assert.match((await mallory.call('POST', '/projects', { name: 'stolen', ...draft, link: 'team/app' }, 400)).error, /belongs to team/);
  assert.equal((await alice.call('GET', '/names/todo')).problem, null);
  assert.equal((await alice.call('POST', '/projects', { name: 'todo', ...draft, link: 'alice/todo#:web' })).state, 'live');
  assert.match((await alice.call('GET', '/names/todo')).problem, /taken/);
  await mallory.call('POST', '/projects', { name: 'todo', ...draft, link: 'mallory/todo' }, 409);
  await alice.call('POST', '/projects', { name: 'team-app', ...draft, link: 'team/app#v1' });
  await mallory.call('POST', '/projects', { name: 'other', ...draft, link: 'mallory/other' });
  const list = await nobody.call('GET', '/v1/apps');
  assert.deepEqual(list.todo, { what: draft.what, by: 'alice', repo: 'alice/todo#:web', open: 3000, note: draft.note }, 'it follows the repository');
  assert.equal(list['team-app'].repo, 'team/app#v1');
  assert.match(await (await nobody.go('/')).text(), /docker try todo/);

  // only the owner and the admins may touch it
  for (const [m, p, b] of [['GET', '/admin/overview'], ['GET', '/admin/people'], ['GET', '/admin/log'], ['GET', '/admin/projects'], ['POST', '/admin/sync', {}], ['PATCH', '/admin/projects/todo', { do: 'lock' }], ['DELETE', '/admin/projects/todo'], ['PATCH', '/admin/overview', { open: false }]] as const) {
    await alice.call(m, p, b, 403);
    await nobody.call(m, p, b, 401);
  }
  await mallory.call('PUT', '/projects/todo', { ...draft, link: 'mallory/todo' }, 404);
  await mallory.call('DELETE', '/projects/todo', undefined, 404);
  await alice.call('PUT', '/projects/todo', { ...draft, link: 'alice/todo#main:web' });
  assert.equal((await nobody.call('GET', '/v1/apps')).todo.repo, 'alice/todo#main:web');

  // a lock freezes the code, and its owner cannot get around it
  await boss.call('PATCH', '/admin/projects/todo', { do: 'lock' });
  gh.github.commit = 'b'.repeat(40);
  assert.equal((await nobody.call('GET', '/v1/apps')).todo.repo, `alice/todo#${'a'.repeat(40)}:web`);
  await alice.call('PUT', '/projects/todo', draft, 403);
  await alice.call('DELETE', '/projects/todo', undefined, 403);
  await boss.call('PATCH', '/admin/projects/todo', { do: 'unlock' });
  assert.equal((await nobody.call('GET', '/v1/apps')).todo.repo, 'alice/todo#main:web');

  // five reports take it down; once settled, the same five cannot do it again
  await nobody.call('POST', '/projects/todo/report', { why: 'It is bad' }, 401);
  const readers = [1, 2, 3, 4, 5].map(() => new Browser());
  for (const [i, r] of readers.entries()) await r.signIn(`r${i + 1}`);
  await readers[0]!.call('POST', '/projects/todo/report', { why: '' }, 400);
  for (const r of readers.slice(0, 4)) await r.call('POST', '/projects/todo/report', { why: 'It mines coins' });
  await readers[0]!.call('POST', '/projects/todo/report', { why: 'It mines coins' }, 409);
  assert.ok((await nobody.call('GET', '/v1/apps')).todo);
  await readers[4]!.call('POST', '/projects/todo/report', { why: 'It mines coins' });
  assert.equal((await nobody.call('GET', '/v1/apps')).todo, undefined);
  await alice.call('DELETE', '/projects/todo', undefined, 403);
  const reported = await boss.call('GET', '/admin/projects?view=reported');
  assert.deepEqual([reported.length, reported[0].reports.length, reported[0].reports[0].why], [1, 5, 'It mines coins']);
  assert.deepEqual((await alice.call('GET', '/projects')).find((p: { name: string }) => p.name === 'todo').reports, [], 'the owner does not see who reported it');
  await boss.call('PATCH', '/admin/projects/todo', { do: 'show' });
  await readers[4]!.call('POST', '/projects/todo/report', { why: 'It mines coins' }, 409);
  assert.ok((await nobody.call('GET', '/v1/apps')).todo);

  // likes
  await nobody.call('PUT', '/projects/todo/like', undefined, 401);
  await newbie.call('PUT', '/projects/todo/like', undefined, 403);
  await alice.call('PUT', '/projects/no-such/like', undefined, 404);
  await Promise.all([1, 2, 3].map(() => alice.call('PUT', '/projects/todo/like')));
  assert.equal((await mallory.call('PUT', '/projects/todo/like')).likes, 2);
  assert.deepEqual((await alice.call('GET', '/me')).likes, ['todo']);
  assert.equal((await alice.call('DELETE', '/projects/todo/like')).likes, 1);

  // the admin's other buttons
  const synced = await boss.call('POST', '/admin/sync');
  assert.ok(synced.apps > 10, JSON.stringify(synced));
  await boss.call('PATCH', '/admin/projects/n8n', { do: 'feature', on: true });
  const home = await (await nobody.go('/')).text();
  assert.ok(home.indexOf('docker try n8n"') < home.indexOf('docker try todo'), 'our picks come first');
  assert.match(await (await nobody.go('/?sort=trending')).text(), /docker try todo/);
  assert.match(await (await nobody.go('/?q=THINGS')).text(), /docker try todo/);
  assert.match(await (await nobody.go('/?q=(%5B')).text(), /Nothing found/);
  await boss.call('PATCH', '/admin/projects/todo', { do: 'edit', what: 'Things to do, in a list', note: '', open: null });
  assert.deepEqual((await nobody.call('GET', '/v1/apps')).todo, { what: 'Things to do, in a list', by: 'alice', repo: 'alice/todo#main:web' });
  await boss.call('PATCH', '/admin/projects/todo', { do: 'hide' });
  assert.equal((await nobody.call('GET', '/v1/apps')).todo, undefined);
  assert.doesNotMatch(await (await nobody.go('/')).text(), /docker try todo/);
  await boss.call('PATCH', '/admin/projects/todo', { do: 'show' });
  await boss.call('PATCH', '/admin/overview', { open: false });
  await alice.call('POST', '/projects', { name: 'late', ...draft }, 403);
  await boss.call('PATCH', '/admin/overview', { open: true });

  // blocking
  const people = await boss.call('GET', '/admin/people?q=mal');
  assert.equal(people.length, 1);
  await boss.call('PATCH', `/admin/people/${people[0].id}`, { blocked: true });
  assert.equal((await mallory.call('GET', '/me')).user, null);
  assert.equal((await nobody.call('GET', '/v1/apps')).other, undefined, 'their projects are gone');
  assert.match((await mallory.signIn('mallory'))!, /signin=blocked/);
  assert.equal((await boss.call('GET', '/admin/projects?q=todo'))[0].likes, 0, 'their like is gone');
  const self = (await boss.call('GET', '/admin/people?q=boss'))[0];
  await boss.call('PATCH', `/admin/people/${self.id}`, { blocked: true }, 403);
  assert.ok((await boss.call('GET', '/admin/log')).length > 10);

  // leaving
  await alice.call('DELETE', '/projects/team-app');
  const session = new Map(alice.jar);
  await alice.call('POST', '/auth/logout');
  alice.jar = session;
  assert.equal((await alice.call('GET', '/me')).user, null, 'an old cookie is worth nothing');
  console.log('\nAll checks passed');
  if (process.env.STAY) await new Promise(() => {});
} finally {
  next.kill();
  gh.stop();
  await mongo.close();
}
