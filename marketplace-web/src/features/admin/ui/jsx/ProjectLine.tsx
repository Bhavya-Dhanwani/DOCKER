'use client';
import { useState } from 'react';
import type { Managed } from '@/shared/types/market';
import Button from '@/shared/ui/jsx/Button';
import Sure from '@/shared/ui/jsx/Sure';
import Tag from '@/shared/ui/jsx/Tag';
import type { Action } from '../../api/admin.api';
import styles from '../css/ProjectLine.module.css';
import EditForm from './EditForm';

interface Props {
  project: Managed;
  busy: boolean;
  act: (a: Action) => Promise<unknown>;
  remove: () => void;
}

export default function ProjectLine({ project: p, busy, act, remove }: Props) {
  const [editing, setEditing] = useState(false);
  const run = (a: Action) => void act(a).catch(() => {}); // the list shows the error
  const code = `https://github.com/${p.live.owner}/${p.live.repo}/tree/${p.locked || p.live.ref || 'HEAD'}${p.live.dir && `/${p.live.dir}`}`;
  return (
    <li className={styles.line}>
      <div className={styles.words}>
        <h2>
          {p.name} <Tag state={p.state} />
        </h2>
        <p>
          {p.likes} {p.likes === 1 ? 'like' : 'likes'}, {p.official ? 'ready-made' : `by ${p.by}, `}
          {!p.official && (
            <a href={code} target="_blank" rel="noreferrer">
              {p.live.owner}/{p.live.repo}
            </a>
          )}
        </p>
        {p.locked && <p>Everyone runs commit {p.locked.slice(0, 7)}, whatever its owner changes</p>}
        {p.reports.map((r) => (
          <p key={r.who} className={styles.report}>
            {r.who}: {r.why}
          </p>
        ))}
      </div>
      <div className={styles.buttons}>
        {p.reports.length > 0 && !p.hidden && (
          <Button disabled={busy} onClick={() => run({ do: 'settle' })}>
            It is fine
          </Button>
        )}
        <Button disabled={busy} aria-pressed={p.featured} onClick={() => run({ do: 'feature', on: !p.featured })}>
          {p.featured ? 'Remove our pick' : 'Make it our pick'}
        </Button>
        {!p.official && (
          <Button aria-expanded={editing} onClick={() => setEditing(!editing)}>
            Edit
          </Button>
        )}
        {!p.official && (
          <Button disabled={busy} onClick={() => run({ do: p.locked ? 'unlock' : 'lock' })}>
            {p.locked ? 'Unlock' : 'Lock'}
          </Button>
        )}
        <Button disabled={busy} onClick={() => run({ do: p.hidden ? 'show' : 'hide' })}>
          {p.hidden ? 'Show' : 'Hide'}
        </Button>
        <Sure text="Delete" ask="Delete it and its likes" onSure={remove} disabled={busy} />
      </div>
      {editing && <EditForm live={p.live} busy={busy} onSave={(text) => void act({ do: 'edit', ...text }).then(() => setEditing(false), () => {})} />}
    </li>
  );
}
