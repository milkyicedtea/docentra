<script lang="ts">
  import '../app.css'
  import '@fontsource-variable/archivo'
  import '@fontsource-variable/public-sans'

  import { onMount } from 'svelte'
  import { api } from '#lib/api'
  import { initials } from '#lib/format'
  import { can, refresh, session } from '#lib/session.svelte'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'

  let { children } = $props()

  onMount(refresh)

  let path = $derived(page.url.pathname)
  let isLogin = $derived(path === '/login')

  $effect(() => {
    if (!session.loading && !session.user && !isLogin) {
      goto('/login')
    }
  })

  let nav = $derived(
    [
      { href: '/', label: 'My requests', show: true },
      { href: '/review', label: 'Review', show: can('submission.review') },
      { href: '/admin/requirements', label: 'Requirements', show: can('requirement.manage') },
      { href: '/admin/assignments', label: 'Assignments', show: can('assignment.manage') },
      { href: '/admin/users', label: 'People', show: can('user.manage') },
      { href: '/admin/roles', label: 'Roles', show: can('role.manage') },
    ].filter((item) => item.show)
  )

  function isActive(href: string): boolean {
    if (href === '/') return path === '/'
    return path.startsWith(href)
  }

  async function logout() {
    try {
      await api('/auth/logout', { method: 'POST' })
    } catch {
      // session is discarded client-side regardless
    }
    session.user = null
    await goto('/login')
  }
</script>

<svelte:head>
  <meta name="robots" content={isLogin ? 'index, follow' : 'noindex, nofollow'}>
</svelte:head>

<div class="min-h-screen">
  <header class="sticky top-0 z-20 border-b border-line bg-white/95 backdrop-blur">
    <div class="mx-auto flex h-16 w-full max-w-6xl items-center gap-6 px-4 sm:px-6">
      <a href="/" class="flex items-center gap-3">
        <span
          class="flex h-9 w-9 items-center justify-center rounded-md bg-navy font-display text-lg font-black text-white"
        >
          D
        </span>
        <span class="hidden leading-tight sm:block">
          <span class="block font-display text-[15px] font-bold tracking-tight">Docentra</span>
          <span class="block text-[10px] uppercase tracking-[0.18em] text-slate-500">
            Requirements desk
          </span>
        </span>
      </a>

      {#if session.user}
        <nav class="flex flex-1 items-center gap-1 overflow-x-auto" aria-label="Main">
          {#each nav as item (item.href)}
            <a
              href={item.href}
              class="whitespace-nowrap rounded-md px-3 py-1.5 text-sm font-medium transition-colors {isActive(
                item.href
              )
                ? 'bg-navy/8 text-navy'
                : 'text-slate-600 hover:bg-paper hover:text-ink'}"
            >
              {item.label}
            </a>
          {/each}
        </nav>

        <div class="ml-auto flex items-center gap-3">
          <div class="hidden text-right sm:block">
            <div class="text-sm font-semibold leading-tight">{session.user.display_name}</div>
            <div class="text-[11px] text-slate-500">
              {session.user.is_owner ? 'Owner' : (session.user.roles[0]?.name ?? 'No role')}
            </div>
          </div>
          <span
            class="flex h-8 w-8 items-center justify-center rounded-full bg-paper text-[11px] font-bold text-navy"
            title={session.user.email}
          >
            {initials(session.user.display_name)}
          </span>
          <button type="button" class="btn btn-ghost px-2.5! py-1.5!" onclick={logout}>
            Sign out
          </button>
        </div>
      {/if}
    </div>
  </header>

  <main class="mx-auto w-full max-w-6xl px-4 py-8 sm:px-6">
    {#if session.loading}
      <div class="py-24 text-center text-sm text-slate-500">Loading workspace…</div>
    {:else}
      {@render children()}
    {/if}
  </main>
</div>
