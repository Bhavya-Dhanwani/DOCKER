'use client';
import type { ReactNode } from 'react';
import { useAct, useProjects, useRemove } from '../../hooks/useAdmin';
import Problem from './Problem';
import ProjectLine from './ProjectLine';

/** Projects with everything an admin can do to them. */
export default function ProjectTable({ view, q, empty }: { view: 'all' | 'reported'; q: string; empty: ReactNode }) {
  const { data, error } = useProjects(view, q);
  const act = useAct();
  const remove = useRemove();
  return (
    <>
      <Problem error={error ?? act.error ?? remove.error} />
      {data?.length === 0 && empty}
      <ul>
        {data?.map((p) => (
          <ProjectLine key={p.name} project={p} busy={act.isPending || remove.isPending} act={(action) => act.mutateAsync({ name: p.name, action })} remove={() => remove.mutate(p.name)} />
        ))}
      </ul>
    </>
  );
}
