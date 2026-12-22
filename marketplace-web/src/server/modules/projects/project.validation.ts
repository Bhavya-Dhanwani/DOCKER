import { z } from 'zod';

/** Words `docker try` uses itself. */
const TAKEN_BY_THE_COMMAND = ['ls', 'list', 'logs', 'stop', 'rm', 'remove', 'search', 'help', 'add'];

const plain = (s: string) => !/[\p{Cc}\p{Cf}]/u.test(s.replaceAll('\n', ''));

export const nameSchema = z
  .string()
  .min(2, 'The name needs 2 letters or more')
  .max(40, 'The name can have 40 letters at most')
  .regex(/^[a-z0-9]+(-[a-z0-9]+)*$/, 'Use small letters, digits and single dashes, like my-app')
  .refine((n) => !TAKEN_BY_THE_COMMAND.includes(n), 'docker try uses this word itself, choose another name');

export const aboutSchema = z.object({
  what: z.string().trim().min(10, 'Say in one line what it does').max(90, 'Keep it to one line, 90 letters at most').refine((s) => plain(s) && !s.includes('\n'), 'Use plain text on one line'),
  note: z.string().trim().max(300, 'Keep the note under 300 letters').refine(plain, 'Use plain text'),
  open: z.number().int().min(1, 'A port is a number from 1 to 65535').max(65535, 'A port is a number from 1 to 65535').nullable(),
});

export const versionSchema = aboutSchema.extend({ link: z.string().trim().min(1, 'Paste the GitHub link of your project').max(300, 'That link is too long') });
export const submitSchema = versionSchema.extend({ name: nameSchema });

export interface Link {
  owner: string;
  repo: string;
  ref: string | null;
  dir: string;
}

/** The same links `docker try` takes: owner/repo, a GitHub address, one of a folder, or owner/repo#branch:folder. */
export function readLink(text: string): Link | null {
  const [address = '', tail] = text.trim().split('?')[0]!.split('#', 2);
  const parts = address
    .replace(/^https?:\/\//, '')
    .replace(/^www\./, '')
    .replace(/^(github\.com\/|git@github\.com:)/, '')
    .replace(/^\/+|\/+$/g, '')
    .split('/');
  const [owner = '', name = '', kind, ...rest] = parts;
  const repo = name.replace(/\.git$/, '');
  const word = (w: string) => /^[A-Za-z0-9_][A-Za-z0-9_.-]*$/.test(w);
  if (!/^[A-Za-z0-9][A-Za-z0-9-]*$/.test(owner) || !word(repo)) return null;
  let ref: string | null = null;
  let dir = '';
  if (kind === 'tree' || kind === 'blob') [ref = null, dir] = [rest[0], rest.slice(1).join('/')];
  else if (kind !== undefined) return null;
  if (tail) {
    const at = tail.indexOf(':');
    ref = (at < 0 ? tail : tail.slice(0, at)) || null;
    dir = at < 0 ? '' : tail.slice(at + 1).replace(/^\/+|\/+$/g, '');
  }
  if ((kind === 'tree' || kind === 'blob') && !ref) return null;
  if (ref && !ref.split('/').every(word)) return null;
  // the same rule as in `docker try`, and no `.github`-like surprises: a folder is made of plain words
  if (dir && !dir.split('/').every((d) => /^[A-Za-z0-9_@+][A-Za-z0-9_.@+ -]*$/.test(d))) return null;
  return { owner, repo, ref, dir };
}
