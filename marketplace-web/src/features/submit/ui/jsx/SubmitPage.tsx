'use client';
import { signInLink, useMe } from '@/shared/hooks/useMe';
import { ButtonLink } from '@/shared/ui/jsx/Button';
import Copy from '@/shared/ui/jsx/Copy';
import Title from '@/shared/ui/jsx/Title';
import styles from '../css/SubmitPage.module.css';
import type { Given } from '../../hooks/useProjectForm';
import ProjectForm from './ProjectForm';

export default function SubmitPage({ given }: { given: Given }) {
  const query = new URLSearchParams(given).toString();
  const { data: me } = useMe();
  return (
    <>
      <Title text="Add your project">
        <p>It is listed at once. We keep only the link: your code stays on GitHub, and people start it with one command.</p>
      </Title>
      <div className={styles.halves}>
        <div>
          {me?.user && <ProjectForm given={given} />}
          {me && !me.user && (
            <div className={styles.sign}>
              <p>Sign in so that the project is yours to change later. We see your public GitHub profile, nothing else.</p>
              <ButtonLink look="main" href={signInLink(query ? `/submit?${query}` : '/submit')}>
                Sign in with GitHub
              </ButtonLink>
            </div>
          )}
        </div>
        <aside className={styles.side}>
          <h2>Quicker from your terminal</h2>
          <p>In the folder of your project. It fills in this form for you:</p>
          <Copy command="docker try add" />
          <h2>Check that it starts</h2>
          <Copy command="docker try you/my-app" />
          <ul>
            <li>It has a compose file, a Dockerfile or Kubernetes files, or it is in a language docker init knows.</li>
            <li>It starts without settings that must be filled in first.</li>
            <li>It does not ask for access to the computer.</li>
          </ul>
          <h2>After that</h2>
          <p>Push to GitHub as usual: people always get your newest code. To choose the moment yourself, link to a version, like you/my-app#v1.0. Projects that harm people are taken off the list.</p>
        </aside>
      </div>
    </>
  );
}
