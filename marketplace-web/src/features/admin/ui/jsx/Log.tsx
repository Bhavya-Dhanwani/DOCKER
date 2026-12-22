'use client';
import Notice from '@/shared/ui/jsx/Notice';
import { useLog } from '../../hooks/useAdmin';
import styles from '../css/Log.module.css';
import Problem from './Problem';

export default function Log() {
  const { data, error } = useLog();
  return (
    <>
      <Problem error={error} />
      {data?.length === 0 && <Notice title="Nothing happened yet" />}
      <ol>
        {data?.map((l, i) => (
          <li key={i} className={styles.line}>
            <time dateTime={l.at}>{new Date(l.at).toLocaleString()}</time>
            <span>
              {l.who} {l.did} <b>{l.to}</b>
              {l.why && `: ${l.why}`}
            </span>
          </li>
        ))}
      </ol>
    </>
  );
}
