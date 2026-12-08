<script lang="ts">
  import { onMount } from 'svelte'

  onMount(() => {
    document.title = 'People · Docentra'
  })

  import { api, errorMessage, type Page, type Role, type User } from '#lib/api'
  import Pagination from '#lib/components/Pagination.svelte'
  import { onServerEvent } from '#lib/events'
  import { fmtDate } from '#lib/format'
  import { can } from '#lib/session.svelte'

  let users = $state<Array<User>>([])
  let roles = $state<Array<Role>>([])
  let loading = $state(true)
  let loadingMore = $state(false)
  let nextCursor = $state<string | null>(null)
  let q = $state('')
  let searchTimer: number | undefined
  let error = $state('')
  let notice = $state('')
  let busy = $state(false)

  let email = $state('')
  let displayName = $state('')
  let password = $state('')
  let isExternal = $state(false)
  let newRoleIds = $state<Array<string>>([])

  let editingId = $state<string | null>(null)
  let editRoleIds = $state<Array<string>>([])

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
      const userPage = await api<Page<User>>(`/users?${params.toString()}`)
      users = reset ? userPage.items : [...users, ...userPage.items]
      nextCursor = userPage.next_cursor
      if (reset) {
        roles = await api<Array<Role>>('/roles')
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
    if (can('user.manage')) void load()
    return onServerEvent(['users.changed', 'roles.changed'], () => {
      void load(true)
    })
  })

  async function create(event: SubmitEvent) {
    event.preventDefault()
    error = ''
    notice = ''
    busy = true
    try {
      await api('/users', {
        method: 'POST',
        body: JSON.stringify({
          email,
          display_name: displayName,
          password,
          role_ids: newRoleIds,
          is_external: isExternal,
        }),
      })
      notice = 'Person added. Share the temporary password with them privately.'
      email = ''
      displayName = ''
      password = ''
      isExternal = false
      newRoleIds = []
      await load(true)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = false
    }
  }

  function startEditing(user: User) {
    editingId = user.id
    editRoleIds = user.roles.map((role) => role.id)
    error = ''
  }

  async function saveRoles(user: User) {
    error = ''
    busy = true
    try {
      await api(`/users/${user.id}`, {
        method: 'PATCH',
        body: JSON.stringify({ role_ids: editRoleIds }),
      })
      editingId = null
      notice = 'Roles updated.'
      await load(true)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = false
    }
  }

  async function toggleDisabled(user: User) {
    error = ''
    busy = true
    try {
      await api(`/users/${user.id}`, {
        method: 'PATCH',
        body: JSON.stringify({ disabled: !user.disabled_at }),
      })
      await load(true)
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = false
    }
  }
</script>

{#if !can('user.manage')}
  <div class="card p-10 text-center">
    <p class="font-display text-lg font-semibold">You cannot manage people.</p>
    <p class="mt-1 text-sm text-slate-600">
      Ask an administrator for the “Manage people” permission.
    </p>
  </div>
{:else}
  <header class="mb-8">
    <p class="eyebrow">Administration</p>
    <h1 class="mt-1 text-2xl font-bold sm:text-3xl">People</h1>
    <p class="mt-1 text-sm text-slate-600">
      Accounts are created here. Internal and external people receive the same assignments; only
      their roles differ.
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
      placeholder="Search name or email"
      bind:value={q}
      oninput={scheduleSearch}
    >
  </div>

  <div class="grid gap-6 lg:grid-cols-[380px_minmax(0,1fr)]">
    <form class="card h-fit space-y-4 p-5" onsubmit={create}>
      <h2 class="text-lg font-semibold">Add a person</h2>
      <div>
        <label class="label" for="email">Email</label>
        <input id="email" class="input" type="email" required bind:value={email}>
      </div>
      <div>
        <label class="label" for="display-name">Display name</label>
        <input id="display-name" class="input" required bind:value={displayName}>
      </div>
      <div>
        <label class="label" for="password">Temporary password</label>
        <input
          id="password"
          class="input"
          type="password"
          minlength="10"
          required
          bind:value={password}
        >
        <p class="mt-1 text-xs text-slate-500">
          At least 10 characters. Shown once to share manually.
        </p>
      </div>
      <fieldset>
        <legend class="label">Roles</legend>
        <div class="space-y-1.5">
          {#each roles as role (role.id)}
            <label class="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                class="h-4 w-4 rounded border-line"
                value={role.id}
                bind:group={newRoleIds}
              >
              <span>{role.name}</span>
              <span class="mono text-[10px] text-slate-400">rank {role.rank}</span>
            </label>
          {/each}
        </div>
        <p class="mt-1 text-xs text-slate-500">No role selected uses the default role.</p>
      </fieldset>
      <label class="flex items-center gap-2 text-sm">
        <input type="checkbox" class="h-4 w-4 rounded border-line" bind:checked={isExternal}>
        External person
      </label>
      <button class="btn btn-primary w-full" type="submit" disabled={busy}>
        {busy ? 'Adding…' : 'Add person'}
      </button>
    </form>

    <div class="card overflow-hidden">
      {#if loading}
        <p class="p-10 text-center text-sm text-slate-500">Loading people…</p>
      {:else if users.length === 0}
        <p class="p-10 text-center text-sm text-slate-500">No accounts yet.</p>
      {:else}
        <div class="overflow-x-auto">
          <table class="w-full text-left text-sm">
            <thead>
              <tr
                class="border-b border-line text-[10px] uppercase tracking-[0.12em] text-slate-500"
              >
                <th class="px-4 py-3 font-semibold">Person</th>
                <th class="px-3 py-3 font-semibold">Roles</th>
                <th class="px-3 py-3 font-semibold">Status</th>
                <th class="px-4 py-3 text-right font-semibold">Actions</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-line">
              {#each users as user (user.id)}
                <tr class="align-top">
                  <td class="px-4 py-3">
                    <p class="font-semibold">{user.display_name}</p>
                    <p class="text-xs text-slate-500">{user.email}</p>
                    <p class="mono mt-0.5 text-[10px] text-slate-400">
                      joined {fmtDate(user.created_at)}
                    </p>
                  </td>
                  <td class="px-3 py-3">
                    {#if editingId === user.id}
                      <div class="space-y-1">
                        {#each roles as role (role.id)}
                          <label class="flex items-center gap-2 text-xs">
                            <input
                              type="checkbox"
                              class="h-3.5 w-3.5 rounded border-line"
                              value={role.id}
                              bind:group={editRoleIds}
                            >
                            {role.name}
                          </label>
                        {/each}
                        <div class="flex gap-2 pt-1">
                          <button
                            type="button"
                            class="btn btn-primary px-2! py-1! text-[11px]"
                            onclick={() => saveRoles(user)}
                            disabled={busy}
                          >
                            Save
                          </button>
                          <button
                            type="button"
                            class="btn btn-ghost px-2! py-1! text-[11px]"
                            onclick={() => (editingId = null)}
                          >
                            Cancel
                          </button>
                        </div>
                      </div>
                    {:else}
                      <div class="flex flex-wrap gap-1">
                        {#each user.roles as role (role.id)}
                          <span class="rounded bg-paper px-1.5 py-0.5 text-[11px] font-medium">
                            {role.name}
                          </span>
                        {:else}
                          <span class="text-xs text-slate-400">No role</span>
                        {/each}
                        {#if user.is_owner}
                          <span
                            class="rounded bg-navy/10 px-1.5 py-0.5 text-[11px] font-semibold text-navy"
                          >
                            Owner
                          </span>
                        {/if}
                      </div>
                    {/if}
                  </td>
                  <td class="px-3 py-3">
                    {#if user.disabled_at}
                      <span class="text-xs font-semibold text-stamp">Disabled</span>
                    {:else}
                      <span class="text-xs font-semibold text-approve">Active</span>
                    {/if}
                    {#if user.is_external}
                      <p class="text-[11px] text-slate-500">External</p>
                    {/if}
                  </td>
                  <td class="px-4 py-3 text-right">
                    <div class="flex justify-end gap-2">
                      <button
                        type="button"
                        class="btn btn-ghost px-2! py-1! text-xs"
                        onclick={() => startEditing(user)}
                      >
                        Roles
                      </button>
                      <button
                        type="button"
                        class="btn btn-ghost px-2! py-1! text-xs"
                        onclick={() => toggleDisabled(user)}
                        disabled={busy}
                      >
                        {user.disabled_at ? 'Enable' : 'Disable'}
                      </button>
                    </div>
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
