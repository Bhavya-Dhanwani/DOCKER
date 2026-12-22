import styles from '../css/Problem.module.css';

export default function Problem({ error }: { error: Error | null }) {
  return error && <p className={styles.problem} role="alert">{error.message}</p>;
}
