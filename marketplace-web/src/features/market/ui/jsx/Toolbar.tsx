import Form from 'next/form';
import Link from 'next/link';
import { SORTS, type Sort } from '@/shared/types/market';
import styles from '../css/Toolbar.module.css';

const NAMES: Record<Sort, string> = { popular: 'Most liked', trending: 'This week', new: 'New' };

/** The address of a list; the usual values stay out of it. */
export const listLink = (sort: Sort, q: string, page = 1) => {
  const query = new URLSearchParams({ ...(sort !== 'popular' && { sort }), ...(q && { q }), ...(page > 1 && { page: String(page) }) }).toString();
  return query ? `/?${query}` : '/';
};

export default function Toolbar({ sort, q }: { sort: Sort; q: string }) {
  return (
    <div className={styles.bar}>
      <nav aria-label="Order" className={styles.sorts}>
        {SORTS.map((s) => (
          <Link key={s} href={listLink(s, q)} scroll={false} aria-current={s === sort ? 'true' : undefined}>
            {NAMES[s]}
          </Link>
        ))}
      </nav>
      <Form action="/" scroll={false} className={styles.search} role="search">
        {sort !== 'popular' && <input type="hidden" name="sort" value={sort} />}
        <input key={q} type="search" name="q" defaultValue={q} maxLength={40} placeholder="Search projects" aria-label="Search projects" />
        <button type="submit">Search</button>
      </Form>
    </div>
  );
}
