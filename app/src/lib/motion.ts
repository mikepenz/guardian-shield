// The few things CSS can't do alone. The motion itself is at the end of app.css.
import { quintOut } from 'svelte/easing';
import { slide } from 'svelte/transition';

/** A section that opens and closes grows and shrinks, so what is below it moves instead of jumping. Same time and curve as
 *  the rest (`--d-m`, `--out`). With reduced motion it is at once. Put it on the one element inside the `{#if}`. */
export function unfold(node: Element) {
  return slide(node, { duration: matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 220, easing: quintOut });
}

/** Keeps the `.thumb` of a list under its chosen item. It glides when the choice changes, and jumps when only the layout does. */
export function glide(node: HTMLElement, chosen: string) {
  const thumb = node.querySelector<HTMLElement>(':scope > .thumb')!;
  let item: HTMLElement | null = null, box = '';
  function place() {
    const next = node.querySelector<HTMLElement>(chosen);
    // Nothing is chosen, or the list is not on screen. The next choice then appears where it is.
    if (!next?.offsetWidth) { thumb.hidden = true; item = null; box = ''; return; }
    const { offsetLeft: x, offsetTop: y, offsetWidth: w, offsetHeight: h } = next;
    if (next === item && box === `${x} ${y} ${w} ${h}`) return;
    thumb.classList.toggle('glides', !!item && item !== next);
    Object.assign(thumb.style, { transform: `translate(${x}px, ${y}px)`, width: `${w}px`, height: `${h}px` });
    thumb.hidden = false;
    item = next;
    box = `${x} ${y} ${w} ${h}`;
  }
  // Sizes change with the window, a late font, or an item that shows up late.
  const sizes = new ResizeObserver(place);
  const watch = () => { sizes.observe(node); for (const child of node.children) if (child !== thumb) sizes.observe(child); };
  const changes = new MutationObserver(() => { watch(); place(); });
  changes.observe(node, { subtree: true, childList: true, attributeFilter: ['aria-current', 'aria-pressed'] });
  watch();
  place();
  return { destroy() { sizes.disconnect(); changes.disconnect(); } };
}

/** A new screen starts at its top, or where it was left when it is the one that its subscreen came back to. */
export function top(node: HTMLElement, at = 0) {
  const scroller = node.parentElement!;
  scroller.scrollTop = at;
  // The page may not be tall enough yet at this very moment, as fonts and lists settle in the next frame.
  if (at) requestAnimationFrame(() => { if (scroller.scrollTop !== at) scroller.scrollTop = at; });
}

const seen = new Set<string>();
/** The bars of a chart grow the first time it is shown, and not again. */
export function rise(node: HTMLElement, chart: string) {
  if (seen.has(chart)) return;
  seen.add(chart);
  node.classList.add('rise');
  const timer = setTimeout(() => node.classList.remove('rise'), 500);
  return { destroy: () => clearTimeout(timer) };
}

/** Keeps a closed layer for a moment, so it can be seen leaving. Svelte makes it inert meanwhile. */
export const linger = (_: Element) => ({ duration: matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 120 });
