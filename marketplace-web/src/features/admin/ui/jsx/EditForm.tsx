'use client';
import { useState } from 'react';
import type { Version } from '@/shared/types/market';
import Button from '@/shared/ui/jsx/Button';
import Field from '@/shared/ui/jsx/Field';
import styles from '../css/EditForm.module.css';

interface Text {
  what: string;
  note: string;
  open: number | null;
}

/** Change the texts of a project. */
export default function EditForm({ live, busy, onSave }: { live: Version; busy: boolean; onSave: (t: Text) => void }) {
  const [what, setWhat] = useState(live.what);
  const [note, setNote] = useState(live.note);
  const [open, setOpen] = useState(live.open ? String(live.open) : '');
  return (
    <form
      className={styles.form}
      onSubmit={(e) => {
        e.preventDefault();
        onSave({ what, note, open: open ? Number(open) : null });
      }}
    >
      <Field label="What it does" name="what" value={what} onText={setWhat} required minLength={10} maxLength={90} />
      <Field label="Good to know" name="note" value={note} onText={setNote} maxLength={300} />
      <Field label="Port of its page" name="open" value={open} onText={setOpen} type="number" min={1} max={65535} />
      <Button type="submit" look="main" disabled={busy}>
        Save
      </Button>
    </form>
  );
}
