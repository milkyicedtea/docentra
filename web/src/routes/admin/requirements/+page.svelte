<script lang="ts">
  import { onMount } from 'svelte'
  import { api, errorMessage, type Page, type Requirement } from '#lib/api'
  import AuditTimeline from '#lib/components/AuditTimeline.svelte'
  import Pagination from '#lib/components/Pagination.svelte'
  import { onServerEvent } from '#lib/events'
  import { fmtDate } from '#lib/format'
  import { can } from '#lib/session.svelte'

  let requirements = $state<Array<Requirement>>([])
  let loading = $state(true)
  let loadingMore = $state(false)
  let nextCursor = $state<string | null>(null)
  let q = $state('')
  let includeArchived = $state(true)
  let historyFor = $state<string | null>(null)
  let error = $state('')
  let notice = $state('')
  let busy = $state(false)
  let searchTimer: number | undefined

  let editing = $state<Requirement | null>(null)
  let title = $state('')
  let description = $state('')
  let validityDays = $state<number | undefined>(undefined)

  onMount(() => {
    document.title = 'Requirements · Docentra'
  })

  async function load(reset = true) {
    if (reset) {
      loading = true
    } else {
      loadingMore = true
    }
    try {
      const params = new URLSearchParams({ limit: '50' })
      params.set('include_archived', String(includeArchived))
      if (q.trim()) params.set('q', q.trim())
      if (!reset && nextCursor) params.set('cursor', nextCursor)
      const page = await api<Page<Requirement>>(`/requirements?${params.toString()}`)
      requirements = reset ? page.items : [...requirements, ...page.items]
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
    if (can('requirement.manage')) void load()
    return onServerEvent(['requirements.changed'], () => {
      void load(true)
    })
  })

  function resetForm() {
    editing = null
    title = ''
    description = ''
    validityDays = undefined
  }

  function startEdit(requirement: Requirement) {
    editing = requirement
    title = requirement.title
    description = requirement.description ?? ''
    validityDays = requirement.validity_days ?? undefined
    notice = ''
    error = ''
  }

  async function save(event: SubmitEvent) {
    event.preventDefault()
    error = ''
    notice = ''
    busy = true
    try {
      const body = JSON.stringify({
        title,
        description: description.trim() || null,
        validity_days: validityDays ?? null,
      })
      if (editing) {
        await api(`/requirements/${editing.id}`, { method: 'PATCH', body })
        notice = 'Requirement updated.'
      } else {
        await api('/requirements', { method: 'POST', body })
        notice = 'Requirement created.'
      }
      resetForm()
      await load(true)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = false
    }
  }

  async function toggleArchive(requirement: Requirement) {
    error = ''
    try {
      await api(`/requirements/${requirement.id}`, {
        method: 'PATCH',
        body: JSON.stringify({ archived: !requirement.archived_at }),
      })
      await load(true)
    } catch (caught) {
      error = errorMessage(caught)
    }
  }
</script>

{#if !can('requirement.manage')}
  <div class="card p-10 text-center">
    <p class="font-display text-lg font-semibold">You cannot manage requirements.</p>
    <p class="mt-1 text-sm text-slate-600">
      Ask an administrator for the “Manage requirements” permission.
    </p>
  </div>
{:else}
  <header class="mb-8">
    <p class="eyebrow">Administration</p>
    <h1 class="mt-1 text-2xl font-bold sm:text-3xl">Requirements</h1>
    <p class="mt-1 text-sm text-slate-600">
      A requirement describes a document you need. Assigning it creates a request for each person it
      applies to.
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

  <div class="mb-4 flex flex-wrap items-center gap-4">
    <input
      class="input w-72!"
      placeholder="Search title or description"
      bind:value={q}
      oninput={scheduleSearch}
    >
    <label class="flex items-center gap-2 text-sm">
      <input
        type="checkbox"
        class="h-4 w-4 rounded border-line"
        checked={includeArchived}
        onchange={(event) => {
          includeArchived = event.currentTarget.checked
          void load(true)
        }}
      >
      Show archived
    </label>
  </div>

  <div class="grid gap-6 lg:grid-cols-[360px_minmax(0,1fr)]">
    <form class="card h-fit space-y-4 p-5" onsubmit={save}>
      <div class="flex items-center justify-between">
        <h2 class="text-lg font-semibold">{editing ? 'Edit requirement' : 'New requirement'}</h2>
        {#if editing}
          <button
            class="text-xs font-semibold text-slate-500 hover:text-ink"
            type="button"
            onclick={resetForm}
          >
            Cancel
          </button>
        {/if}
      </div>

      <div>
        <label class="label" for="title">Title</label>
        <input
          id="title"
          class="input"
          required
          maxlength="200"
          bind:value={title}
          placeholder="Passport or national ID"
        >
      </div>
      <div>
        <label class="label" for="description">What exactly is needed</label>
        <textarea
          id="description"
          class="input min-h-24"
          maxlength="5000"
          bind:value={description}
          placeholder="Upload a colour scan of the photo page. The document must still be valid."
        ></textarea>
      </div>
      <div>
        <label class="label" for="validity">Valid for (days after approval)</label>
        <input
          id="validity"
          class="input"
          type="number"
          min="1"
          max="3650"
          bind:value={validityDays}
          placeholder="No expiry"
        >
        <p class="mt-1 text-xs text-slate-500">Leave empty when the document does not expire.</p>
      </div>

      <button class="btn btn-primary w-full" type="submit" disabled={busy}>
        {busy ? 'Saving…' : editing ? 'Save changes' : 'Create requirement'}
      </button>
    </form>

    <div>
      <div class="card overflow-hidden">
        {#if loading}
          <p class="p-10 text-center text-sm text-slate-500">Loading requirements…</p>
        {:else if requirements.length === 0}
          <p class="p-10 text-center text-sm text-slate-500">
            {q.trim() ? 'No requirements match this search.' : 'No requirements yet.'}
          </p>
        {:else}
          <div class="overflow-x-auto">
            <table class="w-full text-left text-sm">
              <thead>
                <tr
                  class="border-b border-line text-[10px] uppercase tracking-[0.12em] text-slate-500"
                >
                  <th class="px-4 py-3 font-semibold">Requirement</th>
                  <th class="px-3 py-3 font-semibold">Validity</th>
                  <th class="px-3 py-3 font-semibold">Created</th>
                  <th class="px-4 py-3 text-right font-semibold">Actions</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-line">
                {#each requirements as requirement (requirement.id)}
                  <tr class="align-top {requirement.archived_at ? 'opacity-55' : ''}">
                    <td class="px-4 py-3">
                      <p class="font-semibold">{requirement.title}</p>
                      {#if requirement.description}
                        <p class="mt-0.5 line-clamp-2 text-xs text-slate-500">
                          {requirement.description}
                        </p>
                      {/if}
                      {#if requirement.archived_at}
                        <p
                          class="mt-1 text-[11px] font-semibold uppercase tracking-wide text-slate-500"
                        >
                          Archived
                        </p>
                      {/if}
                    </td>
                    <td class="mono px-3 py-3 text-xs text-slate-600">
                      {requirement.validity_days ? `${requirement.validity_days} days` : '—'}
                    </td>
                    <td class="mono px-3 py-3 text-xs text-slate-600">
                      {fmtDate(requirement.created_at)}
                    </td>
                    <td class="px-4 py-3 text-right">
                      <div class="flex justify-end gap-2">
                        <button
                          type="button"
                          class="btn btn-ghost px-2! py-1! text-xs"
                          onclick={() => startEdit(requirement)}
                        >
                          Edit
                        </button>
                        <button
                          type="button"
                          class="btn btn-ghost px-2! py-1! text-xs"
                          onclick={() => toggleArchive(requirement)}
                        >
                          {requirement.archived_at ? 'Restore' : 'Archive'}
                        </button>
                        {#if can('audit.read')}
                          <button
                            type="button"
                            class="btn btn-ghost px-2! py-1! text-xs"
                            onclick={() =>
                              (historyFor = historyFor === requirement.id ? null : requirement.id)}
                          >
                            {historyFor === requirement.id ? 'Hide history' : 'History'}
                          </button>
                        {/if}
                      </div>
                    </td>
                  </tr>
                  {#if historyFor === requirement.id}
                    <tr>
                      <td colspan="4" class="bg-paper/50 px-4 py-4">
                        <AuditTimeline requirementId={requirement.id} />
                      </td>
                    </tr>
                  {/if}
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>
      <Pagination hasMore={!!nextCursor} loading={loadingMore} onLoadMore={() => load(false)} />
    </div>
  </div>
{/if}
