import { axiosClient } from '@/shared/api/axiosClient';
import type { Managed } from '@/shared/types/market';

export const getMine = async () => (await axiosClient.get<Managed[]>('/projects')).data;
export const withdrawProject = async (name: string) => void (await axiosClient.delete(`/projects/${name}`));
