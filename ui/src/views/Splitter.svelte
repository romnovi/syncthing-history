<script lang="ts">
  import { setListWidth } from '../lib/state.svelte';

  /** The current width of the list, which starts at the left edge of the window. */
  const { width }: { width: number } = $props();

  function grab(event: PointerEvent & { currentTarget: HTMLElement }) {
    event.preventDefault(); // or the browser would drag the link below the pointer
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  function drag(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (event.currentTarget.hasPointerCapture(event.pointerId)) setListWidth(Math.max(1, event.clientX));
  }

  function press(event: KeyboardEvent) {
    const step = { ArrowLeft: -20, ArrowRight: 20 }[event.key];
    if (step) setListWidth(width + step);
  }
</script>

<!-- A separator that can be moved is a control, although the linter does not know it. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="splitter"
  role="separator"
  tabindex="0"
  aria-orientation="vertical"
  aria-label="Width of the list"
  aria-valuenow={width}
  title="Drag to change the width, double-click to reset"
  onpointerdown={grab}
  onpointermove={drag}
  onkeydown={press}
  ondblclick={() => setListWidth(0)}
></div>
