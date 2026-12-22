'use client';
import Link from 'next/link';
import { usePathname } from 'next/navigation';
import { signInLink, useMe, useSignOut } from '@/shared/hooks/useMe';
import styles from '../css/Header.module.css';
import Button, { ButtonLink } from './Button';

export default function Header() {
  const path = usePathname();
  const { data: me, isPending } = useMe();
  const signOut = useSignOut();
  const links = [
    { href: '/', text: 'Projects' },
    { href: '/submit', text: 'Add yours' },
    ...(me?.user ? [{ href: '/mine', text: 'My projects' }] : []),
    ...(me?.user?.admin ? [{ href: '/admin', text: 'Admin' }] : []),
  ];
  return (
    <header className={styles.header}>
      <Link href="/" className={styles.brand}>
        <img src="/whale.webp" alt="" width="40" height="35" />
        <span>Sasta Docker</span>
      </Link>
      <nav aria-label="Main" className={styles.nav}>
        {links.map((l) => (
          <Link key={l.href} href={l.href} aria-current={path === l.href ? 'page' : undefined}>
            {l.text}
          </Link>
        ))}
      </nav>
      <div className={styles.you} data-wait={isPending || undefined}>
        {me?.user ? (
          <>
            <img src={me.user.avatar} alt={me.user.login} title={me.user.login} width="32" height="32" />
            <Button onClick={() => signOut.mutate()} disabled={signOut.isPending}>
              Sign out
            </Button>
          </>
        ) : (
          <ButtonLink href={signInLink(path)}>Sign in with GitHub</ButtonLink>
        )}
      </div>
    </header>
  );
}
