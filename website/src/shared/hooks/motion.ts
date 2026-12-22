import { useEffect, useRef, type RefObject } from 'react';

export const isStill = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

// everyone who follows the scroll: all are measured first and told after, so the page is laid out once a frame
const lookers = new Set<() => (() => void) | undefined>();
let raf = 0;
/** Lenis calls this the moment it scrolls, so what follows the scroll is never a frame behind it. */
export const travel = () => {
  raf = 0;
  for (const tell of [...lookers].map((look) => look())) tell?.();
};
const ask = () => (raf ||= requestAnimationFrame(travel));

/**
 * Calls `tell` with how far an element has travelled, 0 to 1, whenever that changes: 0 when its top
 * reaches `from` screens down, 1 when its bottom reaches `to` screens down.
 */
export function useTravel(ref: RefObject<HTMLElement | null>, tell: (p: number) => void, from = 0, to = 1) {
  const latest = useRef(tell);
  useEffect(() => void (latest.current = tell));
  useEffect(() => {
    let was = -1;
    const look = () => {
      const r = ref.current!.getBoundingClientRect();
      const way = r.height - (to - from) * innerHeight;
      const p = Math.min(1, Math.max(0, (from * innerHeight - r.top) / way));
      if (p !== was) return () => latest.current((was = p));
    };
    look()?.();
    if (!lookers.size) {
      addEventListener('scroll', ask, { passive: true });
      addEventListener('resize', ask);
    }
    lookers.add(look);
    return () => {
      lookers.delete(look);
      if (lookers.size) return;
      removeEventListener('scroll', ask);
      removeEventListener('resize', ask);
    };
  }, [ref, from, to]);
}
