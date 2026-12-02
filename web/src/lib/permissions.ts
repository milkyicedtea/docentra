export const permissionLabels: Record<string, string> = {
  'requirement.manage': 'Manage requirements',
  'assignment.manage': 'Assign requirements',
  'assignment.waive': 'Waive assignments',
  'submission.review': 'Review submissions',
  'user.manage': 'Manage people',
  'role.manage': 'Manage roles',
  'audit.read': 'Read history',
}

export function permissionLabel(key: string): string {
  return permissionLabels[key] ?? key
}
