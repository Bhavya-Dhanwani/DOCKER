import axios, { AxiosError } from 'axios';

/** What went wrong, in words for the visitor. `field` names the input it is about. */
export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
    readonly field?: string,
  ) {
    super(message);
  }
}

/** The one client for our own API. The session travels in a cookie, so there is no token to attach. */
export const axiosClient = axios.create({ baseURL: '/api', timeout: 30_000 });

axiosClient.interceptors.response.use(undefined, (e: AxiosError<{ error?: string; field?: string }>) => {
  const status = e.response?.status ?? 0;
  throw new ApiError(e.response?.data?.error ?? 'No answer from the server. Check your connection and try again.', status, e.response?.data?.field);
});
