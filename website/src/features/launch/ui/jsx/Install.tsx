import { useState } from 'react';
import Copy from '../../../../shared/ui/jsx/Copy';
import Float from '../../../../shared/ui/jsx/Float';
import Pill from '../../../../shared/ui/jsx/Pill';
import { AUTHOR, MARKET, REPO, SYSTEMS } from '../../content';
import { useComputer } from '../../hooks/computer';
import styles from '../css/Install.module.css';

/** The end: one command for the machine it is read on, with the whale back at sea behind it. */
export default function Install() {
  const [n, setN] = useState(useComputer().system);
  const it = SYSTEMS[n]!;
  return (
    <section id="install" className={styles.install}>
      <div className={styles.words}>
        <h2>
          <Float text="Take it." />
        </h2>
        <div className={styles.systems} role="group" aria-label="Your computer">
          {SYSTEMS.map((s, i) => (
            <button key={s.name} type="button" aria-pressed={i === n} onClick={() => setN(i)}>
              {s.name}
            </button>
          ))}
        </div>
        <Copy command={it.command} big />
        <p className={styles.note}>
          {it.where}. {it.note}
        </p>
        <p className={styles.files}>
          Or download, about 5 MB:{' '}
          {it.files.map((f) => (
            <a key={f.name} href={f.href}>
              {f.name}
            </a>
          ))}
        </p>
        <Pill href={REPO} text={REPO.replace('https://', '')} away />
      </div>
      <footer className={styles.foot}>
        <p>
          Built by{' '}
          <a href={AUTHOR} target="_blank" rel="noreferrer">
            Bhavya Dhanwani
          </a>
        </p>
        <p>
          <a href={MARKET} target="_blank" rel="noreferrer">
            Marketplace
          </a>
        </p>
        <p>
          <a href={REPO} target="_blank" rel="noreferrer">
            Source on GitHub
          </a>
          , MIT licensed
        </p>
        <p>An independent project, not affiliated with Docker, Inc.</p>
      </footer>
    </section>
  );
}
