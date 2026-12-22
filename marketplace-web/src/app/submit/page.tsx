import SubmitPage from '@/features/submit/ui/jsx/SubmitPage';

export const metadata = { title: 'Add your project' };

/** `docker try add` opens this page with what it knows: ?link=&name=&what= */
export default async function Page({ searchParams }: { searchParams: Promise<Record<string, string | string[] | undefined>> }) {
  const s = await searchParams;
  const given = Object.fromEntries((['link', 'name', 'what'] as const).flatMap((k) => (typeof s[k] === 'string' && s[k] ? [[k, s[k].slice(0, 300)]] : [])));
  return <SubmitPage given={given} />;
}
