<script lang="ts">
  const { src, alt }: { src: string; alt: string } = $props();

  /** Width and height, once the picture is loaded. */
  let size = $state('');
  let failed = $state(false);
  function loaded(event: Event) {
    const { naturalWidth, naturalHeight } = event.currentTarget as HTMLImageElement;
    size = `${naturalWidth} × ${naturalHeight} pixels`;
  }
</script>

{#if failed}
  <p class="notice">Your browser cannot show this picture. You can download it.</p>
{:else}
  <div class="bar"><span>{size}</span></div>
  <img class="picture" {src} {alt} onload={loaded} onerror={() => (failed = true)} />
{/if}
