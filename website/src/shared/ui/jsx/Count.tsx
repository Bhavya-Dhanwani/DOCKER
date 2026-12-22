import { useEffect, useRef } from 'react';
import { isStill } from '../../hooks/motion';

/** A number that runs to its new value. */
export default function Count({ to }: { to: number }) {
  const el = useRef<HTMLSpanElement>(null);
  const now = useRef(to);
  useEffect(() => {
    const [from, start] = [now.current, performance.now()];
    let raf = 0;
    const tick = (t: number) => {
      const x = isStill() ? 1 : Math.min(1, (t - start) / 900);
      now.current = Math.round(from + (to - from) * (1 - (1 - x) ** 4));
      el.current!.textContent = now.current.toLocaleString('en-US');
      if (x < 1) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [to]);
  return <span ref={el}>{to.toLocaleString('en-US')}</span>;
}
