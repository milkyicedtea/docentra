<script lang="ts">
  import { onMount } from 'svelte'
  import { type AuditEntry, api, errorMessage, type Page } from '#lib/api'
  import Pagination from '#lib/components/Pagination.svelte'
  import { fmtDateTime } from '#lib/format'

  let {
    requirementId = null,
    assignmentId = null,
  }: { requirementId?: string | null; assignmentId?: string | null } = $props()

  let entries = $state<Array<AuditEntry>>([])
  let cursor = $state<string | null>(null)
  let loading = $state(true)
  let loadingMore = $state(false)
  let error = $state('')

  function text(value: unknown): string | null {
    return typeof value === 'string' && value.trim() ? value : null
  }

  function number(value: unknown): number | null {
    return typeof value === 'number' ? value : null
  }

  function describe(entry: AuditEntry): { title: string; detail: string | null } {
    const data = entry.data ?? {}
    switch (entry.action) {
      case 'requirement.created':
        return { title: 'Requirement created', detail: text(data.title) }
      case 'requirement.updated':
        return { title: 'Requirement updated', detail: null }
      case 'assignment.created': {
        const count = number(data.target_count)
        return {
          title: count
            ? `Assignment created for ${count} ${count === 1 ? 'person' : 'people'}`
            : 'Assignment created',
          detail: data.everyone === true ? 'Everyone at the time' : null,
        }
      }
      case 'assignment.target_waived':
        return { title: 'Requirement waived for one person', detail: text(data.reason) }
      case 'submission.created':
        return { title: 'Submission started', detail: null }
      case 'submission.file_added':
        return { title: 'File added', detail: text(data.filename) }
      case 'submission.file_removed':
        return { title: 'File removed', detail: null }
      case 'submission.finalized': {
        const count = number(data.file_count)
        return {
          title: 'Sent for review',
          detail: count ? `${count} ${count === 1 ? 'file' : 'files'}` : null,
        }
      }
      case 'submission.decided':
        return {
          title: data.approve === true ? 'Submission approved' : 'Changes requested',
          detail: text(data.reason),
        }
      default:
        return { title: entry.action.replaceAll('.', ' '), detail: null }
    }
  }

  async function load(reset = true) {
    if (reset) {
      loading = true
    } else {
      loadingMore = true
    }
    try {
      const params = new URLSearchParams({ limit: '30' })
      if (requirementId) params.set('requirement_id', requirementId)
      if (assignmentId) params.set('assignment_id', assignmentId)
      if (!reset && cursor) params.set('cursor', cursor)
      const page = await api<Page<AuditEntry>>(`/audit?${params.toString()}`)
      entries = reset ? page.items : [...entries, ...page.items]
      cursor = page.next_cursor
      error = ''
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      loading = false
      loadingMore = false
    }
  }

  onMount(() => load())
</script>

{#if loading}
  <p class="py-4 text-sm text-slate-500">Loading history…</p>
{:else if error}
  <p class="text-sm text-stamp">{error}</p>
{:else if entries.length === 0}
  <p class="py-2 text-sm text-slate-500">No history recorded yet.</p>
{:else}
  <ol class="relative ml-1 space-y-4 border-l border-line pl-4">
    {#each entries as entry (entry.id)}
      {const summary = $derived(describe(entry))}
      <li class="relative">
        <span class="absolute -left-[21px] top-1.5 h-2 w-2 rounded-full bg-navy"></span>
        <p class="text-sm">
          <span class="font-semibold">{entry.actor?.display_name ?? 'System'}</span>
          <span class="text-slate-600">{summary.title}</span>
        </p>
        {#if summary.detail}
          <p class="mt-0.5 text-xs text-slate-600">{summary.detail}</p>
        {/if}
        <p class="mono mt-0.5 text-[11px] text-slate-400">{fmtDateTime(entry.created_at)}</p>
      </li>
    {/each}
  </ol>
  <Pagination hasMore={!!cursor} loading={loadingMore} onLoadMore={() => load(false)} />
{/if}
