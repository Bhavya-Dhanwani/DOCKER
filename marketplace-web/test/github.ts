import { createHash } from 'node:crypto';
import { createServer } from 'node:http';

/** A stand-in for GitHub. `github.who` is the account that "signs in"; /as/<login> changes it from a browser. */
export const github = { who: 'alice', commit: 'a'.repeat(40) };

const PEOPLE: Record<string, { id: number; created_at: string }> = {
  boss: { id: 1, created_at: '2015-01-01T00:00:00Z' },
  alice: { id: 2, created_at: '2019-01-01T00:00:00Z' },
  mallory: { id: 3, created_at: '2019-01-01T00:00:00Z' },
  ...Object.fromEntries([1, 2, 3, 4, 5].map((n) => [`r${n}`, { id: 10 + n, created_at: '2019-01-01T00:00:00Z' }])),
  newbie: { id: 4, created_at: new Date().toISOString() },
};
const challenges = new Map<string, string>();

const server = createServer(async (req, res) => {
  const url = new URL(req.url!, 'http://x');
  const send = (body: unknown, status = 200) => res.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(body));
  let raw = '';
  for await (const part of req) raw += part;
  if (url.pathname.startsWith('/as/')) return send((github.who = url.pathname.slice(4)));
  if (url.pathname === '/login/oauth/authorize') {
    const code = `${github.who}-${challenges.size}`;
    challenges.set(code, url.searchParams.get('code_challenge')!);
    const back = new URL(url.searchParams.get('redirect_uri')!);
    back.search = new URLSearchParams({ code, state: url.searchParams.get('state')! }).toString();
    return res.writeHead(302, { location: back.href }).end();
  }
  if (url.pathname === '/login/oauth/access_token') {
    const { code, code_verifier: v, client_secret: s } = JSON.parse(raw);
    const good = s === 'test-secret' && challenges.get(code) === createHash('sha256').update(v).digest('base64url');
    challenges.delete(code);
    return send(good ? { access_token: code.split('-')[0] } : { error: 'bad_verification_code' });
  }
  if (url.pathname === '/user') {
    const login = req.headers.authorization!.split(' ')[1]!;
    return send({ login, avatar_url: 'https://avatars.githubusercontent.com/u/9919?s=64', ...PEOPLE[login] });
  }
  const [, kind, owner = '', repo, what, ...rest] = url.pathname.split('/');
  if (kind === 'orgs') return res.writeHead(owner === 'team' && rest[0] === undefined && what === 'alice' ? 204 : 404).end();
  if (kind !== 'repos' || repo === 'nothing') return send({}, 404);
  if (!what) return send({ name: repo, private: repo === 'private', owner: { login: owner, type: owner === 'team' ? 'Organization' : 'User' } });
  if (what === 'commits') return rest[0] === 'nope' ? send({}, 422) : send({ sha: github.commit });
  if (what === 'contents') return rest[0] === 'web' ? send([]) : send({}, 404);
  send({}, 404);
});

export const start = (port: number) => new Promise<void>((done) => server.listen(port, '127.0.0.1', done));
export const stop = () => server.close();
