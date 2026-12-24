<script lang="ts">
  import { untrack } from 'svelte'
  import { api, errorMessage, type Role } from '#lib/api'
  import { permissionLabel } from '#lib/permissions'

  let {
    role = null,
    permissionKeys,
    onSaved,
    onCancel,
  }: {
    role?: Role | null
    permissionKeys: Array<string>
    onSaved: () => void
    onCancel: () => void
  } = $props()

  type Choice = 'none' | 'allow' | 'deny'

  function initialChoice(key: string): Choice {
    const entry = role?.permissions.find((permission) => permission.key === key)
    if (!entry) return 'none'
    return entry.allow ? 'allow' : 'deny'
  }

  let name = $state(untrack(() => role?.name ?? ''))
  let rank = $state<number>(untrack(() => role?.rank ?? 10))
  let isDefault = $state(untrack(() => role?.is_default ?? false))
  const choices = $state<Record<string, Choice>>(
    untrack(() => Object.fromEntries(permissionKeys.map((key) => [key, initialChoice(key)])))
  )
  let error = $state('')
  let busy = $state(false)

  async function save(event: SubmitEvent) {
    event.preventDefault()
    error = ''
    busy = true
    const permissions = Object.entries(choices)
      .filter(([, choice]) => choice !== 'none')
      .map(([key, choice]) => ({ key, allow: choice === 'allow' }))
    try {
      const body = JSON.stringify({
        name,
        rank: Number(rank),
        is_default: isDefault,
        permissions,
      })
      if (role) {
        await api(`/roles/${role.id}`, { method: 'PATCH', body })
      } else {
        await api('/roles', { method: 'POST', body })
      }
      onSaved()
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = false
    }
  }
</script>

<form class="card space-y-4 p-5" onsubmit={save}>
  <div class="grid gap-4 sm:grid-cols-[1fr_120px]">
    <div>
      <label class="label" for="role-name">Role name</label>
      <input id="role-name" class="input" required bind:value={name} placeholder="Site supervisor">
    </div>
    <div>
      <label class="label" for="role-rank">Rank</label>
      <input id="role-rank" class="input" type="number" min="0" required bind:value={rank}>
    </div>
  </div>
  <p class="text-xs text-slate-500">
    Lower rank means higher authority. When two roles disagree, the higher-authority role decides.
  </p>

  <fieldset>
    <legend class="label">Permissions</legend>
    <div class="rounded-lg border border-line">
      {#each permissionKeys as key (key)}
        <div
          class="flex items-center justify-between gap-3 border-b border-line px-3 py-2 last:border-0"
        >
          <div>
            <p class="text-sm font-medium">{permissionLabel(key)}</p>
            <p class="mono text-[10px] text-slate-400">{key}</p>
          </div>
          <select class="input !w-32 !py-1 text-xs" bind:value={choices[key]}>
            <option value="none">No opinion</option>
            <option value="allow">Allow</option>
            <option value="deny">Deny</option>
          </select>
        </div>
      {/each}
    </div>
  </fieldset>

  <label class="flex items-center gap-2 text-sm">
    <input type="checkbox" class="h-4 w-4 rounded border-line" bind:checked={isDefault}>
    Give this role to new people by default
  </label>

  {#if error}
    <p class="rounded-lg border border-stamp/30 bg-stamp/5 px-3 py-2 text-sm text-stamp">{error}</p>
  {/if}

  <div class="flex gap-2">
    <button class="btn btn-primary" type="submit" disabled={busy}>
      {busy ? 'Saving…' : role ? 'Save role' : 'Create role'}
    </button>
    <button class="btn btn-ghost" type="button" onclick={onCancel}>Cancel</button>
  </div>
</form>
