<script lang="ts">
  import { onMount } from 'svelte'
  import { api, errorMessage, type Page, type RequestItem } from '#lib/api'
  import Pagination from '#lib/components/Pagination.svelte'
  import StatusBadge from '#lib/components/StatusBadge.svelte'
  import StatusSpine from '#lib/components/StatusSpine.svelte'
  import { onServerEvent } from '#lib/events'
  import { fmtDate } from '#lib/format'

  let requests = $state<Array<RequestItem>>([])
  let loading = $state(true)
  let loadingMore = $state(false)
  let nextCursor = $state<string | null>(null)
  let status = $state('')
  let error = $state('')

  async function load(reset = true) {
    if (reset) {
      loading = true
    } else {
      loadingMore = true
    }
    try {
      const params = new URLSearchParams({ limit: '50' })
      if (status) params.set('status', status)
      if (!reset && nextCursor) params.set('cursor', nextCursor)
      const page = await api<Page<RequestItem>>(`/requests?${params.toString()}`)
      requests = reset ? page.items : [...requests, ...page.items]
      nextCursor = page.next_cursor
      error = ''
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      loading = false
      loadingMore = false
    }
  }

  onMount(() => {
    document.title = 'My requests · Docentra'
    void load()
    return onServerEvent(
      ['assignments.changed', 'submissions.changed', 'review.queue.changed'],
      () => {
        void load(true)
      }
    )
  })
</script>

<header class="mb-8">
  <p class="eyebrow">My desk</p>
  <div class="mt-1 flex flex-wrap items-end justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold sm:text-3xl">Requests assigned to you</h1>
      <p class="mt-1 text-sm text-slate-600">
        Add the documents each requirement asks for. A reviewer decides when it is accepted.
      </p>
    </div>
    <p class="mono text-xs text-slate-500">{requests.length} shown</p>
  </div>
</header>

{#if error}
  <p class="mb-6 rounded-lg border border-stamp/30 bg-stamp/5 px-3 py-2 text-sm text-stamp">
    {error}
  </p>
{/if}

<div class="mb-4 flex flex-wrap items-center justify-between gap-3">
  <label class="flex items-center gap-2 text-sm">
    <span class="eyebrow">Status</span>
    <select class="input w-auto! py-1.5!" bind:value={status} onchange={() => load(true)}>
      <option value="">All</option>
      <option value="pending">Outstanding</option>
      <option value="in_review">In review</option>
      <option value="approved">Approved</option>
      <option value="rejected">Changes requested</option>
      <option value="expired">Expired</option>
      <option value="waived">Waived</option>
    </select>
  </label>
</div>

{#if loading}
  <div class="card p-10 text-center text-sm text-slate-500">Loading requests…</div>
{:else if requests.length === 0}
  <div class="card p-10 text-center">
    <p class="font-display text-lg font-semibold">Nothing here.</p>
    <p class="mt-1 text-sm text-slate-600">
      {status
        ? 'No requests match this status.'
        : 'When an administrator assigns a requirement to you, it appears here.'}
    </p>
  </div>
{:else}
  <div class="card overflow-hidden">
    <div class="overflow-x-auto">
      <table class="w-full text-left text-sm">
        <thead>
          <tr class="border-b border-line text-[10px] uppercase tracking-[0.12em] text-slate-500">
            <th class="w-10 px-4 py-3"><span class="sr-only">Progress</span></th>
            <th class="px-3 py-3 font-semibold">Requirement</th>
            <th class="px-3 py-3 font-semibold">Status</th>
            <th class="px-3 py-3 font-semibold">Due</th>
            <th class="px-3 py-3 font-semibold">Expires</th>
            <th class="px-4 py-3 text-right font-semibold">Open</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-line">
          {#each requests as request (request.id)}
            <tr class="transition-colors hover:bg-paper/70">
              <td class="px-4 py-3"><StatusSpine status={request.status} /></td>
              <td class="px-3 py-3">
                <a
                  class="font-semibold text-ink hover:text-navy hover:underline"
                  href={`/assignments/${request.assignment_id}`}
                >
                  {request.requirement.title}
                </a>
                <p class="mt-0.5 text-xs text-slate-500">
                  {#if request.latest_submission}
                    Latest: <span class="mono">{request.latest_submission.status}</span>
                  {:else}
                    No submission yet
                  {/if}
                </p>
              </td>
              <td class="px-3 py-3"><StatusBadge status={request.status} /></td>
              <td class="mono px-3 py-3 text-xs text-slate-600">{fmtDate(request.due_at)}</td>
              <td class="mono px-3 py-3 text-xs text-slate-600">{fmtDate(request.expires_at)}</td>
              <td class="px-4 py-3 text-right">
                <a
                  class="btn btn-ghost px-2.5! py-1! text-xs"
                  href={`/assignments/${request.assignment_id}`}
                >
                  View
                </a>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>
  <Pagination hasMore={!!nextCursor} loading={loadingMore} onLoadMore={() => load(false)} />
{/if}
