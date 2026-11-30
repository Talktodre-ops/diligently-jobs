import type { Query } from '@tanstack/react-query'

export const POLL_MS = 1500

/**
 * A refetchInterval that polls until `finished` says so, and stops when a
 * check fails, so a lost job or a dropped connection does not poll forever.
 * TanStack Query has already retried by then; the screen offers a retry.
 */
export function pollUntil<T>(finished: (data: T | undefined) => boolean) {
  return (q: Query<T, Error, T, readonly unknown[]>) =>
    q.state.status === 'error' || finished(q.state.data) ? false : POLL_MS
}
