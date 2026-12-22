import { useEffect, useState } from 'react';
import styles from '../css/Copy.module.css';

/** A command in a pill; pressing it copies it and the lime disc turns into a tick. */
export default function Copy({ command, big }: { command: string; big?: boolean }) {
  const [state, setState] = useState<'' | 'done' | 'failed'>('');
  useEffect(() => {
    if (!state) return;
    const t = setTimeout(() => setState(''), 1800);
    return () => clearTimeout(t);
  }, [state]);
  const copy = () =>
    navigator.clipboard.writeText(command).then(
      () => setState('done'),
      () => setState('failed'),
    );
  return (
    <button type="button" className={styles.copy} data-big={big || undefined} data-state={state || undefined} onClick={copy} aria-label={`Copy the install command: ${command}`}>
      <code className={styles.code}>{command}</code>
      <span className={styles.disc} aria-hidden="true">
        <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
          {state === 'done' ? <path d="M3 8.500 6.500 12 13 4.500" /> : <path d="M5.500 5.500h8v8h-8zM10.500 5.500v-3h-8v8h3" />}
        </svg>
      </span>
      <span className={styles.said} role="status">
        {state === 'done' ? 'Copied' : state === 'failed' ? 'Select it and copy by hand' : ''}
      </span>
    </button>
  );
}
