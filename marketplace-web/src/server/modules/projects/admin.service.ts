import 'server-only';
import { parse } from 'yaml';
import { z } from 'zod';
import { config } from '@/server/config';
import { database, type ProjectDoc, type UserDoc } from '@/server/db';
import { HttpError } from '@/server/http';
import { logService } from '@/server/modules/log/log.service';
import type { Managed, Totals } from '@/shared/types/market';
import { github } from '@/server/modules/github/github.client';
import { managed } from './project.service';
import { aboutSchema, nameSchema } from './project.validation';

const actionSchema = z.discriminatedUnion('do', [
  z.object({ do: z.literal('lock') }),
  z.object({ do: z.literal('unlock') }),
  z.object({ do: z.literal('settle') }),
  z.object({ do: z.literal('hide') }),
  z.object({ do: z.literal('show') }),
  z.object({ do: z.literal('feature'), on: z.boolean() }),
  aboutSchema.extend({ do: z.literal('edit') }),
]);

const appSchema = aboutSchema.partial({ note: true, open: true }).extend({ compose: z.record(z.string(), z.unknown()) });

/** Everything an admin can do with projects. */
export class AdminService {
  async totals(): Promise<Totals> {
    const db = await database();
    const [live, reported, people, likes, settings] = await Promise.all([
      db.projects().countDocuments({ listed: true }),
      db.projects().countDocuments({ reports: { $gt: 0 } }),
      db.users().estimatedDocumentCount(),
      db.likes().estimatedDocumentCount(),
      db.settings().findOne({ _id: 'settings' }),
    ]);
    return { live, reported, people, likes, open: settings?.open ?? true };
  }

  async list(view: string, q: string): Promise<Managed[]> {
    const word = q.trim().toLowerCase().slice(0, 40).replace(/[^a-z0-9-]/g, '');
    const search = word ? { $or: [{ _id: { $regex: word } }, { by: { $regex: word, $options: 'i' } }] } : {};
    const reported = view === 'reported';
    const db = await database();
    const found = await db
      .projects()
      .find({ ...search, ...(reported && { reports: { $gt: 0 } }) })
      .sort(reported ? { reports: -1, since: -1 } : { since: -1 })
      .limit(200)
      .toArray();
    const said = await db.reports().find({ project: { $in: found.filter((p) => p.reports).map((p) => p._id) }, settled: false }).toArray();
    return found.map((p) => ({ ...managed(p), reports: said.filter((r) => r.project === p._id).map((r) => ({ who: r.who, why: r.why })) }));
  }

  async act(admin: UserDoc, name: string, body: unknown): Promise<Managed> {
    const a = actionSchema.parse(body);
    const db = await database();
    const p = await db.projects().findOne({ _id: name });
    if (!p) throw new HttpError(404, 'There is no such project');
    let change: Partial<ProjectDoc>;
    if (a.do === 'lock') {
      if (p.compose) throw new HttpError(409, 'A ready-made app has no owner to lock out');
      const commit = await github.commit(p.live.owner, p.live.repo, p.live.ref || 'HEAD');
      if (!commit) throw new HttpError(409, 'Its code is gone from GitHub. Hide it instead.');
      change = { locked: commit };
    } else if (a.do === 'unlock') change = { locked: '' };
    else if (a.do === 'hide') change = { hidden: true, listed: false };
    else if (a.do === 'show') change = { hidden: false, listed: true, reports: 0 };
    else if (a.do === 'settle') change = { reports: 0 };
    else if (a.do === 'feature') change = { featured: a.on };
    else change = { live: { ...p.live, what: a.what, note: a.note, open: a.open } };
    // settled reports stay: the same people cannot take it down again
    if (a.do === 'show' || a.do === 'settle') await db.reports().updateMany({ project: name }, { $set: { settled: true } });
    const now = await db.projects().findOneAndUpdate({ _id: name }, { $set: change }, { returnDocument: 'after' });
    if (!now) throw new HttpError(404, 'There is no such project');
    const did = { lock: 'locked', unlock: 'unlocked', settle: 'settled the reports on', hide: 'hid', show: 'showed', feature: 'featured', edit: 'edited' }[a.do];
    await logService.add(admin, a.do === 'feature' && !a.on ? 'unfeatured' : did, name, a.do === 'lock' ? now.locked.slice(0, 7) : '');
    return managed(now);
  }

  async remove(admin: UserDoc, name: string): Promise<void> {
    const db = await database();
    if (!(await db.projects().deleteOne({ _id: name })).deletedCount) throw new HttpError(404, 'There is no such project');
    await Promise.all([db.likes().deleteMany({ project: name }), db.reports().deleteMany({ project: name })]);
    await logService.add(admin, 'deleted', name);
  }

  async setOpen(admin: UserDoc, body: unknown): Promise<void> {
    const { open } = z.object({ open: z.boolean() }).parse(body);
    await (await database()).settings().updateOne({ _id: 'settings' }, { $set: { open } }, { upsert: true });
    await logService.add(admin, open ? 'opened submissions' : 'closed submissions', '');
  }

  /** Bring in the ready-made apps from marketplace/apps.yaml of the DOCKER repository. Likes, hidden and featured stay as they are. */
  async sync(admin: UserDoc): Promise<{ apps: number; skipped: string[] }> {
    const r = await fetch(config.officialApps, { cache: 'no-store', signal: AbortSignal.timeout(10_000) });
    if (!r.ok) throw new HttpError(502, `The app list could not be read from GitHub (${r.status})`);
    const projects = (await database()).projects();
    const skipped: string[] = [];
    let apps = 0;
    for (const [name, raw] of Object.entries(parse(await r.text()) as Record<string, unknown>)) {
      const app = appSchema.safeParse(raw);
      const taken = await projects.findOne({ _id: name }, { projection: { compose: 1, hidden: 1 } });
      if (!app.success || !nameSchema.safeParse(name).success || (taken && !taken.compose)) {
        skipped.push(name);
        continue;
      }
      const { what, note = '', open = null, compose } = app.data;
      const live = { what, note, open, owner: '', repo: '', ref: '', dir: '' };
      await projects.updateOne(
        { _id: name },
        { $set: { live, compose, listed: !taken?.hidden }, $setOnInsert: { user: null, by: '', avatar: '', locked: '', hidden: false, featured: false, likes: 0, reports: 0, since: new Date() } },
        { upsert: true },
      );
      apps++;
    }
    await logService.add(admin, 'synced the ready-made apps', '', `${apps} apps`);
    return { apps, skipped };
  }
}

export const adminService = new AdminService();
