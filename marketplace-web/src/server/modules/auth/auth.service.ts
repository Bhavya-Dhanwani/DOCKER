import 'server-only';
import { createHash, randomBytes } from 'node:crypto';
import { cookies } from 'next/headers';
import { ObjectId } from 'mongodb';
import { config } from '@/server/config';
import { database, type UserDoc } from '@/server/db';
import { github } from '@/server/modules/github/github.client';
import { localPath } from './path.ts';

const DAYS = 30;
const secure = process.env.NODE_ENV === 'production';
const SESSION = secure ? '__Host-session' : 'session';
const TRIP = secure ? '__Host-signin' : 'signin';

const hash = (s: string) => createHash('sha256').update(s).digest('hex');
const secret = () => randomBytes(32).toString('base64url');

/** Sign-in with GitHub, and the sessions that follow. */
export class AuthService {
  /** Start: remember what we sent along, so that nobody can finish a sign-in they did not start here. */
  async begin(to: string | null): Promise<string> {
    const [state, verifier] = [secret(), secret()];
    (await cookies()).set(TRIP, JSON.stringify({ state, verifier, to: localPath(to) }), { httpOnly: true, secure, sameSite: 'lax', path: '/', maxAge: 600 });
    return github.signInUrl(state, createHash('sha256').update(verifier).digest('base64url'));
  }

  /** Finish: returns the page to go to. */
  async finish(code: string | null, state: string | null): Promise<string> {
    const jar = await cookies();
    const raw = jar.get(TRIP)?.value;
    jar.delete({ name: TRIP, path: '/', secure });
    let trip: { state: string; verifier: string; to: string };
    try {
      trip = JSON.parse(raw ?? '');
    } catch {
      return '/?signin=failed';
    }
    if (!code || !state || state !== trip.state) return '/?signin=failed';
    const who = await github.whoSignedIn(code, trip.verifier);
    if (!who) return '/?signin=failed';

    const db = await database();
    const user = await db.users().findOneAndUpdate(
      { githubId: who.id },
      { $set: { login: who.login, avatar: who.avatar_url, githubSince: new Date(who.created_at) }, $setOnInsert: { _id: new ObjectId(), blocked: false, joined: new Date() } },
      { upsert: true, returnDocument: 'after' },
    );
    if (!user || user.blocked) return '/?signin=blocked';
    const token = secret();
    const expires = new Date(Date.now() + DAYS * 864e5);
    await db.sessions().insertOne({ _id: hash(token), user: user._id, expires });
    jar.set(SESSION, token, { httpOnly: true, secure, sameSite: 'lax', path: '/', expires });
    return localPath(trip.to);
  }

  async end(): Promise<void> {
    const jar = await cookies();
    const token = jar.get(SESSION)?.value;
    if (token) await (await database()).sessions().deleteOne({ _id: hash(token) });
    jar.delete({ name: SESSION, path: '/', secure });
  }

  /** Who is asking, if they signed in. */
  async user(): Promise<UserDoc | null> {
    const token = (await cookies()).get(SESSION)?.value;
    if (!token) return null;
    const db = await database();
    const session = await db.sessions().findOne({ _id: hash(token), expires: { $gt: new Date() } });
    return session && db.users().findOne({ _id: session.user, blocked: false });
  }

  isAdmin(user: UserDoc | null): boolean {
    return !!user && config.admins.includes(user.githubId);
  }
}

export const authService = new AuthService();
