'use client';
import Notice from '@/shared/ui/jsx/Notice';
import { useSearch } from '../../hooks/useAdmin';
import ProjectTable from './ProjectTable';
import Search from './Search';

export default function Projects() {
  const { typed, setTyped, q } = useSearch();
  return (
    <>
      <Search label="Name or person" value={typed} onText={setTyped} />
      <ProjectTable view="all" q={q} empty={<Notice title={q ? 'Nothing found' : 'No projects yet'}>{!q && <p>Settings can bring in the ready-made apps.</p>}</Notice>} />
    </>
  );
}
