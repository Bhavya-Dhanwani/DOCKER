import { useEffect, useRef } from 'react';
import styles from '../css/Float.module.css';

/**
 * A headline that floats: its letters surface one after another as it comes on screen, then lie on
 * the water like buoys. The mouse passing over them pushes one down and the wave runs along the rest.
 * Clicks go through it. Still for people who ask for reduced motion; screen readers get the plain words.
 */
export default function Float({ text, after = 0 }: { text: string; after?: number }) {
  const word = useRef<HTMLSpanElement>(null);

  useEffect(() => {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const el = word.current!;
    // y in ems, down is positive
    const letters = [...el.querySelectorAll<HTMLElement>(`.${styles.ch}`)].map((ch) => ({ ch, y: 1.1, v: 0 }));
    let since = 0; // seconds since it came in
    let last = 0;
    let raf = 0;
    let push: { x: number; y: number; by: number } | null = null;

    const frame = (now: number) => {
      const dt = Math.min(0.033, (now - last) / 1000);
      last = now;
      // the loader holds the page still while it covers it
      if (document.documentElement.style.overflow !== 'hidden') since += dt;
      const box = push && el.getBoundingClientRect();
      const em = push ? parseFloat(getComputedStyle(el).fontSize) : 1;
      for (let step = 0; step < 2; step++) {
        const was = letters.map((l) => l.y);
        letters.forEach((l, i) => {
          if (since < 0.1 + (after + i) * 0.06) return; // still under
          const [a, b] = [was[i - 1] ?? was[i]!, was[i + 1] ?? was[i]!];
          const level = 0.018 * Math.sin(since * 1.7 + (after + i) * 0.75);
          if (push && box) {
            const far = Math.hypot(push.x - box.left - l.ch.offsetLeft - l.ch.offsetWidth / 2, push.y - box.top - l.ch.offsetTop - em / 2) / (em * 0.5);
            l.v += push.by * Math.exp(-far * far);
          }
          l.v += ((level - l.y) * 70 + (Math.min(0.4, a) + Math.min(0.4, b) - 2 * Math.min(0.4, was[i]!)) * 90 - l.v * 5.5) * (dt / 2);
          l.y = Math.max(-0.22, l.y + l.v * (dt / 2));
        });
        push = null;
      }
      letters.forEach((l, i) => {
        const slope = Math.min(0.3, letters[i + 1]?.y ?? l.y) - Math.min(0.3, letters[i - 1]?.y ?? l.y);
        l.ch.style.transform = `translateY(${l.y.toFixed(4)}em) rotate(${(slope * 34).toFixed(2)}deg)`;
        l.ch.style.opacity = String(Math.min(1, Math.max(0, (1.1 - l.y) * 2.5)));
      });
      raf = requestAnimationFrame(frame);
    };

    const off = new AbortController();
    const feel = (e: PointerEvent) => {
      const by = Math.min(1.6, 0.25 + Math.hypot(e.movementX, e.movementY) * 0.05);
      push = { x: e.clientX, y: e.clientY, by: e.type === 'pointerdown' ? 3.2 : by };
    };
    addEventListener('pointermove', feel, { signal: off.signal, passive: true });
    addEventListener('pointerdown', feel, { signal: off.signal });
    const io = new IntersectionObserver(([e]) => {
      cancelAnimationFrame(raf);
      if (!e!.isIntersecting) return;
      last = performance.now();
      raf = requestAnimationFrame(frame);
    });
    io.observe(el);
    return () => {
      cancelAnimationFrame(raf);
      off.abort();
      io.disconnect();
    };
  }, [text, after]);

  let n = 0;
  return (
    <span ref={word} className={styles.word}>
      <span className={styles.sr}>{text}</span>
      <span aria-hidden="true">
        {text.split(' ').map((w, i) => (
          <span key={i}>
            {i > 0 && ' '}
            <span className={styles.whole}>
              {[...w].map((ch) => (
                <span key={n++} className={styles.ch}>
                  {ch}
                </span>
              ))}
            </span>
          </span>
        ))}
      </span>
    </span>
  );
}
