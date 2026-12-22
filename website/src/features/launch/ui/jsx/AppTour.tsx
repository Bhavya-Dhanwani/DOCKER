import { useRef, useState, type PointerEvent } from 'react';
import { isStill, useTravel } from '../../../../shared/hooks/motion';
import Float from '../../../../shared/ui/jsx/Float';
import { APP } from '../../content';
import styles from '../css/AppTour.module.css';

/** The real app's window: it leans towards the mouse, and scrolling moves in on one part after another. */
export default function AppTour() {
  const [n, setN] = useState(0);
  const frame = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLElement>(null);
  const it = APP[n]!;
  useTravel(box, (p) => setN(Math.min(APP.length - 1, Math.floor(p * APP.length))));
  const go = (i: number) => {
    const el = box.current!;
    scrollTo({ top: el.offsetTop + ((i + 0.5) / APP.length) * (el.offsetHeight - innerHeight) });
  };

  const lean = (e: PointerEvent) => {
    if (e.pointerType !== 'mouse' || isStill()) return;
    const r = frame.current!.getBoundingClientRect();
    frame.current!.style.setProperty('--rx', `${((r.top + r.height / 2 - e.clientY) / innerHeight) * 9}deg`);
    frame.current!.style.setProperty('--ry', `${((e.clientX - r.left - r.width / 2) / innerWidth) * 12}deg`);
  };
  const rest = () => ['--rx', '--ry'].forEach((v) => frame.current!.style.setProperty(v, '0deg'));

  return (
    <section ref={box} id="app" className={styles.track} data-bright onPointerMove={lean} onPointerLeave={rest}>
      <div className={styles.app}>
      <h2>
        <Float text="Or just click." />
      </h2>
      <div className={styles.row}>
        <ul className={styles.list}>
          {APP.map((a, i) => (
            <li key={a.name}>
              <button type="button" aria-pressed={i === n} onClick={() => go(i)}>
                <strong>{a.name}</strong>
                <span>{a.what}</span>
              </button>
            </li>
          ))}
        </ul>
        <div className={styles.deep}>
          <div ref={frame} className={styles.frame}>
            <img
              src="/media/app.webp"
              width="1280"
              height="800"
              loading="lazy"
              alt="The Sasta Docker desktop app: a list of containers with live memory, start, stop, logs and shell buttons"
              style={{ transformOrigin: `${it.x}% ${it.y}%`, transform: `scale(${it.zoom})` }}
            />
          </div>
        </div>
      </div>
      </div>
    </section>
  );
}
