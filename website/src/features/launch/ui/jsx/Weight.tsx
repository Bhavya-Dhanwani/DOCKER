import { useEffect, useRef, useState } from 'react';
import { useTravel } from '../../../../shared/hooks/motion';
import Count from '../../../../shared/ui/jsx/Count';
import { WEIGHTS } from '../../content';
import styles from '../css/Weight.module.css';

/** Two piles of crates (stage.ts), 100 MB each, restacked for every measure as the page scrolls. */
export default function Weight({ onWeigh }: { onWeigh: (w: [number, number]) => void }) {
  const box = useRef<HTMLElement>(null);
  const [n, setN] = useState(-1);
  // the first pile drops as the section comes in; the rest take turns while it is pinned
  const tell = (p: number) => {
    const r = box.current!.getBoundingClientRect();
    const pinned = Math.max(0, -r.top) / (r.height - innerHeight);
    setN(p ? Math.min(WEIGHTS.length - 1, Math.floor(pinned * WEIGHTS.length)) : -1);
  };
  useTravel(box, tell, 0.5);

  const it = WEIGHTS[Math.max(0, n)]!;
  useEffect(() => onWeigh(n < 0 ? [0, 0] : [it.theirs, it.ours]), [n, it, onWeigh]);

  const go = (i: number) => {
    const el = box.current!;
    const top = el.getBoundingClientRect().top + scrollY;
    scrollTo({ top: top + ((i + 0.5) / WEIGHTS.length) * (el.offsetHeight - innerHeight) });
  };

  return (
    <section ref={box} id="weight" className={styles.track}>
      <div className={styles.stage}>
        <h2 className={styles.title}>One crate is 100 MB.</h2>
        <div className={styles.side}>
          <h3>Docker Desktop</h3>
          <p className={styles.much}>
            <Count to={n < 0 ? 0 : it.theirs} /> <small>MB</small>
          </p>
        </div>
        <div className={styles.side}>
          <h3>Sasta Docker</h3>
          <p className={styles.much}>
            <Count to={n < 0 ? 0 : it.ours} /> <small>MB</small>
          </p>
          {n >= 0 && (
            <p key={n} className={styles.off}>
              {Math.floor((1 - it.ours / it.theirs) * 100)}% off
            </p>
          )}
        </div>
        <ol className={styles.steps}>
          {WEIGHTS.map((w, i) => (
            <li key={w.name}>
              <button type="button" aria-current={i === Math.max(0, n) || undefined} onClick={() => go(i)}>
                {w.name}
              </button>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}
