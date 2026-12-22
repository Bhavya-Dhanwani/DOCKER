import 'server-only';
import { ObjectId } from 'mongodb';
import { database, type UserDoc } from '@/server/db';
import { HttpError } from '@/server/http';
import { authService } from '@/server/modules/auth/auth.service';
import { likeService } from '@/server/modules/likes/like.service';
import { reportService } from '@/server/modules/reports/report.service';
import { logService } from '@/server/modules/log/log.service';
import type { Person } from '@/shared/types/market';

/** The accounts, for the admins. */
export class PeopleService {
  async list(q: string): Promise<Person[]> {
    const db = await database();
    const word = q.trim().slice(0, 40).replace(/[^A-Za-z0-9-]/g, '');
    const users = await db.users().find(word ? { login: { $regex: word, $options: 'i' } } : {}).sort({ joined: -1 }).limit(100).toArray();
    const counts = await db.projects().aggregate<{ _id: ObjectId; n: number }>([{ $match: { user: { $in: users.map((u) => u._id) } } }, { $group: { _id: '$user', n: { $sum: 1 } } }]).toArray();
    const of = new Map(counts.map((c) => [String(c._id), c.n]));
    return users.map((u) => ({ id: String(u._id), login: u.login, avatar: u.avatar, admin: authService.isAdmin(u), blocked: u.blocked, projects: of.get(String(u._id)) ?? 0, joined: u.joined.toISOString() }));
  }

  /** Blocked: signed out, their projects off the list, their likes and reports gone. Unblocking gives the account back, not the rest. */
  async block(admin: UserDoc, id: string, on: boolean): Promise<void> {
    const db = await database();
    const user = ObjectId.isValid(id) ? await db.users().findOne({ _id: new ObjectId(id) }) : null;
    if (!user) throw new HttpError(404, 'There is no such account');
    if (authService.isAdmin(user)) throw new HttpError(403, 'An admin cannot be blocked');
    await db.users().updateOne({ _id: user._id }, { $set: { blocked: on } });
    if (on) {
      const liked = await likeService.of(user);
      await Promise.all([db.sessions().deleteMany({ user: user._id }), db.projects().updateMany({ user: user._id }, { $set: { hidden: true, listed: false } }), db.likes().deleteMany({ user: user._id })]);
      for (const project of liked) await likeService.recount(project);
      await reportService.forget(user);
    }
    await logService.add(admin, on ? 'blocked' : 'unblocked', user.login);
  }
}

export const peopleService = new PeopleService();
