'use client';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { getMine, withdrawProject } from '../api/mine.api';

const MINE = ['mine'];

export function useMine(on: boolean) {
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: MINE });
  return { list: useQuery({ queryKey: MINE, queryFn: getMine, enabled: on }), withdraw: useMutation({ mutationFn: withdrawProject, onSuccess: refresh }), refresh };
}
