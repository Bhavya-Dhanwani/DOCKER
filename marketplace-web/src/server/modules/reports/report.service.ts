import 'server-only';
import { z } from 'zod';
import { database, type UserDoc } from '@/server/db';
import { HttpError } from '@/server/http';
import { logService } from '@/server/modules/log/log.service';
import { isDuplicate, mustBeSettled } from '@/server/modules/projects/project.service';

/** This many people, and a project is off the list until an admin has looked. */
const ENOUGH = 5;

const reportSchema = z.object({ why: z.string().trim().min(5, 'Say in a few words what is wrong').max(300, 'Keep it under 300 letters') });

/** Visitors watch over the list, since nobody approves what gets on it. */
export class ReportService {
  async add(user: UserDoc, project: string, body: unknown): Promise<void> {
    const { why } = reportSchema.parse(body);
    mustBeSettled(user);
    const db = await database();
    const p = await db.projects().findOne({ _id: project, listed: true });
    if (!p) throw new HttpError(404, 'There is no such project');
    try {
      await db.reports().insertOne({ _id: `${user._id}:${project}`, user: user._id, who: user.login, project, why, settled: false, at: new Date() });
    } catch (e) {
      if (isDuplicate(e)) throw new HttpError(409, 'You reported this project already');
      throw e;
    }
    const reports = await db.reports().countDocuments({ project, settled: false });
    const hide = reports >= ENOUGH && !p.compose;
    await db.projects().updateOne({ _id: project }, { $set: { reports, ...(hide && { hidden: true, listed: false }) } });
    await logService.add(user, hide ? 'reported, which hid,' : 'reported', project, why);
  }

  /** Take back what a blocked account reported. */
  async forget(user: UserDoc): Promise<void> {
    const db = await database();
    const mine = await db.reports().find({ user: user._id, settled: false }).toArray();
    await db.reports().deleteMany({ user: user._id });
    for (const { project } of mine) await db.projects().updateOne({ _id: project }, { $set: { reports: await db.reports().countDocuments({ project, settled: false }) } });
  }
}

export const reportService = new ReportService();
