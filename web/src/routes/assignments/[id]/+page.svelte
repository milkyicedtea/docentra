<script lang="ts">
  import { onMount } from 'svelte'
  import {
    type AssignmentDetail,
    api,
    errorMessage,
    type FileView,
    guessContentType,
    type Submission,
    type Target,
    type UploadTicket,
  } from '#lib/api'
  import AuditTimeline from '#lib/components/AuditTimeline.svelte'
  import StatusBadge from '#lib/components/StatusBadge.svelte'
  import { onServerEvent } from '#lib/events'
  import { fmtBytes, fmtDate, fmtDateTime, initials, shortId } from '#lib/format'
  import { can, canAny, session } from '#lib/session.svelte'
  import { page } from '$app/state'

  const MAX_BYTES = 25 * 1024 * 1024

  let detail = $state<AssignmentDetail | null>(null)
  let loading = $state(true)
  let error = $state('')
  let notice = $state('')
  let busy = $state('')
  const reasons = $state<Record<string, string>>({})
  let waivingUser = $state<string | null>(null)
  let waiveReason = $state('')
  let showHistory = $state(false)

  let id = $derived(page.params.id)

  async function load(current: string) {
    try {
      detail = await api<AssignmentDetail>(`/assignments/${current}`)
      error = ''
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      loading = false
    }
  }

  $effect(() => {
    const current = page.params.id
    if (current) void load(current)
  })

  onMount(() =>
    onServerEvent(
      ['assignments.changed', 'submissions.changed', 'submissions.files_changed'],
      () => {
        if (id) void load(id)
      }
    )
  )

  $effect(() => {
    document.title = assignment
      ? `${assignment.requirement.title} · Docentra`
      : 'Request · Docentra'
  })

  let assignment = $derived(detail?.assignment ?? null)
  let targets = $derived(detail?.targets ?? [])
  let myTarget = $derived(targets.find((target) => target.user.id === session.user?.id) ?? null)
  let privileged = $derived(canAny('assignment.manage', 'submission.review', 'audit.read'))

  let counts = $derived({
    approved: targets.filter((target) => target.status === 'approved').length,
    inReview: targets.filter((target) => ['submitted', 'in_review'].includes(target.status)).length,
    outstanding: targets.filter((target) =>
      ['pending', 'rejected', 'expired'].includes(target.status)
    ).length,
    waived: targets.filter((target) => target.status === 'waived').length,
  })

  function draftFor(target: Target): Submission | null {
    return target.submissions.find((submission) => submission.status === 'draft') ?? null
  }

  function targetOpen(target: Target): boolean {
    return ['pending', 'rejected', 'expired'].includes(target.status)
  }

  function submittedCount(target: Target): number {
    return target.submissions.filter((submission) => submission.status !== 'draft').length
  }

  async function startSubmission() {
    if (!assignment) return
    busy = 'start'
    error = ''
    notice = ''
    try {
      await api(`/assignments/${assignment.id}/submissions`, { method: 'POST' })
      await load(assignment.id)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = ''
    }
  }

  async function handleFiles(target: Target, event: Event) {
    const input = event.currentTarget as HTMLInputElement
    const files = Array.from(input.files ?? [])
    input.value = ''
    const draft = draftFor(target)
    if (!draft) return
    if (!assignment) return
    busy = 'upload'
    error = ''
    notice = ''
    try {
      for (const file of files) {
        if (file.size > MAX_BYTES) {
          throw new Error(`${file.name} is larger than 25 MB.`)
        }
        const contentType = guessContentType(file)
        if (!contentType) {
          throw new Error(`${file.name} has a file type this desk does not accept.`)
        }
        const ticket = await api<UploadTicket>(`/submissions/${draft.id}/files`, {
          method: 'POST',
          body: JSON.stringify({
            filename: file.name,
            content_type: contentType,
            size_bytes: file.size,
          }),
        })
        const upload = await fetch(ticket.upload_url, {
          method: 'PUT',
          headers: ticket.upload_headers,
          body: file,
        })
        if (!upload.ok) {
          throw new Error(`Upload failed for ${file.name}.`)
        }
      }
      notice = 'Files uploaded. Review them, then submit for review.'
      await load(assignment.id)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = ''
    }
  }

  async function removeFile(draft: Submission, file: FileView) {
    if (!assignment) return
    busy = `remove-${file.id}`
    error = ''
    try {
      await api(`/submissions/${draft.id}/files/${file.id}`, { method: 'DELETE' })
      await load(assignment.id)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = ''
    }
  }

  async function finalize(draft: Submission) {
    if (!assignment) return
    busy = 'finalize'
    error = ''
    notice = ''
    try {
      await api(`/submissions/${draft.id}/finalize`, { method: 'POST' })
      notice = 'Submission sent for review.'
      await load(assignment.id)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = ''
    }
  }

  async function decide(submission: Submission, approve: boolean) {
    if (!assignment) return
    const reason = (reasons[submission.id] ?? '').trim()
    if (!approve && !reason) {
      error = 'Describe what needs to change before requesting changes.'
      return
    }
    busy = `decide-${submission.id}`
    error = ''
    try {
      await api(`/submissions/${submission.id}/decision`, {
        method: 'POST',
        body: JSON.stringify({ approve, reason: reason || null }),
      })
      reasons[submission.id] = ''
      notice = approve ? 'Submission approved.' : 'Changes requested.'
      await load(assignment.id)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = ''
    }
  }

  async function openFile(submission: Submission, file: FileView) {
    error = ''
    try {
      const result = await api<{ url: string }>(
        `/submissions/${submission.id}/files/${file.id}/url`
      )
      window.open(result.url, '_blank', 'noopener')
    } catch (caught) {
      error = errorMessage(caught)
    }
  }

  function startWaive(target: Target) {
    waivingUser = target.user.id
    waiveReason = ''
  }

  async function waive(target: Target) {
    if (!assignment) return
    const reason = waiveReason.trim()
    if (!reason) {
      error = 'Give a reason for waiving this requirement for this person.'
      return
    }
    busy = 'waive'
    error = ''
    try {
      await api(`/assignments/${assignment.id}/targets/${target.user.id}/waive`, {
        method: 'POST',
        body: JSON.stringify({ reason }),
      })
      waivingUser = null
      waiveReason = ''
      notice = `Requirement waived for ${target.user.display_name}.`
      await load(assignment.id)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = ''
    }
  }
</script>

{#if loading}
  <div class="card p-10 text-center text-sm text-slate-500">Loading request…</div>
{:else if !assignment}
  <div class="card p-10 text-center">
    <p class="font-display text-lg font-semibold">This request is not available.</p>
    <p class="mt-1 text-sm text-slate-600">{error || 'It may have been removed.'}</p>
    <a class="btn btn-ghost mt-4" href="/">Back to my requests</a>
  </div>
{:else}
  <nav class="mb-4 text-xs text-slate-500" aria-label="Breadcrumb">
    <a class="hover:text-navy hover:underline" href="/">My requests</a>
    <span class="mx-1">/</span>
    <span class="mono">{shortId(assignment.id)}</span>
  </nav>

  <header class="mb-6 flex flex-wrap items-start justify-between gap-4">
    <div>
      <p class="eyebrow">Requirement</p>
      <h1 class="mt-1 text-2xl font-bold sm:text-3xl">{assignment.requirement.title}</h1>
      <div class="mt-2 flex flex-wrap items-center gap-2">
        {#if myTarget}
          <StatusBadge status={myTarget.status} />
        {/if}
        <span class="text-xs text-slate-500">
          {targets.length}
          {targets.length === 1 ? 'assignee' : 'assignees'}
        </span>
        <span class="mono text-[11px] text-slate-400">{shortId(assignment.id)}</span>
        {#if assignment.due_at}
          <span class="mono text-[11px] text-slate-500">due {fmtDate(assignment.due_at)}</span>
        {/if}
      </div>
    </div>
  </header>

  {#if error}
    <p class="mb-4 rounded-lg border border-stamp/30 bg-stamp/5 px-3 py-2 text-sm text-stamp">
      {error}
    </p>
  {/if}
  {#if notice}
    <p class="mb-4 rounded-lg border border-approve/30 bg-approve/5 px-3 py-2 text-sm text-approve">
      {notice}
    </p>
  {/if}

  <div class="grid gap-6 lg:grid-cols-[minmax(0,1fr)_320px]">
    <div class="space-y-3">
      {#each targets as target (target.user.id)}
        {const draft = $derived(draftFor(target))}
        <details
          class="card overflow-hidden"
          open={targets.length === 1 || target.user.id === session.user?.id}
        >
          <summary class="flex cursor-pointer items-center gap-3 px-4 py-3 hover:bg-paper/60">
            <span
              class="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-paper text-[11px] font-bold text-navy"
            >
              {initials(target.user.display_name)}
            </span>
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-semibold">{target.user.display_name}</span>
                {#if target.user.id === session.user?.id}
                  <span class="text-[10px] font-bold uppercase tracking-[0.12em] text-slate-400">
                    You
                  </span>
                {/if}
                <StatusBadge status={target.status} />
              </div>
              <p class="mt-0.5 text-xs text-slate-500">
                {submittedCount(target)}
                {submittedCount(target) === 1 ? 'submission' : 'submissions'}
                {#if target.expires_at}
                  · expires {fmtDate(target.expires_at)}
                {/if}
                {#if target.waive_reason}
                  · waived: {target.waive_reason}
                {/if}
              </p>
            </div>
            <span class="chev text-slate-400" aria-hidden="true">⌄</span>
            {#if can('assignment.waive') && target.status !== 'waived'}
              <button
                type="button"
                class="btn btn-ghost px-2.5! py-1! text-xs"
                onclick={(event) => {
                  event.preventDefault()
                  event.stopPropagation()
                  startWaive(target)
                }}
              >
                Waive
              </button>
            {/if}
          </summary>

          <div class="border-t border-line p-4">
            {#if waivingUser === target.user.id}
              <div class="mb-4 rounded-lg border border-stamp/30 bg-stamp/5 p-3">
                <label class="label" for={`waive-${target.user.id}`}>
                  Reason for waiving for {target.user.display_name}
                </label>
                <textarea
                  id={`waive-${target.user.id}`}
                  class="input min-h-16"
                  bind:value={waiveReason}
                  placeholder="Why does this requirement not apply to this person?"
                ></textarea>
                <div class="mt-2 flex gap-2">
                  <button
                    type="button"
                    class="btn btn-danger"
                    onclick={() => waive(target)}
                    disabled={busy === 'waive'}
                  >
                    Waive for this person
                  </button>
                  <button type="button" class="btn btn-ghost" onclick={() => (waivingUser = null)}>
                    Cancel
                  </button>
                </div>
              </div>
            {/if}

            {#if target.user.id === session.user?.id}
              <div class="mb-4">
                {#if draft}
                  <h3 class="text-sm font-semibold">Your draft</h3>
                  <p class="mt-1 text-xs text-slate-500">
                    Created {fmtDateTime(draft.created_at)}. Files stay private until you submit.
                  </p>
                  <ul class="mt-3 divide-y divide-line rounded-lg border border-line">
                    {#each draft.files as file (file.id)}
                      <li class="flex items-center justify-between gap-3 px-3 py-2.5">
                        <div class="min-w-0">
                          <p class="truncate text-sm font-medium">{file.original_filename}</p>
                          <p class="mono text-[11px] text-slate-500">
                            {fmtBytes(file.size_bytes)}
                            {#if file.uploaded_at}
                              · uploaded
                            {:else}
                              · not yet submitted
                            {/if}
                          </p>
                        </div>
                        <div class="flex shrink-0 gap-2">
                          {#if file.uploaded_at}
                            <button
                              type="button"
                              class="btn btn-ghost px-2! py-1! text-xs"
                              onclick={() => openFile(draft, file)}
                            >
                              Open
                            </button>
                          {/if}
                          <button
                            type="button"
                            class="btn btn-danger px-2! py-1! text-xs"
                            onclick={() => removeFile(draft, file)}
                            disabled={busy === `remove-${file.id}`}
                          >
                            Remove
                          </button>
                        </div>
                      </li>
                    {/each}
                    {#if draft.files.length === 0}
                      <li class="px-3 py-4 text-sm text-slate-500">
                        No files yet. Add at least one document.
                      </li>
                    {/if}
                  </ul>
                  <div class="mt-3 flex flex-wrap items-center gap-2">
                    <label
                      class="btn btn-ghost cursor-pointer {busy === 'upload'
                        ? 'pointer-events-none opacity-50'
                        : ''}"
                    >
                      {busy === 'upload' ? 'Uploading…' : 'Add files'}
                      <input
                        class="sr-only"
                        type="file"
                        multiple
                        accept=".pdf,.png,.jpg,.jpeg,.webp,.txt,.csv,.doc,.docx,.xls,.xlsx"
                        onchange={(event) => handleFiles(target, event)}
                      >
                    </label>
                    <button
                      type="button"
                      class="btn btn-primary"
                      onclick={() => finalize(draft)}
                      disabled={busy === 'finalize' || draft.files.length === 0}
                    >
                      {busy === 'finalize' ? 'Submitting…' : 'Submit for review'}
                    </button>
                    <span class="text-xs text-slate-500">
                      PDF, images, Office files or text · up to 25 MB
                    </span>
                  </div>
                {:else if targetOpen(target)}
                  <button
                    type="button"
                    class="btn btn-primary"
                    onclick={startSubmission}
                    disabled={busy === 'start'}
                  >
                    Start submission
                  </button>
                  <p class="mt-1 text-xs text-slate-500">
                    No draft yet. Start a submission to add documents.
                  </p>
                {:else if target.status === 'approved'}
                  <p class="text-sm text-slate-600">
                    This requirement is approved for you until
                    {fmtDate(target.expires_at)}.
                  </p>
                {:else if target.status === 'waived'}
                  <p class="text-sm text-slate-600">This requirement was waived for you.</p>
                {:else}
                  <p class="text-sm text-slate-600">
                    This request is not open for a new submission right now.
                  </p>
                {/if}
              </div>
            {/if}

            {#if target.submissions.length > 0}
              <h3 class="text-sm font-semibold">Submissions</h3>
              <div class="mt-3 space-y-3">
                {#each target.submissions.filter(
                  (submission) => submission.status !== 'draft'
                ) as submission (submission.id)}
                  <article
                    class="rounded-lg border border-line p-3 {submission.status === 'draft'
                      ? 'bg-paper/60'
                      : 'bg-white'}"
                  >
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <div class="flex items-center gap-2">
                        <StatusBadge status={submission.status} />
                        <span class="text-xs text-slate-500">
                          {submission.submitted_at
                            ? `Submitted ${fmtDateTime(submission.submitted_at)}`
                            : `Draft ${fmtDateTime(submission.created_at)}`}
                        </span>
                      </div>
                      <span class="mono text-[11px] text-slate-400">
                        {shortId(submission.id)}
                      </span>
                    </div>

                    {#if submission.files.length > 0}
                      <ul class="mt-2 space-y-1">
                        {#each submission.files as file (file.id)}
                          <li class="flex items-center justify-between gap-2 text-sm">
                            <span class="truncate">{file.original_filename}</span>
                            <button
                              type="button"
                              class="text-xs font-semibold text-navy hover:underline"
                              onclick={() => openFile(submission, file)}
                            >
                              Open
                            </button>
                          </li>
                        {/each}
                      </ul>
                    {/if}

                    {#if submission.decision_reason}
                      <p class="mt-2 rounded-md bg-paper px-3 py-2 text-sm text-slate-700">
                        {submission.decision_reason}
                      </p>
                    {/if}

                    {#if can('submission.review') &&
                      submission.status === 'pending_review' &&
                      target.user.id !== session.user?.id}
                      <div class="mt-3 border-t border-line pt-3">
                        <label class="label" for={`reason-${submission.id}`}>Review note</label>
                        <textarea
                          id={`reason-${submission.id}`}
                          class="input min-h-14"
                          placeholder="Required when requesting changes."
                          bind:value={reasons[submission.id]}
                        ></textarea>
                        <div class="mt-2 flex gap-2">
                          <button
                            type="button"
                            class="btn btn-primary"
                            onclick={() => decide(submission, true)}
                            disabled={busy === `decide-${submission.id}`}
                          >
                            Approve
                          </button>
                          <button
                            type="button"
                            class="btn btn-danger"
                            onclick={() => decide(submission, false)}
                            disabled={busy === `decide-${submission.id}`}
                          >
                            Request changes
                          </button>
                        </div>
                      </div>
                    {/if}
                  </article>
                {/each}
              </div>
            {:else if target.user.id !== session.user?.id}
              <p class="text-sm text-slate-500">No submissions yet.</p>
            {/if}
          </div>
        </details>
      {/each}

      {#if can('audit.read')}
        <details class="card p-4" bind:open={showHistory}>
          <summary class="cursor-pointer text-sm font-semibold">History</summary>
          {#if showHistory}
            <div class="mt-3">
              <AuditTimeline assignmentId={assignment.id} />
            </div>
          {/if}
        </details>
      {/if}
    </div>

    <aside class="space-y-4">
      {#if privileged}
        <section class="card p-4">
          <p class="eyebrow">Progress</p>
          <p class="mono mt-1 text-sm">{counts.approved} of {targets.length} approved</p>
          <div class="mt-3 flex h-2 overflow-hidden rounded-full bg-line">
            {#if counts.approved > 0}
              <span
                class="bg-approve"
                style={`width:${(counts.approved / Math.max(targets.length, 1)) * 100}%`}
              ></span>
            {/if}
            {#if counts.inReview > 0}
              <span
                class="bg-navy"
                style={`width:${(counts.inReview / Math.max(targets.length, 1)) * 100}%`}
              ></span>
            {/if}
            {#if counts.outstanding > 0}
              <span
                class="bg-hold"
                style={`width:${(counts.outstanding / Math.max(targets.length, 1)) * 100}%`}
              ></span>
            {/if}
            {#if counts.waived > 0}
              <span
                class="bg-slate-300"
                style={`width:${(counts.waived / Math.max(targets.length, 1)) * 100}%`}
              ></span>
            {/if}
          </div>
          <dl class="mt-3 grid grid-cols-2 gap-2 text-xs text-slate-600">
            <div>
              <dt class="text-slate-500">Approved</dt>
              <dd class="mono">{counts.approved}</dd>
            </div>
            <div>
              <dt class="text-slate-500">In review</dt>
              <dd class="mono">{counts.inReview}</dd>
            </div>
            <div>
              <dt class="text-slate-500">Outstanding</dt>
              <dd class="mono">{counts.outstanding}</dd>
            </div>
            <div>
              <dt class="text-slate-500">Waived</dt>
              <dd class="mono">{counts.waived}</dd>
            </div>
          </dl>
          <p class="mt-3 text-[11px] text-slate-500">
            Each person is decided individually. A submission only counts for its own assignee.
          </p>
        </section>
      {/if}

      <section class="card p-4">
        <p class="eyebrow">Request</p>
        <p class="mt-1 text-sm font-semibold">{assignment.requirement.title}</p>
        {#if assignment.requirement.description}
          <p class="mt-2 whitespace-pre-line text-sm leading-relaxed text-slate-600">
            {assignment.requirement.description}
          </p>
        {:else}
          <p class="mt-2 text-sm text-slate-500">No extra instructions were provided.</p>
        {/if}
        <dl class="mt-4 space-y-3 text-sm">
          <div class="flex justify-between gap-3">
            <dt class="text-slate-500">Due</dt>
            <dd class="mono text-xs">{fmtDate(assignment.due_at)}</dd>
          </div>
          <div class="flex justify-between gap-3">
            <dt class="text-slate-500">Validity</dt>
            <dd class="mono text-xs">
              {assignment.requirement.validity_days
                ? `${assignment.requirement.validity_days} days`
                : 'No expiry'}
            </dd>
          </div>
          <div class="flex justify-between gap-3">
            <dt class="text-slate-500">Created by</dt>
            <dd class="text-xs">{assignment.created_by.display_name}</dd>
          </div>
          <div class="flex justify-between gap-3">
            <dt class="text-slate-500">Created</dt>
            <dd class="mono text-xs">{fmtDate(assignment.created_at)}</dd>
          </div>
        </dl>
      </section>
    </aside>
  </div>
{/if}

<style>
  .chev {
    transition: transform 150ms ease;
  }
  details[open] .chev {
    transform: rotate(180deg);
  }
</style>
