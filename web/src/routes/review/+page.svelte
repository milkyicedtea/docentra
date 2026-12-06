<script lang="ts">
  import { onMount } from 'svelte'

  onMount(() => {
    document.title = 'Review queue · Docentra'
  })

  import { api, errorMessage, type Page, type ReviewItem } from '#lib/api'
  import Pagination from '#lib/components/Pagination.svelte'
  import StatusBadge from '#lib/components/StatusBadge.svelte'
  import { onServerEvent } from '#lib/events'
  import { fmtDateTime, shortId } from '#lib/format'
  import { can } from '#lib/session.svelte'

  let items = $state<Array<ReviewItem>>([])
  let loading = $state(true)
  let loadingMore = $state(false)
  let nextCursor = $state<string | null>(null)
  let q = $state('')
  let searchTimer: number | undefined
  let error = $state('')

  async function load(reset = true) {
    if (reset) {
      loading = true
    } else {
      loadingMore = true
    }
    try {
      const params = new URLSearchParams({ limit: '50' })
      if (q.trim()) params.set('q', q.trim())
      if (!reset && nextCursor) params.set('cursor', nextCursor)
      const page = await api<Page<ReviewItem>>(`/submissions?${params.toString()}`)
      items = reset ? page.items : [...items, ...page.items]
      nextCursor = page.next_cursor
      error = ''
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      loading = false
      loadingMore = false
    }
  }

  function scheduleSearch() {
    clearTimeout(searchTimer)
    searchTimer = window.setTimeout(() => {
      void load(true)
    }, 250)
  }

  onMount(() => {
    if (can('submission.review')) void load()
    return onServerEvent(['review.queue.changed', 'submissions.changed'], () => {
      void load(true)
    })
  })
</script>

{#if !can('submission.review')}
  <div class="card p-10 text-center">
    <p class="font-display text-lg font-semibold">Review access is not enabled for your role.</p>
    <p class="mt-1 text-sm text-slate-600">Ask an administrator to grant “Review submissions”.</p>
  </div>
{:else}
  <header class="mb-8">
    <p class="eyebrow">Review desk</p>
    <div class="mt-1 flex flex-wrap items-end justify-between gap-3">
      <div>
        <h1 class="text-2xl font-bold sm:text-3xl">Submissions waiting for a decision</h1>
        <p class="mt-1 text-sm text-slate-600">
          Approving marks the requirement satisfied. Requesting changes sends it back to the
          assignee.
        </p>
      </div>
      <span class="mono text-xs text-slate-500">{items.length} shown</span>
    </div>
  </header>

  <div class="mb-4">
    <input
      class="input w-72!"
      placeholder="Search requirement"
      bind:value={q}
      oninput={scheduleSearch}
    >
  </div>

  {#if error}
    <p class="mb-4 rounded-lg border border-stamp/30 bg-stamp/5 px-3 py-2 text-sm text-stamp">
      {error}
    </p>
  {/if}

  {#if loading}
    <div class="card p-10 text-center text-sm text-slate-500">Loading queue…</div>
  {:else if items.length === 0}
    <div class="card p-10 text-center">
      <p class="font-display text-lg font-semibold">The queue is clear.</p>
      <p class="mt-1 text-sm text-slate-600">
        New submissions appear here as soon as they are sent.
      </p>
    </div>
  {:else}
    <div class="card overflow-hidden">
      <div class="overflow-x-auto">
        <table class="w-full text-left text-sm">
          <thead>
            <tr class="border-b border-line text-[10px] uppercase tracking-[0.12em] text-slate-500">
              <th class="px-4 py-3 font-semibold">Requirement</th>
              <th class="px-3 py-3 font-semibold">Assigned to</th>
              <th class="px-3 py-3 font-semibold">Submitted</th>
              <th class="px-3 py-3 font-semibold">Files</th>
              <th class="px-3 py-3 font-semibold">Status</th>
              <th class="px-4 py-3 text-right font-semibold">Open</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-line">
            {#each items as item (item.id)}
              <tr class="transition-colors hover:bg-paper/70">
                <td class="px-4 py-3">
                  <a
                    class="font-semibold hover:text-navy hover:underline"
                    href={`/assignments/${item.assignment.id}`}
                  >
                    {item.requirement.title}
                  </a>
                  <p class="mono text-[10px] text-slate-400">{shortId(item.id)}</p>
                </td>
                <td class="px-3 py-3 text-slate-700">{item.assignee.display_name}</td>
                <td class="mono px-3 py-3 text-xs text-slate-600">
                  {fmtDateTime(item.submitted_at)}
                </td>
                <td class="mono px-3 py-3 text-xs text-slate-600">{item.file_count}</td>
                <td class="px-3 py-3"><StatusBadge status={item.status} /></td>
                <td class="px-4 py-3 text-right">
                  <a
                    class="btn btn-ghost px-2.5! py-1! text-xs"
                    href={`/assignments/${item.assignment.id}`}
                  >
                    Review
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
{/if}
