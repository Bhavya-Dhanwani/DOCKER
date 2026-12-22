import { useEffect, useRef, useState } from 'react';
import styles from '../css/Loader.module.css';

const SIZE = 20; // MB installed: the count is the whole of Sasta Docker

/**
 * The sheet over the page while it loads. It counts what Sasta Docker takes on a disk, 00 to 20 MB,
 * and waits near the end for the fonts and the 3D scene; then the digits roll up and it lifts away.
 */
export default function Loader({ ready, onDone }: { ready: boolean; onDone: () => void }) {
  const [n, setN] = useState(0);
  const [typed, setTyped] = useState(false);
  const here = useRef(ready);
  here.current = ready;
  const done = n >= SIZE;

  useEffect(() => {
    document.documentElement.style.overflow = 'hidden';
    document.fonts.ready.then(() => setTyped(true));
    const t = setInterval(() => setN((v) => (v < SIZE - 3 || here.current ? Math.min(SIZE, v + 1) : v)), 65);
    return () => {
      clearInterval(t);
      document.documentElement.style.overflow = '';
    };
  }, []);

  useEffect(() => {
    if (!done) return;
    const t = setTimeout(onDone, 1150);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once it has counted
  }, [done]);

  return (
    <div className={styles.sheet} data-done={done || undefined} data-typed={typed || undefined} aria-hidden="true">
      <p className={styles.what}>All of Sasta Docker, installed</p>
      <p className={styles.count}>
        {[...String(n).padStart(2, '0'), ' ', 'M', 'B'].map((d, i) => (
          <span key={i} style={{ transitionDelay: `${i * 0.04}s` }}>
            {d === ' ' ? '\u00a0' : d}
          </span>
        ))}
      </p>
      <span className={styles.line} style={{ scale: `${n / SIZE} 1` }} />
    </div>
  );
}
