export type StatusMeta = {
  label: string
  tone: string
  spine: string
  stage: number
}

const defaultMeta: StatusMeta = {
  label: 'Unknown',
  tone: 'bg-slate-100 text-slate-600',
  spine: 'bg-line',
  stage: 0,
}

const meta: Record<string, StatusMeta> = {
  pending: {
    label: 'Outstanding',
    tone: 'bg-hold/10 text-hold',
    spine: 'bg-hold',
    stage: 1,
  },
  draft: {
    label: 'Draft',
    tone: 'bg-slate-100 text-slate-600',
    spine: 'bg-slate-300',
    stage: 1,
  },
  submitted: {
    label: 'In review',
    tone: 'bg-navy/10 text-navy',
    spine: 'bg-navy',
    stage: 2,
  },
  in_review: {
    label: 'In review',
    tone: 'bg-navy/10 text-navy',
    spine: 'bg-navy',
    stage: 2,
  },
  pending_review: {
    label: 'In review',
    tone: 'bg-navy/10 text-navy',
    spine: 'bg-navy',
    stage: 2,
  },
  approved: {
    label: 'Approved',
    tone: 'bg-approve/10 text-approve',
    spine: 'bg-approve',
    stage: 3,
  },
  rejected: {
    label: 'Changes requested',
    tone: 'bg-stamp/10 text-stamp',
    spine: 'bg-stamp',
    stage: 1,
  },
  expired: {
    label: 'Expired',
    tone: 'bg-stamp/10 text-stamp',
    spine: 'bg-stamp',
    stage: 3,
  },
  waived: {
    label: 'Waived',
    tone: 'bg-slate-100 text-slate-600',
    spine: 'bg-slate-300',
    stage: 0,
  },
  cancelled: {
    label: 'Cancelled',
    tone: 'bg-slate-100 text-slate-500',
    spine: 'bg-slate-300',
    stage: 0,
  },
  superseded: {
    label: 'Replaced',
    tone: 'bg-slate-100 text-slate-500',
    spine: 'bg-slate-300',
    stage: 0,
  },
}

export function statusMeta(status: string): StatusMeta {
  return meta[status] ?? { ...defaultMeta, label: status }
}
