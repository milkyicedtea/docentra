import { api, type Me } from '#lib/api'

export const session = $state<{ user: Me | null; loading: boolean }>({
  user: null,
  loading: true,
})

export async function refresh(): Promise<void> {
  try {
    session.user = await api<Me>('/me')
  } catch {
    session.user = null
  } finally {
    session.loading = false
  }
}

export function can(permission: string): boolean {
  if (!session.user) return false
  return session.user.is_owner || session.user.permissions.includes(permission)
}

export function canAny(...permissions: Array<string>): boolean {
  return permissions.some((permission) => can(permission))
}
