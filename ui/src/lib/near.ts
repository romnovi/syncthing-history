/** Calls `action` when the element is in view in the list, or soon will be. */
export const near = (action: () => void) => (node: HTMLElement) => {
  const observer = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && action(), {
    root: node.closest('.list'),
    rootMargin: '500px',
  });
  observer.observe(node);
  return () => observer.disconnect();
};
