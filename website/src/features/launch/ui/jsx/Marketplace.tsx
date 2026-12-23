import Copy from '../../../../shared/ui/jsx/Copy';
import Pill from '../../../../shared/ui/jsx/Pill';
import { MARKET, SHELF } from '../../content';
import styles from '../css/Marketplace.module.css';

/** `docker try`: the marketplace's own apps as cards, each with the command that starts it. */
export default function Marketplace() {
  return (
    <section id="marketplace" className={styles.market}>
      <div className={styles.top}>
        <h2>Run any app with one command.</h2>
        <p>It opens in your browser. Ctrl+C stops it and deletes it with its data.</p>
      </div>
      <ul className={styles.grid}>
        {SHELF.map((a) => (
          <li key={a.name}>
            <h3>{a.name}</h3>
            <p>{a.what}</p>
            <Copy command={`docker try ${a.name}`} />
          </li>
        ))}
      </ul>
      <div className={styles.more}>
        <p>
          Any public GitHub repository works too: <code>docker try owner/repo</code>. Nobody checks other people's projects first, so run only code you trust.
        </p>
        <div className={styles.doors}>
          <Pill href={MARKET} text="Open the marketplace" away />
          <a href={`${MARKET}/submit`} target="_blank" rel="noreferrer">
            Add your project
          </a>
        </div>
      </div>
    </section>
  );
}
