import { useEffect, useRef, useState, type RefObject } from 'react';
import { isStill } from '../../../../shared/hooks/motion';
import type { Stage } from '../../scene/stage';
import styles from '../css/Scene.module.css';

interface SceneProps {
  stage: RefObject<Stage | null>;
  onReady: () => void;
}

/** The canvas behind the page, and the pill by the mouse that says the whale can be touched. */
export default function Scene({ stage, onReady }: SceneProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const pill = useRef<HTMLSpanElement>(null);
  const [flat, setFlat] = useState(false);

  useEffect(() => {
    let off = false;
    const point = (e: PointerEvent) => (pill.current!.style.translate = `${e.clientX + 14}px ${e.clientY + 14}px`);
    addEventListener('pointermove', point, { passive: true });
    import('../../scene/stage')
      .then(({ Stage }) => {
        if (off) return;
        stage.current = new Stage(canvas.current!, isStill());
        stage.current.onhover = (over) => {
          pill.current!.toggleAttribute('data-on', over);
          document.documentElement.style.cursor = over ? 'grab' : '';
        };
      })
      .catch((e) => {
        console.warn('No 3D here:', e);
        setFlat(true); // the logo stands in for the whale
      })
      .finally(() => off || onReady());
    return () => {
      off = true;
      removeEventListener('pointermove', point);
      stage.current?.end();
      stage.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once
  }, []);

  return (
    <>
      <canvas ref={canvas} className={styles.canvas} aria-hidden="true" />
      {flat && <img className={styles.flat} src="/media/whale.webp" alt="" />}
      <span ref={pill} className={styles.pill} aria-hidden="true">
        Poke it, or spin it
      </span>
    </>
  );
}
