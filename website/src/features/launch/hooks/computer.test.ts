import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readAgent } from './computer.ts';

const WIN = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/140.0 Safari/537.36';
const MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/18.0 Safari/605.1.15';

test('each kind of computer gets its own system', () => {
  const kind = (ua: string, touches?: number) => { const a = readAgent(ua, touches); return [a.system, a.phone, a.arm]; };
  assert.deepEqual(kind(WIN, 10), [0, false, false]); // a touch laptop is still a laptop
  assert.deepEqual(kind(MAC), [1, false, false]);
  assert.deepEqual(kind('Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101 Firefox/140.0'), [2, false, false]);
  assert.deepEqual(kind('Mozilla/5.0 (X11; Linux aarch64) Gecko/20100101 Firefox/140.0'), [2, false, true]);
  assert.equal(readAgent(MAC, 5).phone, true); // an iPad
  assert.equal(readAgent('Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)').phone, true);
  assert.equal(readAgent('Mozilla/5.0 (Linux; Android 15; Pixel 9) Mobile').phone, true);
});
