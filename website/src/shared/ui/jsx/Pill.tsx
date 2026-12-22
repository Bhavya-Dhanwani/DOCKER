import type { ReactNode } from 'react';
import Roll from './Roll';
import styles from '../css/Pill.module.css';

/** The portfolio's button: a pill whose lime disc floods it on hover while the arrow drops through. */
export default function Pill({ href, text, away }: { href: string; text: string; away?: boolean }): ReactNode {
  return (
    <a href={href} className={styles.pill} {...(away && { target: '_blank', rel: 'noreferrer' })}>
      <Roll text={text} />
      <span className={styles.drop} data-away={away || undefined} aria-hidden="true">
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2">
          <path d={away ? 'M4 12 12 4M5 4h7v7' : 'M8 2v11M3.500 8.500 8 13l4.500-4.500'} />
        </svg>
      </span>
    </a>
  );
}
