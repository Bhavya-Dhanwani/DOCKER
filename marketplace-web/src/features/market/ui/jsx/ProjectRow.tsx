import Link from 'next/link';
import Copy from '@/shared/ui/jsx/Copy';
import type { Listed } from '@/shared/types/market';
import styles from '../css/ProjectRow.module.css';
import Like from './Like';

/** One project in the list, with its place. */
export default function ProjectRow({ project: p, place }: { project: Listed; place: number }) {
  return (
    <li className={styles.row}>
      <span className={styles.place} aria-hidden="true">
        {place}
      </span>
      <div className={styles.words}>
        <h2>
          <Link href={`/p/${p.name}`}>{p.name}</Link>
          {p.featured && <span className={styles.pick}>Our pick</span>}
        </h2>
        <p>{p.what}</p>
        <p className={styles.by}>{p.by ? `by ${p.by}` : 'ready-made by Sasta Docker'}</p>
      </div>
      <div className={styles.copy}>
        <Copy command={`docker try ${p.name}`} />
      </div>
      <Like project={p.name} likes={p.likes} />
    </li>
  );
}
