import styles from '../css/Search.module.css';

export default function Search({ label, value, onText }: { label: string; value: string; onText: (v: string) => void }) {
  return <input type="search" className={styles.search} aria-label={label} placeholder={label} value={value} maxLength={40} onChange={(e) => onText(e.target.value)} />;
}
