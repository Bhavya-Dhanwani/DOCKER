import type { InputHTMLAttributes } from 'react';
import styles from '../css/Field.module.css';

interface Props extends Omit<InputHTMLAttributes<HTMLInputElement>, 'onChange'> {
  label: string;
  name: string;
  /** Below the input; `problem` replaces it. */
  hint?: string;
  problem?: string;
  good?: string;
  onText: (value: string) => void;
}

/** A labelled input with room for a hint or a problem. */
export default function Field({ label, name, hint, problem, good, onText, ...input }: Props) {
  return (
    <label className={styles.field}>
      <span>{label}</span>
      <input {...input} name={name} aria-invalid={!!problem} aria-describedby={`${name}-hint`} onChange={(e) => onText(e.target.value)} />
      <small id={`${name}-hint`} role="status" data-state={problem ? 'problem' : good ? 'good' : undefined}>
        {problem || good || hint}
      </small>
    </label>
  );
}
