'use client';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { actOn, getLog, getPeople, getProjects, getTotals, removeProject, setBlocked, setOpen, syncApps, type Action } from '../api/admin.api';

const ADMIN = 'admin';

/** After any change every list of the panel is read again. */
function useChange<T, R>(mutationFn: (input: T) => Promise<R>) {
  const client = useQueryClient();
  return useMutation({ mutationFn, onSettled: () => client.invalidateQueries({ queryKey: [ADMIN] }) });
}

/** What is typed in a search box, once the typing pauses. */
export function useSearch() {
  const [typed, setTyped] = useState('');
  const [q, setQ] = useState('');
  useEffect(() => {
    const t = setTimeout(() => setQ(typed), 250);
    return () => clearTimeout(t);
  }, [typed]);
  return { typed, setTyped, q };
}

export const useTotals = () => useQuery({ queryKey: [ADMIN, 'totals'], queryFn: getTotals, refetchInterval: 60_000 });
export const useProjects = (view: string, q: string) => useQuery({ queryKey: [ADMIN, 'projects', view, q], queryFn: () => getProjects(view, q), placeholderData: (old) => old });
export const usePeople = (q: string) => useQuery({ queryKey: [ADMIN, 'people', q], queryFn: () => getPeople(q), placeholderData: (old) => old });
export const useLog = () => useQuery({ queryKey: [ADMIN, 'log'], queryFn: getLog });

export const useAct = () => useChange((x: { name: string; action: Action }) => actOn(x.name, x.action));
export const useRemove = () => useChange(removeProject);
export const useBlock = () => useChange((x: { id: string; blocked: boolean }) => setBlocked(x.id, x.blocked));
export const useSetOpen = () => useChange(setOpen);
export const useSync = () => useChange(syncApps);
