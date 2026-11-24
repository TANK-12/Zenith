// The scroll cue for panes and drawers (DESIGN.md section 2): while more content lies
// below, the host gets data-more (the CSS draws a 24px fade into the surface); while it
// scrolls, the scroller gets data-scrolling (the CSS shows a 6px thumb), cleared soon after.

const SETTLE_MS = 700;

/** Watch `scroller` inside `host`; returns a function that re-measures now. */
export function watchScroll(host, scroller) {
  let timer = 0;
  const measure = () => {
    const more =
      scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight > 1;
    if (more) host.dataset.more = "";
    else delete host.dataset.more;
  };
  scroller.addEventListener(
    "scroll",
    () => {
      measure();
      scroller.dataset.scrolling = "";
      clearTimeout(timer);
      timer = setTimeout(() => delete scroller.dataset.scrolling, SETTLE_MS);
    },
    { passive: true },
  );
  const sizes = new ResizeObserver(measure);
  const observeAll = () => {
    sizes.disconnect();
    sizes.observe(scroller);
    for (const child of scroller.children) sizes.observe(child);
  };
  new MutationObserver(() => {
    observeAll();
    measure();
  }).observe(scroller, { childList: true });
  observeAll();
  measure();
  return measure;
}
