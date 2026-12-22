import { useEffect, useRef } from 'react';
import Pill from '../../../../shared/ui/jsx/Pill';
import Roll from '../../../../shared/ui/jsx/Roll';
import { LINKS, REPO } from '../../content';
import styles from '../css/Nav.module.css';

/** The bar on top. It leaves while the page scrolls down, comes back on the way up, and takes its colour from the section below. */
export default function Nav() {
  const bar = useRef<HTMLElement>(null);

  useEffect(() => {
    let was = scrollY;
    const look = () => {
      const el = bar.current!;
      if (Math.abs(scrollY - was) > 4) {
        el.toggleAttribute('data-away', scrollY > was && scrollY > innerHeight * 0.4);
        was = scrollY;
      }
      const under = [...document.querySelectorAll<HTMLElement>('main > section')].findLast((s) => s.getBoundingClientRect().top <= 40);
      el.toggleAttribute('data-ink', !!under?.hasAttribute('data-bright'));
    };
    look();
    addEventListener('scroll', look, { passive: true });
    return () => removeEventListener('scroll', look);
  }, []);

  return (
    <header ref={bar} className={styles.top}>
      <a href="#top" className={styles.brand}>
        <img src="/media/whale.webp" alt="" width="44" height="38" />
        <span>Sasta Docker</span>
      </a>
      <nav aria-label="Main" className={styles.nav}>
        <ul className={styles.links}>
          {[...LINKS, { href: REPO, label: 'GitHub' }].map((l) => (
            <li key={l.href}>
              <a href={l.href}>
                <Roll text={l.label} />
              </a>
            </li>
          ))}
        </ul>
        <Pill href="#install" text="Install" />
        <button type="button" className={styles.more} popoverTarget="menu" aria-label="Menu">
          <span />
          <span />
        </button>
      </nav>
      <div id="menu" popover="auto" className={styles.menu}>
        <button type="button" className={styles.more} popoverTarget="menu" popoverTargetAction="hide" aria-label="Close menu">
          <span />
          <span />
        </button>
        {[...LINKS, { href: '#install', label: 'Install' }, { href: REPO, label: 'GitHub' }].map((l) => (
          <a key={l.href} href={l.href} onClick={() => document.getElementById('menu')!.hidePopover()}>
            {l.label}
          </a>
        ))}
      </div>
    </header>
  );
}
