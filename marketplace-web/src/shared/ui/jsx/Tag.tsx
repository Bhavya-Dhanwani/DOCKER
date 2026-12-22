import type { State } from '@/shared/types/market';
import styles from '../css/Tag.module.css';

const NAMES: Record<State, string> = { live: 'Listed', locked: 'Locked', hidden: 'Hidden' };

export default function Tag({ state }: { state: State }) {
  return (
    <span className={styles.tag} data-state={state}>
      {NAMES[state]}
    </span>
  );
}
