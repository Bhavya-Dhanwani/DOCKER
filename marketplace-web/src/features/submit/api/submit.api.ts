import { axiosClient } from '@/shared/api/axiosClient';
import type { Managed } from '@/shared/types/market';

export interface Draft {
  link: string;
  what: string;
  note: string;
  open: number | null;
}

export const nameProblem = async (name: string) => (await axiosClient.get<{ problem: string | null }>(`/names/${encodeURIComponent(name)}`)).data.problem;
export const submitProject = async (name: string, draft: Draft) => (await axiosClient.post<Managed>('/projects', { name, ...draft })).data;
export const updateProject = async (name: string, draft: Draft) => (await axiosClient.put<Managed>(`/projects/${name}`, draft)).data;
