'use client';
import { useLike } from '../../hooks/useLike';
import styles from '../css/Like.module.css';

export default function Like({ project, likes }: { project: string; likes: number }) {
  const { count, liked, press, busy, problem } = useLike(project, likes);
  return (
    <span className={styles.wrap}>
      <button type="button" className={styles.like} aria-pressed={liked} aria-label={`Like ${project}, ${count} likes`} onClick={press} disabled={busy}>
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
          <path d="M8 13.700 2.700 8.500a3.200 3.200 0 0 1 4.500-4.600l.8.8.8-.8a3.200 3.200 0 0 1 4.500 4.600z" />
        </svg>
        {count.toLocaleString('en-US')}
      </button>
      {problem && (
        <span className={styles.problem} role="alert">
          {problem}
        </span>
      )}
    </span>
  );
}
