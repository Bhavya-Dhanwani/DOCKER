'use client';
import { useState } from 'react';
import ProjectForm from '@/features/submit/ui/jsx/ProjectForm';
import type { Managed } from '@/shared/types/market';
import Button from '@/shared/ui/jsx/Button';
import Sure from '@/shared/ui/jsx/Sure';
import Tag from '@/shared/ui/jsx/Tag';
import styles from '../css/MineRow.module.css';

interface Props {
  project: Managed;
  busy: boolean;
  onRemove: () => void;
  onChanged: () => void;
}

export default function MineRow({ project: p, busy, onRemove, onChanged }: Props) {
  const [editing, setEditing] = useState(false);
  const fixed = p.state !== 'live';
  const says = {
    live: `${p.likes} ${p.likes === 1 ? 'like' : 'likes'}. Start it with: docker try ${p.name}`,
    locked: `An admin locked it: everyone runs commit ${p.locked.slice(0, 7)}, and it cannot be changed.`,
    hidden: 'It was taken off the list and cannot be changed.',
  }[p.state];
  return (
    <li className={styles.row}>
      <div className={styles.top}>
        <div>
          <h2>
            {p.name} <Tag state={p.state} />
          </h2>
          <p>{says}</p>
        </div>
        {!fixed && (
          <div className={styles.buttons}>
            <Button onClick={() => setEditing(!editing)} aria-expanded={editing}>
              {editing ? 'Close' : 'Change'}
            </Button>
            <Sure text="Delete" ask="Delete it and its likes" onSure={onRemove} disabled={busy} />
          </div>
        )}
      </div>
      {editing && !fixed && (
        <ProjectForm
          old={p}
          onDone={() => {
            setEditing(false);
            onChanged();
          }}
        />
      )}
    </li>
  );
}
