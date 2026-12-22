import { axiosClient } from '@/shared/api/axiosClient';

export const reportProject = async (project: string, why: string) => void (await axiosClient.post(`/projects/${project}/report`, { why }));
