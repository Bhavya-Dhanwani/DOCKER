import type { Metadata } from 'next';
import { notFound } from 'next/navigation';
import { cache } from 'react';
import ProjectDetail from '@/features/market/ui/jsx/ProjectDetail';
import { projectService } from '@/server/modules/projects/project.service';

type Props = { params: Promise<{ name: string }> };

// asked twice for one page: for its title and for its content
const find = cache((name: string) => projectService.one(name));

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const p = await find((await params).name);
  return p ? { title: p.name, description: p.what } : {};
}

export default async function Page({ params }: Props) {
  const p = await find((await params).name);
  if (!p) notFound();
  return <ProjectDetail project={p} />;
}
