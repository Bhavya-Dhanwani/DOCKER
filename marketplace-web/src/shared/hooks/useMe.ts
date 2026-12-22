'use client';
import { useMutation, useQuery } from '@tanstack/react-query';
import { getMe, signOut } from '@/shared/api/me.api';

export const ME = ['me'];

/** Who is signed in, and what they like. */
export const useMe = () => useQuery({ queryKey: ME, queryFn: getMe, staleTime: 60_000 });

export const useSignOut = () => useMutation({ mutationFn: signOut, onSuccess: () => location.assign('/') });

/** The address that signs in and comes back here. */
export const signInLink = (to: string) => `/api/auth/login?to=${encodeURIComponent(to)}`;
