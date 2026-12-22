import type { Me } from '@/shared/types/market';
import { axiosClient } from './axiosClient';

export const getMe = async () => (await axiosClient.get<Me>('/me')).data;
export const signOut = async () => void (await axiosClient.post('/auth/logout'));
