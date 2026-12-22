'use client';
import Notice from '@/shared/ui/jsx/Notice';
import Sure from '@/shared/ui/jsx/Sure';
import Button from '@/shared/ui/jsx/Button';
import { useBlock, usePeople, useSearch } from '../../hooks/useAdmin';
import styles from '../css/People.module.css';
import Problem from './Problem';
import Search from './Search';

export default function People() {
  const { typed, setTyped, q } = useSearch();
  const { data, error } = usePeople(q);
  const block = useBlock();
  return (
    <>
      <Search label="GitHub name" value={typed} onText={setTyped} />
      <Problem error={error ?? block.error} />
      {data?.length === 0 && <Notice title="Nobody found" />}
      <ul>
        {data?.map((u) => (
          <li key={u.id} className={styles.person}>
            <img src={u.avatar} alt="" width="40" height="40" />
            <div className={styles.words}>
              <a href={`https://github.com/${u.login}`} target="_blank" rel="noreferrer">
                {u.login}
              </a>
              <p>
                {u.admin && 'Admin, '}
                {u.projects} {u.projects === 1 ? 'project' : 'projects'}, joined {new Date(u.joined).toLocaleDateString()}
              </p>
            </div>
            <div className={styles.buttons}>
              {u.blocked ? (
                <Button disabled={block.isPending} onClick={() => block.mutate({ id: u.id, blocked: false })}>
                  Unblock
                </Button>
              ) : (
                !u.admin && <Sure text="Block" ask="Block, hide their projects, delete their likes" disabled={block.isPending} onSure={() => block.mutate({ id: u.id, blocked: true })} />
              )}
            </div>
          </li>
        ))}
      </ul>
    </>
  );
}
