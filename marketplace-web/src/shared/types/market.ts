/** Where a project's code is, and what the list says about it. */
export interface Version {
  what: string;
  note: string;
  open: number | null;
  owner: string;
  repo: string;
  /** A branch, tag or commit; empty: the newest code of the default branch. */
  ref: string;
  dir: string;
}

/** A project as the public sees it. */
export interface Listed {
  name: string;
  what: string;
  note: string;
  open: number | null;
  /** The GitHub login of who added it; empty for the ready-made apps. */
  by: string;
  avatar: string;
  /** Link to the code; empty for the ready-made apps. */
  code: string;
  likes: number;
  featured: boolean;
  since: string;
}

/** `locked`: an admin froze it at one commit, and its owner cannot change it. */
export type State = 'live' | 'locked' | 'hidden';

/** A project as its owner and the admins see it. */
export interface Managed {
  name: string;
  state: State;
  official: boolean;
  featured: boolean;
  hidden: boolean;
  /** The commit everyone runs while it is locked. */
  locked: string;
  likes: number;
  by: string;
  live: Version;
  /** What visitors said is wrong; only the admins get it. */
  reports: { who: string; why: string }[];
  added: string;
}

export interface Person {
  id: string;
  login: string;
  avatar: string;
  admin: boolean;
  blocked: boolean;
  projects: number;
  joined: string;
}

export interface LogLine {
  at: string;
  who: string;
  did: string;
  to: string;
  why: string;
}

export interface Me {
  user: { login: string; avatar: string; admin: boolean } | null;
  likes: string[];
}

export interface Totals {
  live: number;
  reported: number;
  people: number;
  likes: number;
  open: boolean;
}

export const SORTS = ['popular', 'trending', 'new'] as const;
export type Sort = (typeof SORTS)[number];
