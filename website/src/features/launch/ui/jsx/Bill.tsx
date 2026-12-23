import { useRef } from 'react';
import { isStill, useTravel } from '../../../../shared/hooks/motion';
import Pill from '../../../../shared/ui/jsx/Pill';
import { BILL, REPO } from '../../content';
import styles from '../css/Bill.module.css';

/**
 * Every other benchmark on a shop's receipt, the lost ones too. The printer stays at the bottom of the
 * screen and scrolling feeds the paper up out of it, so it is read from its first line to its last;
 * then it is torn off.
 */
export default function Bill() {
  const track = useRef<HTMLDivElement>(null);
  const slip = useRef<HTMLDivElement>(null);
  useTravel(track, (p) => {
    const el = slip.current!;
    const out = isStill() ? 1 : Math.min(1, 0.12 + p); // its name shows before the first turn of the wheel
    const torn = isStill() ? 0 : Math.min(1, Math.max(0, (p - 0.9) / 0.07));
    const fit = Math.min(1, (el.parentElement!.clientHeight - 56) / el.offsetHeight); // all of it shows at the end, on low screens too
    el.style.transform = `translate3d(0, ${((1 - out) * el.offsetHeight * fit - torn * 34).toFixed(2)}px, 0) rotate(${(torn * -1.6).toFixed(3)}deg) scale(${fit.toFixed(4)})`;
  });

  return (
    <section className={styles.bill} data-bright>
      <div className={styles.words}>
        <h2>The whole bill, losses included.</h2>
        <p>
          Both engines on one Windows 11 ARM laptop, one after the other. One run on one machine, so read it as a hint and not a promise.
        </p>
        <Pill href={`${REPO}#benchmarks`} text="How it was measured" away />
      </div>
      <div ref={track} className={styles.track}>
        <div className={styles.printer}>
          <div className={styles.mouth}>
          <div ref={slip} className={styles.slip}>
            <p className={styles.shop}>Sasta Docker</p>
            <p className={styles.small}>Lower is better</p>
            <table>
              <thead>
                <tr>
                  <th scope="col">Item</th>
                  <th scope="col">Desktop</th>
                  <th scope="col">Sasta</th>
                </tr>
              </thead>
              <tbody>
                {BILL.map((l) => (
                  <tr key={l.what} data-lost={l.note?.includes('wins') || undefined}>
                    <th scope="row">
                      {l.what}
                      {l.note && <small>{l.note}</small>}
                    </th>
                    <td>{l.theirs}</td>
                    <td>{l.ours}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className={styles.total}>
              <span>To pay</span>
              <span>₹0</span>
            </p>
            <p className={styles.small}>MIT licensed. No returns, nothing was sold.</p>
            <div className={styles.code} aria-hidden="true">
              {[...'sasta docker 1.0.1 rust'].flatMap((c, i) => [<i key={i} style={{ width: 1 + (c.charCodeAt(0) % 4) }} />, <i key={`${i}b`} style={{ width: 1 + (c.charCodeAt(0) % 3) }} />])}
            </div>
          </div>
          </div>
          <div className={styles.slot} />
        </div>
      </div>
    </section>
  );
}
