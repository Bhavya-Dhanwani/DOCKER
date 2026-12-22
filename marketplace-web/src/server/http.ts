import 'server-only';
import { NextResponse, type NextRequest } from 'next/server';
import { ZodError } from 'zod';
import { config } from './config';
import type { UserDoc } from './db';
import { authService } from './modules/auth/auth.service';

/** An error whose text the visitor may read. */
export class HttpError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

interface Call<U> {
  req: NextRequest;
  user: U;
  params: Record<string, string>;
  /** The JSON body. */
  body: () => Promise<unknown>;
}

type Context = { params: Promise<Record<string, string>> };

async function run(req: NextRequest, context: Context, work: (params: Record<string, string>) => Promise<unknown>): Promise<Response> {
  try {
    // the cookie alone is not enough: a change must come from a page of this site
    if (req.method !== 'GET' && req.headers.get('origin') !== config.site) throw new HttpError(403, 'This request did not come from the marketplace');
    const result = await work(await context.params);
    return result instanceof Response ? result : NextResponse.json(result ?? { ok: true }, { headers: { 'Cache-Control': 'private, no-store' } });
  } catch (e) {
    if (e instanceof HttpError) return NextResponse.json({ error: e.message }, { status: e.status });
    if (e instanceof ZodError) return NextResponse.json({ error: e.issues[0]?.message ?? 'Check what you typed', field: e.issues[0]?.path[0] }, { status: 400 });
    console.error(e);
    return NextResponse.json({ error: 'Something went wrong here. Try again in a minute.' }, { status: 500 });
  }
}

const body = (req: NextRequest) => async () => {
  try {
    return await req.json();
  } catch {
    throw new HttpError(400, 'The request is not JSON');
  }
};

/** A route anyone may call. */
export const open =
  (work: (c: Call<UserDoc | null>) => Promise<unknown>) =>
  (req: NextRequest, context: Context) =>
    run(req, context, async (params) => work({ req, params, user: await authService.user(), body: body(req) }));

/** A route for people who signed in. */
export const signedIn = (work: (c: Call<UserDoc>) => Promise<unknown>) =>
  open((c) => {
    if (!c.user) throw new HttpError(401, 'Sign in first');
    return work({ ...c, user: c.user });
  });

/** A route for the admins. */
export const adminOnly = (work: (c: Call<UserDoc>) => Promise<unknown>) =>
  signedIn((c) => {
    if (!authService.isAdmin(c.user)) throw new HttpError(403, 'Only for admins');
    return work(c);
  });
