import 'server-only';
import { database, type UserDoc } from '@/server/db';
import { HttpError } from '@/server/http';
import { isDuplicate, mustBeSettled } from '@/server/modules/projects/project.service';

/** One like for each person and project. */
export class LikeService {
  async of(user: UserDoc): Promise<string[]> {
    return (await (await database()).likes().find({ user: user._id }).toArray()).map((l) => l.project);
  }

  async set(user: UserDoc, project: string, on: boolean): Promise<{ likes: number }> {
    mustBeSettled(user);
    const db = await database();
    if (!(await db.projects().findOne({ _id: project, listed: true }, { projection: { _id: 1 } }))) throw new HttpError(404, 'There is no such project');
    const _id = `${user._id}:${project}`;
    if (on) {
      await db.likes().insertOne({ _id, user: user._id, project, at: new Date() }).catch((e) => {
        if (!isDuplicate(e)) throw e; // liked already
      });
    } else await db.likes().deleteOne({ _id });
    return { likes: await this.recount(project) };
  }

  /** Counted again rather than added up, so that the number cannot drift away from the likes. */
  async recount(project: string): Promise<number> {
    const db = await database();
    const likes = await db.likes().countDocuments({ project });
    await db.projects().updateOne({ _id: project }, { $set: { likes } });
    return likes;
  }
}

export const likeService = new LikeService();
