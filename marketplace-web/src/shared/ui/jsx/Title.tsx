import type { ReactNode } from 'react';
import styles from '../css/Title.module.css';

export default function Title({ text, children }: { text: string; children?: ReactNode }) {
  return (
    <div className={styles.title}>
      <h1>{text}</h1>
      {children}
    </div>
  );
}
