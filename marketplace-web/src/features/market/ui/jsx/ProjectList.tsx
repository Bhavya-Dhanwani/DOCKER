import Link from 'next/link';
import Notice from '@/shared/ui/jsx/Notice';
import type { Listed, Sort } from '@/shared/types/market';
import styles from '../css/ProjectList.module.css';
import ProjectRow from './ProjectRow';
import { listLink } from './Toolbar';

interface Props {
  items: Listed[];
  more: boolean;
  sort: Sort;
  q: string;
  page: number;
  size: number;
}

export default function ProjectList({ items, more, sort, q, page, size }: Props) {
  if (!items.length)
    return q ? (
      <Notice title={`Nothing found for "${q}"`}>
        <p>It may still run: docker try takes any public GitHub link.</p>
      </Notice>
    ) : (
      <Notice title={sort === 'trending' ? 'No likes this week yet' : 'No projects yet'}>
        <p>{sort === 'trending' ? 'Like a project and it shows up here.' : 'Yours could be the first.'}</p>
      </Notice>
    );
  return (
    <>
      <ol>
        {items.map((p, i) => (
          <ProjectRow key={p.name} project={p} place={(page - 1) * size + i + 1} />
        ))}
      </ol>
      {(page > 1 || more) && (
        <nav aria-label="Pages" className={styles.pages}>
          {page > 1 && <Link href={listLink(sort, q, page - 1)}>Back</Link>}
          {more && <Link href={listLink(sort, q, page + 1)}>More projects</Link>}
        </nav>
      )}
    </>
  );
}
