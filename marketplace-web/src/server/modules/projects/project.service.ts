import 'server-only';
import { MongoServerError } from 'mongodb';
import { z } from 'zod';
import { database, type ProjectDoc, type UserDoc } from '@/server/db';
import { HttpError } from '@/server/http';
import { github } from '@/server/modules/github/github.client';
import { logService } from '@/server/modules/log/log.service';
import type { Listed, Managed, Sort, Version } from '@/shared/types/market';
import { nameSchema, readLink, submitSchema, versionSchema } from './project.validation';

export const PAGE = 30;
const CHANGES_A_DAY = 20;
const WEEK = 7 * 864e5;

export const isDuplicate = (e: unknown) => e instanceof MongoServerError && e.code === 11000;

/** GitHub accounts made a moment ago are how likes and names get stolen. */
export function mustBeSettled(user: UserDoc): void {
  if (Date.now() - user.githubSince.getTime() < WEEK) throw new HttpError(403, 'Your GitHub account is less than a week old. Come back when it is older.');
}

export function managed(p: ProjectDoc): Managed {
  const state = p.hidden ? 'hidden' : p.locked ? 'locked' : 'live';
  return { name: p._id, state, official: !!p.compose, featured: p.featured, hidden: p.hidden, locked: p.locked, likes: p.likes, by: p.by, live: p.live, reports: [], added: p.since.toISOString() };
}

/** `owner/repo#ref:folder`, as `docker try` takes it. */
export function fullName(v: Version, commit = ''): string {
  const tail = (commit || v.ref) + (v.dir && `:${v.dir}`);
  return `${v.owner}/${v.repo}${tail && `#${tail}`}`;
}

function listed(p: ProjectDoc): Listed {
  const v = p.live;
  const code = p.compose ? '' : `https://github.com/${v.owner}/${v.repo}/tree/${p.locked || v.ref || 'HEAD'}${v.dir && `/${v.dir.split('/').map(encodeURIComponent).join('/')}`}`;
  return { name: p._id, what: v.what, note: v.note, open: v.open, by: p.by, avatar: p.avatar, code, likes: p.likes, featured: p.featured, since: p.since.toISOString() };
}

/** The public list, and what people do with their own projects. */
export class ProjectService {
  /** One page of the list. */
  async list(sort: Sort, q: string, page: number): Promise<{ items: Listed[]; more: boolean }> {
    const db = await database();
    const word = q.trim().toLowerCase().slice(0, 40).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    // ponytail: a search reads every listed project; Atlas Search when there are more than ~20,000
    const match = { listed: true, ...(word && { $or: [{ _id: { $regex: word } }, { 'live.what': { $regex: word, $options: 'i' } }] }) };
    if (sort === 'trending') {
      const hot = await db
        .likes()
        .aggregate<{ _id: string; n: number }>([{ $match: { at: { $gt: new Date(Date.now() - WEEK) } } }, { $group: { _id: '$project', n: { $sum: 1 } } }, { $sort: { n: -1, _id: 1 } }, { $limit: 300 }])
        .toArray();
      const rank = new Map(hot.map((h, i) => [h._id, i]));
      const found = await db.projects().find({ $and: [match, { _id: { $in: [...rank.keys()] } }] }).toArray();
      const items = found.sort((a, b) => rank.get(a._id)! - rank.get(b._id)!).slice((page - 1) * PAGE, page * PAGE + 1);
      return { items: items.slice(0, PAGE).map(listed), more: items.length > PAGE };
    }
    const items = await db
      .projects()
      .find(match)
      .sort(sort === 'new' ? { since: -1 } : { featured: -1, likes: -1, _id: 1 })
      .skip((page - 1) * PAGE)
      .limit(PAGE + 1)
      .toArray();
    return { items: items.slice(0, PAGE).map(listed), more: items.length > PAGE };
  }

  async one(name: string): Promise<Listed | null> {
    const p = await (await database()).projects().findOne({ _id: name, listed: true });
    return p && listed(p);
  }

  /** The list as `docker try` reads it: the fields of marketplace/apps.yaml, nothing else. */
  async forCommand(): Promise<Record<string, object>> {
    const all = await (await database()).projects().find({ listed: true }).sort({ _id: 1 }).toArray();
    return Object.fromEntries(
      all.map((p) => {
        const v = p.live;
        // ponytail: a repository is followed by its name; if its owner deletes the account, whoever takes the name takes the listing. Keep GitHub's repository number and check it daily when that matters
        const from = p.compose ? { compose: p.compose } : { by: p.by, repo: fullName(v, p.locked) };
        return [p._id, { what: v.what, ...from, ...(v.open && { open: v.open }), ...(v.note && { note: v.note }) }];
      }),
    );
  }

  /** Why a name cannot be had, or null when it is free. */
  async nameProblem(name: string): Promise<string | null> {
    const ok = nameSchema.safeParse(name);
    if (!ok.success) return ok.error.issues[0]!.message;
    return (await (await database()).projects().findOne({ _id: name }, { projection: { _id: 1 } })) ? 'This name is taken' : null;
  }

  async mine(user: UserDoc): Promise<Managed[]> {
    return (await (await database()).projects().find({ user: user._id }).sort({ since: -1 }).toArray()).map(managed);
  }

  /** A new project: it is on the list at once. */
  async submit(user: UserDoc, body: unknown): Promise<Managed> {
    const input = submitSchema.parse(body);
    await this.mayChange(user);
    const doc: ProjectDoc = {
      _id: input.name,
      user: user._id,
      by: user.login,
      avatar: user.avatar,
      live: await this.version(user, input),
      locked: '',
      hidden: false,
      listed: true,
      featured: false,
      likes: 0,
      compose: null,
      reports: 0,
      since: new Date(),
    };
    try {
      await (await database()).projects().insertOne(doc);
    } catch (e) {
      if (isDuplicate(e)) throw new HttpError(409, 'This name is taken');
      throw e;
    }
    await logService.add(user, 'added', input.name, fullName(doc.live));
    return managed(doc);
  }

  /** Another link or other texts. New code needs no update: the list follows the repository. */
  async update(user: UserDoc, name: string, body: unknown): Promise<Managed> {
    const input = versionSchema.parse(body);
    await this.own(user, name);
    await this.mayChange(user);
    const live = await this.version(user, input);
    const now = await (await database()).projects().findOneAndUpdate({ _id: name, user: user._id, locked: '', hidden: false }, { $set: { live, by: user.login, avatar: user.avatar } }, { returnDocument: 'after' });
    if (!now) throw new HttpError(409, 'This project changed meanwhile. Open the page again.');
    await logService.add(user, 'changed', name, fullName(live));
    return managed(now);
  }

  async withdraw(user: UserDoc, name: string): Promise<void> {
    await this.own(user, name);
    const db = await database();
    const gone = await db.projects().deleteOne({ _id: name, user: user._id, locked: '', hidden: false });
    if (!gone.deletedCount) throw new HttpError(409, 'This project changed meanwhile. Open the page again.');
    await Promise.all([db.likes().deleteMany({ project: name }), db.reports().deleteMany({ project: name })]);
    await logService.add(user, 'withdrew', name);
  }

  /** Is it theirs to change? A locked or hidden one is not, not even to delete: adding it again would undo what the admin did. */
  private async own(user: UserDoc, name: string): Promise<void> {
    const p = await (await database()).projects().findOne({ _id: name, user: user._id });
    if (!p) throw new HttpError(404, 'You have no project with this name');
    if (p.locked || p.hidden) throw new HttpError(403, `An admin ${p.hidden ? 'took this project off the list' : 'locked this project'}, so it cannot be changed`);
  }

  private async mayChange(user: UserDoc): Promise<void> {
    mustBeSettled(user);
    const [settings, added, changed] = await Promise.all([(await database()).settings().findOne({ _id: 'settings' }), logService.today(user, 'added'), logService.today(user, 'changed')]);
    if (settings && !settings.open) throw new HttpError(403, 'New projects are not taken at the moment. Try again later.');
    if (added + changed >= CHANGES_A_DAY) throw new HttpError(429, 'That is enough for today. Try again tomorrow.');
  }

  /** Look the link up on GitHub. Nobody reads what is added, so the one thing that must hold is that it is their own. */
  private async version(user: UserDoc, input: z.infer<typeof versionSchema>): Promise<Version> {
    const problem = (message: string) => new z.ZodError([{ code: 'custom', path: ['link'], message, input: input.link }]);
    const link = readLink(input.link);
    if (!link) throw problem('This is not a link to a GitHub repository');
    const repo = await github.repo(link.owner, link.repo);
    if (!repo || repo.private) throw problem('GitHub has no public repository there');
    const [owner, name] = [repo.owner.login, repo.name];
    const team = repo.owner.type === 'Organization';
    if (owner.toLowerCase() !== user.login.toLowerCase() && !(team && (await github.isPublicMember(owner, user.login))))
      throw problem(team ? `This belongs to ${owner}. If you are a member, make that public on GitHub first` : `This belongs to ${owner}. Only they can add it`);
    const commit = await github.commit(owner, name, link.ref ?? 'HEAD');
    if (!commit) throw problem(link.ref ? `This repository has no branch or version called ${link.ref}` : 'This repository is empty');
    if (link.dir && !(await github.hasFolder(owner, name, link.dir, commit))) throw problem(`This repository has no folder ${link.dir}`);
    return { what: input.what, note: input.note, open: input.open, owner, repo: name, ref: link.ref ?? '', dir: link.dir };
  }
}

export const projectService = new ProjectService();
