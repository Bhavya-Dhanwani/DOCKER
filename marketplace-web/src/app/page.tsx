import { unstable_cache } from 'next/cache';
import ProjectList from '@/features/market/ui/jsx/ProjectList';
import Toolbar from '@/features/market/ui/jsx/Toolbar';
import { PAGE, projectService } from '@/server/modules/projects/project.service';
import { SORTS, type Sort } from '@/shared/types/market';
import Copy from '@/shared/ui/jsx/Copy';
import Notice from '@/shared/ui/jsx/Notice';
import Title from '@/shared/ui/jsx/Title';

// the lists everyone sees are read from the database once a minute, not once a visitor
const kept = unstable_cache((sort: Sort, page: number) => projectService.list(sort, '', page), ['list'], { revalidate: 60, tags: ['list'] });

const FAILED: Record<string, string> = { failed: 'Signing in did not work. Try it again.', blocked: 'This account is blocked.' };

export default async function Home({ searchParams }: { searchParams: Promise<Record<string, string | string[] | undefined>> }) {
  const s = await searchParams;
  const word = (key: string) => (typeof s[key] === 'string' ? s[key] : '');
  const sort = SORTS.find((x) => x === word('sort')) ?? 'popular';
  const q = word('q').trim().slice(0, 40);
  const page = Math.min(Math.max(Math.trunc(Number(word('page'))) || 1, 1), 1000);
  const failed = FAILED[word('signin')];
  const list = await (q ? projectService.list(sort, q, page) : kept(sort, page));
  return (
    <>
      {failed && <Notice title={failed} />}
      <Title text="Start a project with one command">
        <p>Nothing to clone, nothing to install. It runs in a container, opens in your browser, and is gone when you press Ctrl+C.</p>
        <Copy command="docker try n8n" big />
      </Title>
      <Toolbar sort={sort} q={q} />
      <ProjectList {...list} sort={sort} q={q} page={page} size={PAGE} />
    </>
  );
}
