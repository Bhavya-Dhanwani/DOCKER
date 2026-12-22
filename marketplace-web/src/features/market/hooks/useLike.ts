'use client';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { usePathname } from 'next/navigation';
import { useState } from 'react';
import { ME, signInLink, useMe } from '@/shared/hooks/useMe';
import type { Me } from '@/shared/types/market';
import { setLike } from '../api/like.api';

/** Like a project or take it back. The number changes at once and is put right by the server's answer. */
export function useLike(project: string, likes: number) {
  const { data: me } = useMe();
  const path = usePathname();
  const client = useQueryClient();
  const [count, setCount] = useState(likes);
  const liked = !!me?.likes.includes(project);
  const note = (on: boolean) => client.setQueryData<Me>(ME, (m) => m && { ...m, likes: on ? [...m.likes, project] : m.likes.filter((p) => p !== project) });
  const change = useMutation({
    mutationFn: (on: boolean) => setLike(project, on),
    onMutate: (on) => {
      note(on);
      setCount((n) => n + (on ? 1 : -1));
    },
    onSuccess: setCount,
    onError: (_, on) => {
      note(!on);
      setCount((n) => n + (on ? -1 : 1));
    },
  });
  const press = () => {
    if (!me) return;
    if (me.user) change.mutate(!liked);
    else location.assign(signInLink(path));
  };
  return { count, liked, press, busy: change.isPending, problem: change.error?.message };
}
