<script lang="ts">
  import { onMount } from 'svelte'

  onMount(() => {
    document.title = 'Roles · Docentra'
  })

  import { api, errorMessage, type Role } from '#lib/api'
  import RoleEditor from '#lib/components/RoleEditor.svelte'
  import { onServerEvent } from '#lib/events'
  import { permissionLabel } from '#lib/permissions'
  import { can } from '#lib/session.svelte'

  let roles = $state<Array<Role>>([])
  let permissionKeys = $state<Array<string>>([])
  let loading = $state(true)
  let error = $state('')

  let editorOpen = $state(false)
  let editing = $state<Role | null>(null)

  async function load() {
    try {
      const [roleList, keys] = await Promise.all([
        api<Array<Role>>('/roles'),
        api<Array<string>>('/permissions'),
      ])
      roles = roleList
      permissionKeys = keys
      error = ''
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      loading = false
    }
  }

  onMount(() => {
    if (can('role.manage')) void load()
    return onServerEvent(['roles.changed'], load)
  })

  function openCreate() {
    editing = null
    editorOpen = true
  }

  function openEdit(role: Role) {
    editing = role
    editorOpen = true
  }

  async function saved() {
    editorOpen = false
    editing = null
    await load()
  }
</script>

{#if !can('role.manage')}
  <div class="card p-10 text-center">
    <p class="font-display text-lg font-semibold">You cannot manage roles.</p>
    <p class="mt-1 text-sm text-slate-600">
      Ask an administrator for the “Manage roles” permission.
    </p>
  </div>
{:else}
  <header class="mb-8 flex flex-wrap items-end justify-between gap-3">
    <div>
      <p class="eyebrow">Administration</p>
      <h1 class="mt-1 text-2xl font-bold sm:text-3xl">Roles and permissions</h1>
      <p class="mt-1 text-sm text-slate-600">
        A person can hold several roles. For each permission, the highest-authority role that states
        an opinion decides.
      </p>
    </div>
    {#if !editorOpen}
      <button type="button" class="btn btn-primary" onclick={openCreate}>New role</button>
    {/if}
  </header>

  {#if error}
    <p class="mb-4 rounded-lg border border-stamp/30 bg-stamp/5 px-3 py-2 text-sm text-stamp">
      {error}
    </p>
  {/if}

  {#if editorOpen}
    <div class="mb-6">
      {#key editing?.id ?? 'new'}
        <RoleEditor
          role={editing}
          {permissionKeys}
          onSaved={saved}
          onCancel={() => {
            editorOpen = false
            editing = null
          }}
        />
      {/key}
    </div>
  {/if}

  {#if loading}
    <div class="card p-10 text-center text-sm text-slate-500">Loading roles…</div>
  {:else}
    <div class="space-y-3">
      {#each roles as role (role.id)}
        <article class="card p-5">
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div>
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="text-lg font-semibold">{role.name}</h2>
                <span class="mono rounded bg-paper px-1.5 py-0.5 text-[11px] text-slate-600">
                  rank {role.rank}
                </span>
                {#if role.is_default}
                  <span
                    class="rounded bg-navy/10 px-1.5 py-0.5 text-[10px] font-bold uppercase tracking-wide text-navy"
                  >
                    Default
                  </span>
                {/if}
              </div>
              <div class="mt-2 flex flex-wrap gap-1.5">
                {#each role.permissions as permission (permission.key)}
                  <span
                    class="rounded px-1.5 py-0.5 text-[11px] font-medium {permission.allow
                      ? 'bg-approve/10 text-approve'
                      : 'bg-stamp/10 text-stamp'}"
                    title={permission.key}
                  >
                    {permission.allow ? 'Allow' : 'Deny'}: {permissionLabel(permission.key)}
                  </span>
                {:else}
                  <span class="text-xs text-slate-500"
                    >No explicit permissions (denied by default).</span
                  >
                {/each}
              </div>
            </div>
            <button
              type="button"
              class="btn btn-ghost px-2.5! py-1! text-xs"
              onclick={() => openEdit(role)}
            >
              Edit
            </button>
          </div>
        </article>
      {/each}
    </div>
  {/if}
{/if}
