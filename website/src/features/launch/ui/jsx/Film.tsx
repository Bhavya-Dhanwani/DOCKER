import { useEffect, useRef } from 'react';
import { isStill, useTravel } from '../../../../shared/hooks/motion';
import styles from '../css/Film.module.css';

/** The launch film: a small tilted card between two halves of a sentence that pushes them apart until it fills the screen. */
export default function Film() {
  const box = useRef<HTMLElement>(null);
  const film = useRef<HTMLVideoElement>(null);
  useTravel(box, (p) => box.current!.style.setProperty('--p', String(isStill() ? 1 : Math.min(1, p * 1.25))));

  useEffect(() => {
    const v = film.current!;
    const io = new IntersectionObserver(([e]) => (e!.isIntersecting && !isStill() ? v.play().catch(() => {}) : v.pause()), { threshold: 0.1 });
    io.observe(v);
    // it has sound, but only for those who asked for the full screen
    const quiet = () => document.fullscreenElement !== v && (v.muted = true);
    document.addEventListener('fullscreenchange', quiet);
    v.addEventListener('webkitendfullscreen', quiet);
    return () => {
      io.disconnect();
      document.removeEventListener('fullscreenchange', quiet);
      v.removeEventListener('webkitendfullscreen', quiet);
    };
  }, []);

  const full = () => {
    const v = film.current!;
    v.currentTime = 0;
    v.muted = false;
    v.play().catch(() => {});
    if (v.requestFullscreen) v.requestFullscreen().catch(() => (v.muted = true));
    else (v as unknown as { webkitEnterFullscreen?(): void }).webkitEnterFullscreen?.(); // iPhone
  };

  return (
    <section ref={box} className={styles.track} aria-label="The launch film">
      <div className={styles.stage}>
        <p className={styles.left}>Same cargo,</p>
        <p className={styles.right}>lighter whale.</p>
        <div className={styles.card}>
          <video ref={film} src="/media/film.mp4" poster="/media/film.webp" muted loop playsInline preload="metadata" controls={isStill()} />
        </div>
        <button type="button" className={styles.full} onClick={full}>
          Watch it full screen
        </button>
      </div>
    </section>
  );
}
