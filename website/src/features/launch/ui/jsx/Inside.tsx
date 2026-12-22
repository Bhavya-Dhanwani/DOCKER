import { useRef, useState } from 'react';
import { isStill, useTravel } from '../../../../shared/hooks/motion';
import Float from '../../../../shared/ui/jsx/Float';
import { INSIDE } from '../../content';
import styles from '../css/Inside.module.css';

const WIPE = 0.4; // how much of a feature's stretch of scrolling the next one takes to slide over it

/** What it can do, on one wide screen: scrolling draws each shot across the last, and the words stand below it, never on it. */
export default function Inside() {
  const track = useRef<HTMLDivElement>(null);
  const screen = useRef<HTMLDivElement>(null);
  const [now, setNow] = useState(0);

  useTravel(
    track,
    (p) => {
      const films = [...screen.current!.children] as HTMLVideoElement[];
      const still = isStill();
      const at = p * films.length;
      // how far across each has come, 0 to 1; the first is always there
      const over = films.map((_, i) => {
        const x = i ? Math.min(1, Math.max(0, (at - i + WIPE) / WIPE)) : 1;
        return still ? Math.round(x) : x;
      });
      films.forEach((v, i) => {
        v.style.setProperty('--off', (1 - over[i]!).toFixed(4));
        const on = !still && p > 0 && p < 1 && over[i]! > 0 && (over[i + 1] ?? 0) < 1;
        if (on && v.paused) v.play().catch(() => {});
        if (!on && !v.paused) v.pause();
      });
      setNow(over.filter((x) => x >= 0.5).length - 1);
    },
    0.6,
    0.8,
  );

  return (
    <section id="inside" className={styles.inside}>
      <h2>
        <Float text="What 20 MB can do." />
      </h2>
      <div ref={track} className={styles.track}>
        <div className={styles.stage}>
          <div ref={screen} className={styles.screen} aria-hidden="true">
            {INSIDE.map((f) => (
              <video key={f.clip} src={`/media/${f.clip}.mp4`} poster={`/media/${f.clip}.webp`} muted loop playsInline preload="none" />
            ))}
          </div>
          <ul className={styles.words}>
            {INSIDE.map((f, i) => (
              <li key={f.name} data-at={i === now ? 'here' : i < now ? 'gone' : 'next'}>
                <h3>{f.name}</h3>
                <p>{f.what}</p>
              </li>
            ))}
          </ul>
        </div>
      </div>
    </section>
  );
}
