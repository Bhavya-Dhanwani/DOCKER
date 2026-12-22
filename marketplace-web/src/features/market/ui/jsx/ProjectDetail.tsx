import Copy from '@/shared/ui/jsx/Copy';
import Title from '@/shared/ui/jsx/Title';
import type { Listed } from '@/shared/types/market';
import styles from '../css/ProjectDetail.module.css';
import Like from './Like';
import Report from './Report';

export default function ProjectDetail({ project: p }: { project: Listed }) {
  return (
    <>
      <Title text={p.name}>
        <p>{p.what}</p>
        <div className={styles.run}>
          <Copy command={`docker try ${p.name}`} big />
          <Like project={p.name} likes={p.likes} />
        </div>
        <p>It opens in your browser. Ctrl+C stops it and deletes it with its data; add -d to keep it.</p>
      </Title>
      <dl className={styles.facts}>
        {p.note && (
          <div>
            <dt>Good to know</dt>
            <dd className={styles.note}>{p.note.replaceAll('@PORT@', String(p.open ?? ''))}</dd>
          </div>
        )}
        <div>
          <dt>Made by</dt>
          <dd>{p.by ? <a href={`https://github.com/${p.by}`}>{p.by}</a> : 'Its own makers; put together by Sasta Docker from their images'}</dd>
        </div>
        {p.code && (
          <div>
            <dt>Code</dt>
            <dd>
              <a href={p.code}>Read it on GitHub before you run it</a>
            </dd>
          </div>
        )}
        <div>
          <dt>Listed since</dt>
          <dd>{new Date(p.since).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' })}</dd>
        </div>
      </dl>
      {p.code && <Report project={p.name} />}
    </>
  );
}
