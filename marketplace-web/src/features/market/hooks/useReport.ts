'use client';
import { useMutation } from '@tanstack/react-query';
import { usePathname } from 'next/navigation';
import { useState } from 'react';
import { signInLink, useMe } from '@/shared/hooks/useMe';
import { reportProject } from '../api/report.api';

export function useReport(project: string) {
  const { data: me } = useMe();
  const path = usePathname();
  const [open, setOpen] = useState(false);
  const [why, setWhy] = useState('');
  const send = useMutation({ mutationFn: () => reportProject(project, why) });
  return {
    open,
    why,
    setWhy,
    start: () => (me?.user ? setOpen(true) : me && location.assign(signInLink(path))),
    close: () => setOpen(false),
    send: () => send.mutate(),
    busy: send.isPending,
    done: send.isSuccess,
    problem: send.error?.message,
  };
}
