<script lang="ts">
  import { onMount } from 'svelte'

  onMount(() => {
    document.title = 'Assignments · Docentra'
  })

  import {
    type AssignmentDetail,
    type AssignmentSummary,
    api,
    errorMessage,
    type Page,
    type Requirement,
    type User,
  } from '#lib/api'
  import Pagination from '#lib/components/Pagination.svelte'
  import { onServerEvent } from '#lib/events'
  import { fmtDate } from '#lib/format'
  import { can } from '#lib/session.svelte'

  let requirements = $state<Array<Requirement>>([])
  let users = $state<Array<User>>([])
  let assignments = $state<Array<AssignmentSummary>>([])
  let loading = $state(true)
  let loadingMore = $state(false)
  let nextCursor = $state<string | null>(null)
  let q = $state('')
  let searchTimer: number | undefined
  let busy = $state(false)
  let error = $state('')
  let notice = $state('')

  let requirementId = $state('')
  let everyone = $state(false)
  let selectedUsers = $state<Array<string>>([])
  let due = $state('')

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
      const assignmentPage = await api<Page<AssignmentSummary>>(`/assignments?${params.toString()}`)
      assignments = reset ? assignmentPage.items : [...assignments, ...assignmentPage.items]
      nextCursor = assignmentPage.next_cursor
      if (reset) {
        const [requirementPage, userPage] = await Promise.all([
          api<Page<Requirement>>('/requirements?limit=100'),
          api<Page<User>>('/users?limit=100'),
        ])
        requirements = requirementPage.items.filter((item) => !item.archived_at)
        users = userPage.items.filter((item) => !item.disabled_at)
      }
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
    if (can('assignment.manage')) void load()
    return onServerEvent(['assignments.changed', 'requirements.changed', 'users.changed'], () => {
      void load(true)
    })
  })

  async function create(event: SubmitEvent) {
    event.preventDefault()
    error = ''
    notice = ''
    busy = true
    try {
      const body = everyone
        ? {
            requirement_id: requirementId,
            everyone: true,
            due_at: due ? new Date(due).toISOString() : null,
          }
        : {
            requirement_id: requirementId,
            assignee_user_ids: selectedUsers,
            due_at: due ? new Date(due).toISOString() : null,
          }
      const created = await api<AssignmentDetail>('/assignments', {
        method: 'POST',
        body: JSON.stringify(body),
      })
      notice = `Assigned to ${created.targets.length} ${
        created.targets.length === 1 ? 'person' : 'people'
      }.`
      selectedUsers = []
      everyone = false
      due = ''
      await load(true)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = false
    }
  }

  function percentage(part: number, total: number): number {
    return total === 0 ? 0 : (part / total) * 100
  }
</script>

{#if !can('assignment.manage')}
  <div class="card p-10 text-center">
    <p class="font-display text-lg font-semibold">You cannot assign requirements.</p>
    <p class="mt-1 text-sm text-slate-600">
      Ask an administrator for the “Assign requirements” permission.
    </p>
  </div>
{:else}
  <header class="mb-8">
    <p class="eyebrow">Administration</p>
    <h1 class="mt-1 text-2xl font-bold sm:text-3xl">Assignments</h1>
    <p class="mt-1 text-sm text-slate-600">
      An assignment is a requirement sent to one or more people. Every person receives their own
      submission and review state.
    </p>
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

  <div class="mb-4">
    <input
      class="input w-72!"
      placeholder="Search requirement"
      bind:value={q}
      oninput={scheduleSearch}
    >
  </div>

  <div class="grid gap-6 lg:grid-cols-[380px_minmax(0,1fr)]">
    <form class="card h-fit space-y-4 p-5" onsubmit={create}>
      <h2 class="text-lg font-semibold">New assignment</h2>
      <div>
        <label class="label" for="requirement">Requirement</label>
        <select id="requirement" class="input" required bind:value={requirementId}>
          <option value="" disabled>Select a requirement</option>
          {#each requirements as requirement (requirement.id)}
            <option value={requirement.id}>{requirement.title}</option>
          {/each}
        </select>
      </div>

      <fieldset>
        <legend class="label">Who has to upload</legend>
        <label class="flex items-center gap-2 text-sm">
          <input type="checkbox" class="h-4 w-4 rounded border-line" bind:checked={everyone}>
          Everyone (all active accounts)
        </label>
        {#if !everyone}
          <div class="mt-2 max-h-48 space-y-1 overflow-y-auto rounded-lg border border-line p-2">
            {#each users as user (user.id)}
              <label class="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  class="h-4 w-4 rounded border-line"
                  value={user.id}
                  bind:group={selectedUsers}
                >
                <span class="truncate">{user.display_name}</span>
                <span class="truncate text-[11px] text-slate-400">{user.email}</span>
              </label>
            {:else}
              <p class="px-1 py-2 text-xs text-slate-500">No active accounts.</p>
            {/each}
          </div>
          <p class="mt-1 text-xs text-slate-500">
            {selectedUsers.length} selected. People who already have this requirement active are
            rejected.
          </p>
        {/if}
      </fieldset>

      <div>
        <label class="label" for="due">Due (optional)</label>
        <input id="due" class="input" type="datetime-local" bind:value={due}>
      </div>

      <button
        class="btn btn-primary w-full"
        type="submit"
        disabled={busy || !requirementId || (!everyone && selectedUsers.length === 0)}
      >
        {busy ? 'Assigning…' : 'Create assignment'}
      </button>
    </form>

    <div class="card overflow-hidden">
      {#if loading}
        <p class="p-10 text-center text-sm text-slate-500">Loading assignments…</p>
      {:else if assignments.length === 0}
        <p class="p-10 text-center text-sm text-slate-500">No assignments yet.</p>
      {:else}
        <div class="overflow-x-auto">
          <table class="w-full text-left text-sm">
            <thead>
              <tr
                class="border-b border-line text-[10px] uppercase tracking-[0.12em] text-slate-500"
              >
                <th class="px-4 py-3 font-semibold">Requirement</th>
                <th class="px-3 py-3 font-semibold">People</th>
                <th class="px-3 py-3 font-semibold">Progress</th>
                <th class="px-3 py-3 font-semibold">Due</th>
                <th class="px-4 py-3 text-right font-semibold">Open</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-line">
              {#each assignments as assignment (assignment.id)}
                <tr class="hover:bg-paper/70">
                  <td class="px-4 py-3">
                    <a
                      class="font-semibold hover:text-navy hover:underline"
                      href={`/assignments/${assignment.id}`}
                    >
                      {assignment.requirement.title}
                    </a>
                  </td>
                  <td class="mono px-3 py-3 text-xs text-slate-600">{assignment.target_count}</td>
                  <td class="px-3 py-3">
                    <div class="flex h-1.5 w-32 overflow-hidden rounded-full bg-line">
                      <span
                        class="bg-approve"
                        style={`width:${percentage(assignment.approved_count, assignment.target_count)}%`}
                      ></span>
                      <span
                        class="bg-navy"
                        style={`width:${percentage(assignment.in_review_count, assignment.target_count)}%`}
                      ></span>
                      <span
                        class="bg-hold"
                        style={`width:${percentage(
                          assignment.pending_count +
                            assignment.rejected_count +
                            assignment.expired_count,
                          assignment.target_count
                        )}%`}
                      ></span>
                      <span
                        class="bg-slate-300"
                        style={`width:${percentage(assignment.waived_count, assignment.target_count)}%`}
                      ></span>
                    </div>
                    <p class="mono mt-1 text-[11px] text-slate-500">
                      {assignment.approved_count}/{assignment.target_count} approved
                    </p>
                  </td>
                  <td class="mono px-3 py-3 text-xs text-slate-600">
                    {fmtDate(assignment.due_at)}
                  </td>
                  <td class="px-4 py-3 text-right">
                    <a
                      class="btn btn-ghost px-2.5! py-1! text-xs"
                      href={`/assignments/${assignment.id}`}
                    >
                      View
                    </a>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
      <Pagination hasMore={!!nextCursor} loading={loadingMore} onLoadMore={() => load(false)} />
    </div>
  </div>
{/if}
