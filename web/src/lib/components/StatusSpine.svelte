<script lang="ts">
  import { statusMeta } from '#lib/status'

  let { status }: { status: string } = $props()
  let meta = $derived(statusMeta(status))
  const stages = [1, 2, 3]
</script>

<div
  class="flex h-9 w-1.5 shrink-0 flex-col gap-[3px]"
  role="img"
  aria-label="Progress: {meta.label}"
>
  {#each stages as stage (stage)}
    <span
      class="flex-1 rounded-full transition-colors {stage <= meta.stage ? meta.spine : 'bg-line'}"
    ></span>
  {/each}
</div>
