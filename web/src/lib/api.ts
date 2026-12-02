export type RoleBrief = { id: string; name: string; rank: number }

export type RolePermission = { key: string; allow: boolean }

export type Role = {
  id: string
  name: string
  rank: number
  is_default: boolean
  permissions: Array<RolePermission>
}

export type Me = {
  id: string
  email: string
  display_name: string
  is_owner: boolean
  is_external: boolean
  max_rank: number | null
  permissions: Array<string>
  roles: Array<RoleBrief>
}

export type User = {
  id: string
  email: string
  display_name: string
  is_owner: boolean
  is_external: boolean
  disabled_at: string | null
  created_at: string
  roles: Array<RoleBrief>
}

export type UserBrief = { id: string; display_name: string }

export type RequirementBrief = {
  id: string
  title: string
  description: string | null
  validity_days: number | null
}

export type Requirement = RequirementBrief & {
  description: string | null
  created_by: string
  archived_at: string | null
  created_at: string
}

export type SubmissionBrief = {
  id: string
  status: string
  submitted_at: string | null
}

export type RequestItem = {
  id: string
  assignment_id: string
  status: string
  due_at: string | null
  expires_at: string | null
  waive_reason: string | null
  created_at: string
  requirement: RequirementBrief
  latest_submission: SubmissionBrief | null
}

export type AssignmentSummary = {
  id: string
  requirement: RequirementBrief
  due_at: string | null
  created_at: string
  target_count: number
  pending_count: number
  in_review_count: number
  approved_count: number
  rejected_count: number
  expired_count: number
  waived_count: number
}

export type AssignmentHead = {
  id: string
  requirement: RequirementBrief
  due_at: string | null
  created_at: string
  created_by: UserBrief
}

export type FileView = {
  id: string
  original_filename: string
  content_type: string
  size_bytes: number
  uploaded_at: string | null
  created_at: string
}

export type Submission = {
  id: string
  assignment_id: string
  status: string
  note: string | null
  submitted_at: string | null
  decided_at: string | null
  decision_reason: string | null
  created_at: string
  submitted_by: UserBrief
  files: Array<FileView>
}

export type Target = {
  user: UserBrief
  status: string
  expires_at: string | null
  waive_reason: string | null
  created_at: string
  updated_at: string
  submissions: Array<Submission>
}

export type AssignmentDetail = {
  assignment: AssignmentHead
  targets: Array<Target>
}

export type ReviewItem = {
  id: string
  status: string
  submitted_at: string | null
  created_at: string
  file_count: number
  assignment: { id: string; status: string }
  requirement: RequirementBrief
  assignee: UserBrief
}

export type AuditActor = { id: string; display_name: string }

export type AuditEntry = {
  id: number
  created_at: string
  actor: AuditActor | null
  entity_type: string
  entity_id: string
  action: string
  data: Record<string, unknown>
}

export type UploadTicket = {
  file: FileView
  upload_url: string
  upload_headers: Record<string, string>
  expires_in_seconds: number
}

export type Page<T> = { items: Array<T>; next_cursor: string | null }

type Problem = { title?: string; detail?: string; status?: number }

export class ApiError extends Error {
  status: number
  problem: Problem | undefined

  constructor(status: number, message: string, problem?: Problem) {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.problem = problem
  }
}

export async function api<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers)
  if (init.body !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json')
  }
  const response = await fetch(`/api/v1${path}`, {
    ...init,
    headers,
    credentials: 'same-origin',
  })
  if (!response.ok) {
    let problem: Problem | undefined
    try {
      problem = (await response.json()) as Problem
    } catch {
      problem = undefined
    }
    throw new ApiError(
      response.status,
      problem?.detail ?? problem?.title ?? response.statusText,
      problem
    )
  }
  if (response.status === 204) {
    return undefined as T
  }
  return (await response.json()) as T
}

export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message
  if (error instanceof Error) return error.message
  return 'Something went wrong.'
}

export function guessContentType(file: File): string {
  if (file.type) return file.type
  const extension = file.name.split('.').pop()?.toLowerCase()
  switch (extension) {
    case 'pdf':
      return 'application/pdf'
    case 'png':
      return 'image/png'
    case 'jpg':
    case 'jpeg':
      return 'image/jpeg'
    case 'webp':
      return 'image/webp'
    case 'txt':
      return 'text/plain'
    case 'csv':
      return 'text/csv'
    case 'doc':
      return 'application/msword'
    case 'docx':
      return 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'
    case 'xls':
      return 'application/vnd.ms-excel'
    case 'xlsx':
      return 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'
    default:
      return ''
  }
}
