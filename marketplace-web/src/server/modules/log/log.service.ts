import 'server-only';
import { revalidateTag } from 'next/cache';
import { database, type UserDoc } from '@/server/db';
import type { LogLine } from '@/shared/types/market';

/** Who changed what. The admins read it, and it limits how often someone may submit. */
export class LogService {
  async add(user: UserDoc, did: string, to: string, why = ''): Promise<void> {
    await (await database()).log().insertOne({ at: new Date(), user: user._id, who: user.login, did, to, why });
    // whatever is worth a line here may change the public list: do not wait for its minute to pass
    revalidateTag('list', { expire: 0 });
  }

  async today(user: UserDoc, did: string): Promise<number> {
    return (await database()).log().countDocuments({ user: user._id, did, at: { $gt: new Date(Date.now() - 864e5) } });
  }

  async last(): Promise<LogLine[]> {
    const lines = await (await database()).log().find().sort({ at: -1 }).limit(200).toArray();
    return lines.map((l) => ({ at: l.at.toISOString(), who: l.who, did: l.did, to: l.to, why: l.why }));
  }
}

export const logService = new LogService();
