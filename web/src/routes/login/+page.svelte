<script lang="ts">
  import { onMount } from 'svelte'
  import { api, errorMessage, type Me } from '#lib/api'
  import { session } from '#lib/session.svelte'
  import { goto } from '$app/navigation'

  onMount(() => {
    document.title = 'Sign in · Docentra'
  })

  let email = $state('')
  let password = $state('')
  let error = $state('')
  let busy = $state(false)

  $effect(() => {
    if (!session.loading && session.user) {
      goto('/')
    }
  })

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    error = ''
    busy = true
    try {
      session.user = await api<Me>('/auth/login', {
        method: 'POST',
        body: JSON.stringify({ email, password }),
      })
      session.loading = false
      await goto('/')
    } catch (caught) {
      error = errorMessage(caught)
    } finally {
      busy = false
    }
  }
</script>

<svelte:head>
  <meta property="og:title" content="Docentra — every document, accounted for">
  <meta
    property="og:description"
    content="Collect, review, and track the documents your organisation requires."
  >
</svelte:head>

<div class="grid overflow-hidden rounded-2xl border border-line bg-white shadow-sm md:grid-cols-2">
  <section class="flex flex-col justify-between bg-ink p-8 text-white sm:p-12">
    <div>
      <p class="text-[11px] font-semibold uppercase tracking-[0.22em] text-white/50">
        Docentra / Requirements desk
      </p>
      <h1 class="mt-6 max-w-sm font-display text-4xl font-bold leading-[1.05] sm:text-5xl">
        Every document, accounted for.
      </h1>
      <p class="mt-4 max-w-sm text-sm leading-relaxed text-white/70">
        Define what your organisation needs, assign it to a person, and see what is outstanding,
        under review, or approved.
      </p>
    </div>

    <ol class="mt-10 grid gap-3 text-sm text-white/80">
      <li class="flex gap-3">
        <span class="mono text-white/40">01</span>
        <span>Required documents are defined once.</span>
      </li>
      <li class="flex gap-3">
        <span class="mono text-white/40">02</span>
        <span>Every person receives their own request and state.</span>
      </li>
      <li class="flex gap-3">
        <span class="mono text-white/40">03</span>
        <span>Uploads stay pending until a reviewer decides.</span>
      </li>
    </ol>
  </section>

  <section class="p-8 sm:p-12">
    <p class="eyebrow">Sign in</p>
    <h2 class="mt-1 text-2xl font-bold">Continue to your desk</h2>
    <p class="mt-1 text-sm text-slate-600">Accounts are created by an administrator.</p>

    <form class="mt-8 space-y-5" onsubmit={submit}>
      <div>
        <label class="label" for="email">Email</label>
        <input
          id="email"
          class="input"
          type="email"
          autocomplete="username"
          required
          bind:value={email}
        >
      </div>
      <div>
        <label class="label" for="password">Password</label>
        <input
          id="password"
          class="input"
          type="password"
          autocomplete="current-password"
          required
          bind:value={password}
        >
      </div>

      {#if error}
        <p
          class="rounded-lg border border-stamp/30 bg-stamp/5 px-3 py-2 text-sm text-stamp"
          role="alert"
        >
          {error}
        </p>
      {/if}

      <button class="btn btn-primary w-full" type="submit" disabled={busy}>
        {busy ? 'Signing in…' : 'Sign in'}
      </button>
    </form>
  </section>
</div>
