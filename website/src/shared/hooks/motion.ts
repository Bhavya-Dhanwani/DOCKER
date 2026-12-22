import { useEffect, type RefObject } from 'react';

export const isStill = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

/**
 * Calls `tell` with how far an element has travelled, 0 to 1, whenever that changes: 0 when its top
 * reaches `from` screens down, 1 when its bottom reaches `to` screens down.
 */
export function useTravel(ref: RefObject<HTMLElement | null>, tell: (p: number) => void, from = 0, to = 1) {
  useEffect(() => {
    let raf = 0;
    let was = -1;
    const look = () => {
      const r = ref.current!.getBoundingClientRect();
      const way = r.height - (to - from) * innerHeight;
      const p = Math.min(1, Math.max(0, (from * innerHeight - r.top) / way));
      if (p !== was) tell((was = p));
      raf = 0;
    };
    const ask = () => (raf ||= requestAnimationFrame(look));
    look();
    addEventListener('scroll', ask, { passive: true });
    addEventListener('resize', ask);
    return () => {
      cancelAnimationFrame(raf);
      removeEventListener('scroll', ask);
      removeEventListener('resize', ask);
    };
  }, [ref, tell, from, to]);
}
