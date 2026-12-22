import type { CSSProperties } from 'react';
import styles from '../css/Roll.module.css';

/**
 * A word whose letters roll up one after another when its link is hovered: each letter slides
 * out the top while its copy (a text-shadow below the line) slides in. Screen readers get the
 * plain word.
 */
export default function Roll({ text }: { text: string }) {
  return (
    <span className={styles.roll}>
      <span className={styles.sr}>{text}</span>
      <span aria-hidden="true">
        {[...text].map((ch, i) => (
          <span key={i} className={styles.ch} style={{ '--i': i } as CSSProperties}>
            {ch === ' ' ? '\u00a0' : ch}
          </span>
        ))}
      </span>
    </span>
  );
}
