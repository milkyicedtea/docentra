<script lang="ts">
  import { statusMeta } from '#lib/status'

  let { status }: { status: string } = $props()
  let meta = $derived(statusMeta(status))
</script>

<span
  class="inline-flex items-center rounded-full px-2 py-0.5 text-[10px] font-bold uppercase tracking-[0.08em] {meta.tone}"
>
  {meta.label}
</span>
