import { axiosClient } from '@/shared/api/axiosClient';

export const setLike = async (project: string, on: boolean) => (await axiosClient.request<{ likes: number }>({ method: on ? 'PUT' : 'DELETE', url: `/projects/${project}/like` })).data.likes;
