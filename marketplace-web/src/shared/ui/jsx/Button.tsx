import type { ButtonHTMLAttributes, ReactNode } from 'react';
import styles from '../css/Button.module.css';

type Look = 'main' | 'plain' | 'danger';

export default function Button({ look = 'plain', ...rest }: { look?: Look } & ButtonHTMLAttributes<HTMLButtonElement>) {
  return <button type="button" {...rest} className={styles.button} data-look={look} />;
}

/** A link that looks like one. A plain <a>: signing in leaves the site. */
export function ButtonLink({ look = 'plain', href, children }: { look?: Look; href: string; children: ReactNode }) {
  return (
    <a href={href} className={styles.button} data-look={look}>
      {children}
    </a>
  );
}
