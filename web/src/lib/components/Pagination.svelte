<script lang="ts">
  let {
    hasMore,
    loading,
    onLoadMore,
    label = 'Load more',
  }: {
    hasMore: boolean
    loading: boolean
    onLoadMore: () => void
    label?: string
  } = $props()
</script>

{#if hasMore}
  <div class="mt-4 flex justify-center">
    <button type="button" class="btn btn-ghost" onclick={onLoadMore} disabled={loading}>
      {loading ? 'Loading…' : label}
    </button>
  </div>
{/if}
