import 'server-only';
import { MongoClient, type Db, type ObjectId } from 'mongodb';
import type { Version } from '@/shared/types/market';
import { config } from './config';

export interface UserDoc {
  _id: ObjectId;
  githubId: number;
  login: string;
  avatar: string;
  /** When the GitHub account was made: a new one may not like or submit yet. */
  githubSince: Date;
  blocked: boolean;
  joined: Date;
}

export interface SessionDoc {
  /** SHA-256 of the cookie: a copy of the database signs nobody in. */
  _id: string;
  user: ObjectId;
  expires: Date;
}

export interface ProjectDoc {
  /** The name. As the key of the collection it is unique, and looking it up is an index hit. */
  _id: string;
  user: ObjectId | null;
  by: string;
  avatar: string;
  live: Version;
  /** The commit an admin froze it at; empty: it follows its repository. */
  locked: string;
  hidden: boolean;
  /** Not hidden; kept apart because an index needs a field to start with. */
  listed: boolean;
  featured: boolean;
  likes: number;
  /** Ready-made apps of the DOCKER repository carry their compose file. */
  compose: Record<string, unknown> | null;
  /** Reports no admin has settled yet. */
  reports: number;
  since: Date;
}

export interface LikeDoc {
  /** `<user>:<project>`: one like each. */
  _id: string;
  user: ObjectId;
  project: string;
  at: Date;
}

export interface ReportDoc {
  /** `<user>:<project>`: one report each, also after it was settled. */
  _id: string;
  user: ObjectId;
  who: string;
  project: string;
  why: string;
  settled: boolean;
  at: Date;
}

export interface LogDoc {
  at: Date;
  user: ObjectId;
  who: string;
  did: string;
  to: string;
  why: string;
}

export interface SettingsDoc {
  _id: 'settings';
  /** New projects can be submitted. */
  open: boolean;
}

export class Database {
  constructor(private readonly db: Db) {}
  readonly users = () => this.db.collection<UserDoc>('users');
  readonly sessions = () => this.db.collection<SessionDoc>('sessions');
  readonly projects = () => this.db.collection<ProjectDoc>('projects');
  readonly likes = () => this.db.collection<LikeDoc>('likes');
  readonly reports = () => this.db.collection<ReportDoc>('reports');
  readonly log = () => this.db.collection<LogDoc>('log');
  readonly settings = () => this.db.collection<SettingsDoc>('settings');

  async prepare(): Promise<void> {
    await Promise.all([
      this.users().createIndexes([{ key: { githubId: 1 }, unique: true }, { key: { login: 1 } }]),
      this.sessions().createIndexes([{ key: { expires: 1 }, expireAfterSeconds: 0 }, { key: { user: 1 } }]),
      this.projects().createIndexes([
        { key: { listed: 1, featured: -1, likes: -1, _id: 1 } },
        { key: { listed: 1, since: -1 } },
        { key: { reports: -1, since: -1 } },
        { key: { user: 1 } },
      ]),
      this.likes().createIndexes([{ key: { project: 1, at: -1 } }, { key: { user: 1 } }, { key: { at: -1 } }]),
      this.reports().createIndexes([{ key: { project: 1, settled: 1 } }]),
      this.log().createIndexes([{ key: { at: -1 } }, { key: { user: 1, did: 1, at: -1 } }]),
    ]);
  }
}

// one connection per server process, also when `next dev` reloads this file
const kept = globalThis as { marketDb?: Promise<Database> };

export function database(): Promise<Database> {
  kept.marketDb ??= (async () => {
    const client = await new MongoClient(config.mongoUri, { maxPoolSize: 10, maxIdleTimeMS: 30_000, serverSelectionTimeoutMS: 8_000 }).connect();
    const db = new Database(client.db(config.mongoDb));
    await db.prepare();
    return db;
  })().catch((e) => {
    kept.marketDb = undefined; // the next request tries again
    throw e;
  });
  return kept.marketDb;
}
