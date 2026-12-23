import { useRef, useState, type PointerEvent } from 'react';
import { isStill, useTravel } from '../../../../shared/hooks/motion';
import Float from '../../../../shared/ui/jsx/Float';
import { APP } from '../../content';
import styles from '../css/AppTour.module.css';

const SHOTS = {
  containers: 'The Sasta Docker desktop app: a list of containers with live memory, and stop, logs and shell buttons',
  live: 'The Live tab: memory, disk and CPU of every container, with a chart of the last two minutes',
  kubernetes: 'The Kubernetes tab: a running cluster and its nodes',
};

/** The real app's window: it leans towards the mouse, and scrolling goes through its screens. */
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
            {Object.entries(SHOTS).map(([shot, alt]) => (
              <img
                key={shot}
                src={`/media/app-${shot}.webp`}
                width="1280"
                height="800"
                loading="lazy"
                alt={alt}
                aria-hidden={shot !== it.shot}
                data-on={shot === it.shot || undefined}
                style={shot === it.shot ? { transformOrigin: `${it.x}% ${it.y}%`, transform: `scale(${it.zoom})` } : undefined}
              />
            ))}
          </div>
        </div>
      </div>
      </div>
    </section>
  );
}
