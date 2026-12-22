'use client';
import { useCopy } from '@/shared/hooks/useCopy';
import styles from '../css/Copy.module.css';

/** A command; pressing it copies it. */
export default function Copy({ command, big }: { command: string; big?: boolean }) {
  const { said, copy } = useCopy(command);
  return (
    <button type="button" className={styles.copy} data-big={big || undefined} onClick={copy} aria-label={`Copy the command: ${command}`}>
      <code>{command}</code>
      <span className={styles.said} role="status">
        {said || <span aria-hidden="true">Copy</span>}
      </span>
    </button>
  );
}
