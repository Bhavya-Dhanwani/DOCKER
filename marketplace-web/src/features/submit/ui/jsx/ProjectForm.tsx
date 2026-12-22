'use client';
import type { Managed } from '@/shared/types/market';
import Button from '@/shared/ui/jsx/Button';
import Field from '@/shared/ui/jsx/Field';
import { useProjectForm, type Given } from '../../hooks/useProjectForm';
import styles from '../css/ProjectForm.module.css';

export default function ProjectForm({ old, given, onDone }: { old?: Managed; given?: Given; onDone?: () => void }) {
  const f = useProjectForm(old, given, onDone);
  return (
    <form className={styles.form} onSubmit={f.submit}>
      <Field label="GitHub link" name="link" value={f.form.link} onText={f.set('link')} problem={f.problem('link')} hint="Your own public repository. A link to one folder of it works too." placeholder="https://github.com/you/my-app" required maxLength={300} autoComplete="off" />
      {!old && (
        <Field
          label="Name"
          name="name"
          value={f.form.name}
          onText={f.set('name')}
          problem={f.problem('name') ?? f.nameProblem}
          good={f.nameFree ? `Free. People will type: docker try ${f.form.name}` : undefined}
          hint="Small letters, digits and dashes. It cannot be changed later."
          placeholder="my-app"
          required
          maxLength={40}
          autoComplete="off"
          spellCheck={false}
        />
      )}
      <Field label="What it does" name="what" value={f.form.what} onText={f.set('what')} problem={f.problem('what')} hint={`One line, ${90 - f.form.what.length} letters left.`} required minLength={10} maxLength={90} />
      <Field label="Port of its page (optional)" name="open" value={f.form.open} onText={f.set('open')} problem={f.problem('open')} hint="Only when it opens several ports. The number your program uses." type="number" min={1} max={65535} placeholder="3000" />
      <Field label="Good to know (optional)" name="note" value={f.form.note} onText={f.set('note')} problem={f.problem('note')} hint="Shown when it starts, for example the first login." maxLength={300} placeholder="Log in with demo / demo" />
      {f.problem() && (
        <p className={styles.problem} role="alert">
          {f.problem()}
        </p>
      )}
      <Button type="submit" look="main" disabled={f.busy}>
        {f.busy ? 'Looking at GitHub...' : old ? 'Save' : 'Add it'}
      </Button>
    </form>
  );
}
