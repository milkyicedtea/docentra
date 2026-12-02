export const KINDS = [
  'assignments.changed',
  'submissions.changed',
  'submissions.files_changed',
  'review.queue.changed',
  'requirements.changed',
  'users.changed',
  'roles.changed',
]

/**
 * Subscribe to server events. The browser reconnects EventSource on its own;
 * refreshes are coalesced so a burst does not hammer the API.
 */
export function onServerEvent(kinds: Array<string>, handler: () => void): () => void {
  const source = new EventSource('/api/v1/events')
  let timer: number | undefined

  const listener = () => {
    clearTimeout(timer)
    timer = window.setTimeout(handler, 150)
  }

  for (const kind of kinds) {
    source.addEventListener(kind, listener)
  }
  source.onerror = () => {
    // EventSource retries automatically; nothing to show to the user.
  }

  return () => {
    clearTimeout(timer)
    source.close()
  }
}
