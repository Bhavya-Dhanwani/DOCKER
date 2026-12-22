'use client';
import { useState } from 'react';
import { signInLink, useMe } from '@/shared/hooks/useMe';
import { ButtonLink } from '@/shared/ui/jsx/Button';
import Notice from '@/shared/ui/jsx/Notice';
import Title from '@/shared/ui/jsx/Title';
import { useTotals } from '../../hooks/useAdmin';
import styles from '../css/AdminPage.module.css';
import Projects from './Projects';
import Log from './Log';
import People from './People';
import Reported from './Reported';
import Settings from './Settings';

const TABS = { projects: Projects, reported: Reported, people: People, log: Log, settings: Settings };
type Tab = keyof typeof TABS;

function Panel() {
  const [tab, setTab] = useState<Tab>('projects');
  const { data: n } = useTotals();
  const names: Record<Tab, string> = { projects: `Projects ${n?.live ?? ''}`, reported: `Reported ${n?.reported ?? ''}`, people: `People ${n?.people ?? ''}`, log: 'History', settings: 'Settings' };
  const Shown = TABS[tab];
  return (
    <>
      <div role="tablist" aria-label="Admin" className={styles.tabs}>
        {(Object.keys(TABS) as Tab[]).map((t) => (
          <button key={t} type="button" role="tab" aria-selected={t === tab} onClick={() => setTab(t)}>
            {names[t]}
          </button>
        ))}
      </div>
      <div role="tabpanel">
        <Shown />
      </div>
    </>
  );
}

export default function AdminPage() {
  const { data: me } = useMe();
  if (!me) return null;
  if (!me.user)
    return (
      <Notice title="Sign in to open the admin panel">
        <ButtonLink look="main" href={signInLink('/admin')}>
          Sign in with GitHub
        </ButtonLink>
      </Notice>
    );
  if (!me.user.admin) return <Notice title="This page is for admins" />;
  return (
    <>
      <Title text="Admin" />
      <Panel />
    </>
  );
}
