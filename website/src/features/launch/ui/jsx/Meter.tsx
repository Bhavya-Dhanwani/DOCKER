import { useEffect, useRef } from 'react';
import styles from '../css/Meter.module.css';

/** Beside the scrollbar: reading the page installs it, from 0 to 20 MB. */
export default function Meter() {
  const el = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    let raf = 0;
    const look = () => {
      raf = 0;
      const p = Math.min(1, scrollY / (document.documentElement.scrollHeight - innerHeight));
      el.current!.textContent = `${(p * 20).toFixed(1)} MB`;
      el.current!.style.translate = `0 ${(p * (innerHeight - 24)).toFixed(1)}px`;
      el.current!.toggleAttribute('data-on', scrollY > innerHeight * 0.3);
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
  }, []);
  return <span ref={el} className={styles.meter} aria-hidden="true" />;
}
