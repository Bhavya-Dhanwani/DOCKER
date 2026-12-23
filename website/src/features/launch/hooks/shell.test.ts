import assert from 'node:assert/strict';
import { test } from 'node:test';
import { exec, MAX, START } from './shell.ts';

const after = (...lines: string[]) => lines.reduce((r, l) => exec(l, r.machine), exec('', START));

test('run -d puts a container on the whale, a plain run does not', () => {
  assert.deepEqual(exec('docker run alpine echo hello', START), { out: ['hello'], machine: START, clear: undefined });
  const r = after('docker run -d --name web -p 8080:80 nginx:alpine');
  assert.deepEqual(r.machine.boxes, [{ name: 'web', image: 'nginx:alpine', ports: '0.0.0.0:8080->80/tcp', up: true }]);
  assert.match(r.out[0]!, /^[0-9a-f]{12}$/);
  assert.match(exec('docker run -d --name web nginx', r.machine).out[0]!, /already in use/);
});

test('a running container needs stopping before rm', () => {
  const r = after('docker run -d --name web nginx', 'docker rm web');
  assert.equal(r.machine.boxes.length, 1);
  assert.equal(exec('docker stop web && docker rm web', r.machine).machine.boxes.length, 0);
  assert.equal(exec('docker rm -f $(docker ps -aq)', r.machine).machine.boxes.length, 0);
});

test('compose and kubernetes come and go, without doubles', () => {
  assert.equal(after('docker compose up -d', 'docker compose up -d').machine.boxes.length, 3);
  assert.equal(after('docker compose up -d', 'docker compose down').machine.boxes.length, 0);
  assert.equal(after('docker kubernetes enable --nodes 3', 'docker kubernetes enable --nodes 2').machine.boxes.length, 2);
});

test('try puts one app on the whale, by name or repository', () => {
  assert.deepEqual(after('docker try n8n', 'docker try n8n').machine.boxes.map((b) => b.name), ['try-n8n']);
  assert.equal(exec('docker try https://github.com/docker/welcome-to-docker/', START).machine.boxes[0]!.name, 'try-welcome-to-docker');
  assert.equal(exec('docker try', START).machine.boxes.length, 0);
});

test('never more than fit, and nothing is lost when full', () => {
  const full = after(...Array.from({ length: MAX + 3 }, () => 'docker run -d nginx'));
  assert.equal(full.machine.boxes.length, MAX);
  assert.equal(new Set(full.machine.boxes.map((b) => b.name)).size, MAX);
  assert.match(full.out[0]!, /full/);
  const k = after('docker kubernetes enable --nodes 3', ...Array.from({ length: 7 }, () => 'docker run -d nginx'), 'docker kubernetes enable --nodes 9');
  assert.equal(k.machine.boxes.length, MAX);
});

test('nonsense is answered, not thrown', () => {
  for (const l of ['docker', 'ls', 'docker run', 'docker rm', 'docker compose', 'docker kubernetes enable --nodes x', '&&', 'docker desktop']) exec(l, START);
});
