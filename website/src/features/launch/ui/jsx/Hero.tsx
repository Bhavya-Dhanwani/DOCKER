import { useRef } from 'react';
import { useTravel } from '../../../../shared/hooks/motion';
import Copy from '../../../../shared/ui/jsx/Copy';
import Float from '../../../../shared/ui/jsx/Float';
import { useComputer } from '../../hooks/computer';
import styles from '../css/Hero.module.css';
import Download from './Download';

/** Its name, the whale, and how to get it on the computer this is read on. Scrolling turns the whale round (stage.ts) and sends the two halves of the name off the screen. */
export default function Hero() {
  const box = useRef<HTMLElement>(null);
  const mine = useComputer();
  useTravel(box, (p) => box.current!.style.setProperty('--p', p.toFixed(4)));
  return (
    <section ref={box} id="top" className={styles.track}>
      <div className={styles.hero}>
        <h1 className={styles.name}>
          <span>
            <Float text="Sasta" />
          </span>
          <span>
            <Float text="Docker" after={5} />
          </span>
        </h1>

        <div className={styles.foot}>
          <p className={styles.line}>Docker, rebuilt in Rust. 20 MB, not 3,670.</p>
          <div className={styles.get}>
            <Download {...mine} />
            {!mine.phone && <Copy command={mine.it.command} />}
          </div>
          <p className={styles.note}>
            {mine.phone ? 'Free, for Windows, macOS and Linux.' : `${mine.it.where} on this ${mine.it.name} computer. `}
            {!mine.phone && <a href="#install">Using something else?</a>}
          </p>
        </div>
      </div>
    </section>
  );
}
