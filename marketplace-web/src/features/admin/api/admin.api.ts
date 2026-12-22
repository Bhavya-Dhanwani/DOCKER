import { axiosClient } from '@/shared/api/axiosClient';
import type { LogLine, Managed, Person, Totals } from '@/shared/types/market';

export type Action =
  | { do: 'lock' | 'unlock' | 'hide' | 'show' | 'settle' }
  | { do: 'feature'; on: boolean }
  | { do: 'edit'; what: string; note: string; open: number | null };

export const getTotals = async () => (await axiosClient.get<Totals>('/admin/overview')).data;
export const setOpen = async (open: boolean) => void (await axiosClient.patch('/admin/overview', { open }));
export const getProjects = async (view: string, q: string) => (await axiosClient.get<Managed[]>('/admin/projects', { params: { view, q } })).data;
export const actOn = async (name: string, action: Action) => void (await axiosClient.patch(`/admin/projects/${name}`, action));
export const removeProject = async (name: string) => void (await axiosClient.delete(`/admin/projects/${name}`));
export const getPeople = async (q: string) => (await axiosClient.get<Person[]>('/admin/people', { params: { q } })).data;
export const setBlocked = async (id: string, blocked: boolean) => void (await axiosClient.patch(`/admin/people/${id}`, { blocked }));
export const getLog = async () => (await axiosClient.get<LogLine[]>('/admin/log')).data;
export const syncApps = async () => (await axiosClient.post<{ apps: number; skipped: string[] }>('/admin/sync')).data;
