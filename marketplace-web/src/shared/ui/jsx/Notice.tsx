import type { ReactNode } from 'react';
import styles from '../css/Notice.module.css';

/** A page or a list that has nothing to show, and what to do about it. */
export default function Notice({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className={styles.notice}>
      <h2>{title}</h2>
      {children}
    </div>
  );
}
