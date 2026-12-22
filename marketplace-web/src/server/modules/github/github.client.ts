import 'server-only';
import { config } from '@/server/config';

export interface GithubUser {
  id: number;
  login: string;
  avatar_url: string;
  created_at: string;
}

interface GithubRepo {
  name: string;
  owner: { login: string; type: string };
  private: boolean;
}

/** The few questions we ask GitHub. */
export class GithubClient {
  /** The page where someone agrees to sign in. It asks for no permission: the public profile is enough. */
  signInUrl(state: string, challenge: string): string {
    const q = new URLSearchParams({ client_id: config.githubId, redirect_uri: `${config.site}/api/auth/callback`, state, code_challenge: challenge, code_challenge_method: 'S256' });
    return `${config.githubUrl}/login/oauth/authorize?${q}`;
  }

  /** Who came back from that page. The token is used once and forgotten. */
  async whoSignedIn(code: string, verifier: string): Promise<GithubUser | null> {
    const r = await fetch(`${config.githubUrl}/login/oauth/access_token`, {
      method: 'POST',
      headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
      body: JSON.stringify({ client_id: config.githubId, client_secret: config.githubSecret, code, redirect_uri: `${config.site}/api/auth/callback`, code_verifier: verifier }),
      signal: AbortSignal.timeout(10_000),
    });
    const { access_token: token } = (await r.json()) as { access_token?: string };
    if (!token) return null;
    const me = await fetch(`${config.githubApi}/user`, { headers: { Authorization: `Bearer ${token}`, 'User-Agent': 'sasta-docker-marketplace' }, signal: AbortSignal.timeout(10_000) });
    return me.ok ? ((await me.json()) as GithubUser) : null;
  }

  repo(owner: string, name: string): Promise<GithubRepo | null> {
    return this.get(`/repos/${owner}/${name}`);
  }

  /** The commit a branch, tag or commit stands for now. */
  async commit(owner: string, name: string, ref: string): Promise<string | null> {
    return (await this.get<{ sha: string }>(`/repos/${owner}/${name}/commits/${encodeURIComponent(ref)}`))?.sha ?? null;
  }

  async hasFolder(owner: string, name: string, dir: string, commit: string): Promise<boolean> {
    return Array.isArray(await this.get(`/repos/${owner}/${name}/contents/${dir.split('/').map(encodeURIComponent).join('/')}?ref=${commit}`));
  }

  async isPublicMember(org: string, login: string): Promise<boolean> {
    return (await this.call(`/orgs/${org}/public_members/${login}`)).status === 204;
  }

  /** Public data only, in the name of the app: 5000 questions an hour instead of 60. */
  private call(path: string): Promise<Response> {
    const app = Buffer.from(`${config.githubId}:${config.githubSecret}`).toString('base64');
    return fetch(config.githubApi + path, { headers: { Authorization: `Basic ${app}`, Accept: 'application/vnd.github+json', 'User-Agent': 'sasta-docker-marketplace' }, signal: AbortSignal.timeout(10_000), cache: 'no-store' });
  }

  private async get<T>(path: string): Promise<T | null> {
    const r = await this.call(path);
    if (r.ok) return (await r.json()) as T;
    if ([404, 409, 422].includes(r.status)) return null; // not there, empty, or no such commit
    throw new Error(`GitHub answered ${r.status} for ${path}`);
  }
}

export const github = new GithubClient();
