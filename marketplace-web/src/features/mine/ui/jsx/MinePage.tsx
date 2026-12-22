'use client';
import { signInLink, useMe } from '@/shared/hooks/useMe';
import { ButtonLink } from '@/shared/ui/jsx/Button';
import Notice from '@/shared/ui/jsx/Notice';
import Title from '@/shared/ui/jsx/Title';
import { useMine } from '../../hooks/useMine';
import MineRow from './MineRow';

export default function MinePage() {
  const { data: me } = useMe();
  const { list, withdraw, refresh } = useMine(!!me?.user);
  const problem = list.error ?? withdraw.error;
  return (
    <>
      <Title text="My projects" />
      {me && !me.user && (
        <Notice title="Sign in to see your projects">
          <ButtonLink look="main" href={signInLink('/mine')}>
            Sign in with GitHub
          </ButtonLink>
        </Notice>
      )}
      {problem && <Notice title={problem.message} />}
      {list.data?.length === 0 && (
        <Notice title="You have not added a project yet">
          <ButtonLink look="main" href="/submit">
            Add your project
          </ButtonLink>
        </Notice>
      )}
      <ul>
        {list.data?.map((p) => (
          <MineRow key={p.name} project={p} busy={withdraw.isPending} onRemove={() => withdraw.mutate(p.name)} onChanged={refresh} />
        ))}
      </ul>
    </>
  );
}
