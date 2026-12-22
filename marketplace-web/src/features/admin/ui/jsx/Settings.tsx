'use client';
import Button from '@/shared/ui/jsx/Button';
import { useSetOpen, useSync, useTotals } from '../../hooks/useAdmin';
import styles from '../css/Settings.module.css';
import Problem from './Problem';

export default function Settings() {
  const { data: n, error } = useTotals();
  const setOpen = useSetOpen();
  const sync = useSync();
  return (
    <>
      <Problem error={error ?? setOpen.error ?? sync.error} />
      <section className={styles.setting}>
        <div>
          <h2>New projects</h2>
          <p>{n?.open ? 'Anyone who signs in can add their own. They are listed at once.' : 'Closed: nobody can add or change a project.'}</p>
        </div>
        {n && (
          <Button disabled={setOpen.isPending} onClick={() => setOpen.mutate(!n.open)}>
            {n.open ? 'Close for now' : 'Open again'}
          </Button>
        )}
      </section>
      <section className={styles.setting}>
        <div>
          <h2>Ready-made apps</h2>
          <p>Read marketplace/apps.yaml from the DOCKER repository again. Likes stay.</p>
          {sync.data && (
            <p role="status" className={styles.done}>
              {sync.data.apps} apps are up to date.{sync.data.skipped.length > 0 && ` Left out: ${sync.data.skipped.join(', ')}.`}
            </p>
          )}
        </div>
        <Button disabled={sync.isPending} onClick={() => sync.mutate(undefined)}>
          {sync.isPending ? 'Reading...' : 'Update them'}
        </Button>
      </section>
    </>
  );
}
