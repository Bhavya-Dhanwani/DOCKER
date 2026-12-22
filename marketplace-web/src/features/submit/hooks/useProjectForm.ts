'use client';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useRouter } from 'next/navigation';
import { useEffect, useState, type FormEvent } from 'react';
import { ApiError } from '@/shared/api/axiosClient';
import type { Managed } from '@/shared/types/market';
import { nameProblem, submitProject, updateProject } from '../api/submit.api';

/** What `docker try add` already knows. */
export type Given = Partial<Record<'link' | 'name' | 'what', string>>;

const start = (old?: Managed, given: Given = {}) => {
  const v = old?.live;
  const tail = v && v.ref + (v.dir && `:${v.dir}`);
  return { name: old?.name ?? given.name ?? '', link: v ? `https://github.com/${v.owner}/${v.repo}${tail && `#${tail}`}` : (given.link ?? ''), what: v?.what ?? given.what ?? '', note: v?.note ?? '', open: v?.open ? String(v.open) : '' };
};

/** The form for a new project, or to change `old`. */
export function useProjectForm(old: Managed | undefined, given: Given | undefined, onDone?: () => void) {
  const router = useRouter();
  const [form, setForm] = useState(() => start(old, given));
  const [asked, setAsked] = useState('');
  useEffect(() => {
    const t = setTimeout(() => setAsked(old ? '' : form.name), 300);
    return () => clearTimeout(t);
  }, [form.name, old]);
  const name = useQuery({ queryKey: ['name', asked], queryFn: () => nameProblem(asked), enabled: asked.length > 1, staleTime: 10_000 });
  const send = useMutation({
    mutationFn: () => {
      const draft = { link: form.link, what: form.what, note: form.note, open: form.open ? Number(form.open) : null };
      return old ? updateProject(old.name, draft) : submitProject(form.name, draft);
    },
    onSuccess: () => (onDone ? onDone() : router.push(`/p/${form.name}`)),
  });
  const error = send.error instanceof ApiError ? send.error : null;
  const current = asked === form.name && asked.length > 1;
  return {
    form,
    set: (key: keyof typeof form) => (value: string) => {
      send.reset();
      setForm((f) => ({ ...f, [key]: key === 'name' ? value.toLowerCase() : value }));
    },
    submit: (e: FormEvent) => {
      e.preventDefault();
      send.mutate();
    },
    busy: send.isPending,
    /** The problem with one input, or without a name: with the whole thing. */
    problem: (key?: string) => (error?.field === key ? error?.message : undefined),
    nameProblem: current ? (name.data ?? undefined) : undefined,
    nameFree: current && name.data === null,
  };
}
