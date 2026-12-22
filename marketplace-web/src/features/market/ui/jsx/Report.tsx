'use client';
import Button from '@/shared/ui/jsx/Button';
import Field from '@/shared/ui/jsx/Field';
import { useReport } from '../../hooks/useReport';
import styles from '../css/Report.module.css';

export default function Report({ project }: { project: string }) {
  const r = useReport(project);
  if (r.done)
    return (
      <p role="status" className={styles.report}>
        Thank you. We will look at it.
      </p>
    );
  if (!r.open)
    return (
      <div className={styles.report}>
        <Button onClick={r.start}>Report this project</Button>
      </div>
    );
  return (
    <form
      className={styles.report}
      onSubmit={(e) => {
        e.preventDefault();
        r.send();
      }}
    >
      <Field label="What is wrong with it?" name="why" value={r.why} onText={r.setWhy} problem={r.problem} hint="For example: it does something else than it says." required minLength={5} maxLength={300} autoFocus />
      <div className={styles.buttons}>
        <Button type="submit" look="danger" disabled={r.busy}>
          Send report
        </Button>
        <Button onClick={r.close}>Cancel</Button>
      </div>
    </form>
  );
}
