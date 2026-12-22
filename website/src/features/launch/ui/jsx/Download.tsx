import type { useComputer } from '../../hooks/computer';
import styles from '../css/Download.module.css';

/** The big button. On hover a crate drops onto the tray. */
export default function Download({ it, file, phone }: ReturnType<typeof useComputer>) {
  return (
    <a className={styles.get} href={phone ? '#install' : file.href}>
      <svg className={styles.icon} viewBox="0 0 40 40" width="36" height="36" fill="none" stroke="currentColor" strokeWidth="3" aria-hidden="true">
        <g className={styles.crate}>
          <path d="M9 9h22v15H9z" fill="currentColor" />
          <path d="M15 13v7M20 13v7M25 13v7" stroke="var(--lime)" />
        </g>
        <path className={styles.tray} d="M4 24v9h32v-9" />
      </svg>
      {phone ? 'Get it for your computer' : `Download for ${it.name}`}
    </a>
  );
}
