// Small helpers for building the page.

const ICONS: Record<string, string> = {
  play: '<circle cx="12" cy="12" r="10" fill="currentColor" stroke="none"/><path d="M10 8v8l6-4z" fill="var(--main)" stroke="none"/>',
  stop: '<rect x="5" y="5" width="14" height="14" rx="2" fill="currentColor" stroke="none"/>',
  search: '<circle cx="11" cy="11" r="6.500"/><path d="m16 16 4.500 4.500"/>',
  down: '<path d="m6 9.500 6 6 6-6"/>',
  up: '<path d="m6 14.500 6-6 6 6"/>',
  check: '<path d="m5 12.500 4.500 4.500L19 7.500"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  trophy: '<path d="M7.500 4.500h9V10a4.500 4.500 0 0 1-9 0zM7.500 6H4.500c0 3 1 4.500 3.500 5m8.500-5h3c0 3-1 4.500-3.500 5M12 14.500V18m-3.500 1.500h7"/>',
  left: '<path d="m14.500 6-6 6 6 6"/>',
  right: '<path d="m9.500 6 6 6-6 6"/>',
  minimize: '<path d="M7 12h10"/>',
  maximize: '<rect x="7" y="7" width="10" height="10" rx="1.500"/>',
  close: '<path d="m7 7 10 10m0-10L7 17"/>',
  grid: '<g fill="currentColor" stroke="none"><rect x="4" y="4" width="7" height="7" rx="2"/><rect x="13" y="4" width="7" height="7" rx="2"/><rect x="4" y="13" width="7" height="7" rx="2"/><rect x="13" y="13" width="7" height="7" rx="2"/></g>',
  import: '<path class="fall" d="M12 4v11m-4.500-4.500L12 15l4.500-4.500"/><path d="M4.500 15.500V18a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-2.500"/>',
  shop: '<path d="M5.500 8.500h13l1 11h-15z"/><path d="M8.500 11V8a3.500 3.500 0 0 1 7 0v3"/>',
  trash: '<path class="lid" d="M5 7h14M9.500 7V4.500h5V7"/><path d="m7 7 1 12.500h8L17 7"/>',
  reset: '<path d="M5 12a7 7 0 1 0 2.200-5.100L5 9m0-4.500V9h4.500"/>',
  star: '<path d="m12 3.500 2.600 5.400 5.900.800-4.300 4.100 1 5.900-5.200-2.800-5.200 2.800 1-5.900-4.300-4.100 5.900-.800z"/>',
  edit: '<path d="M5 19h3.500L19 8.500 15.500 5 5 15.500z"/>',
  folder: '<path d="M3.500 7A1.500 1.500 0 0 1 5 5.500h4l2 2.500h8a1.500 1.500 0 0 1 1.500 1.500V17a1.500 1.500 0 0 1-1.500 1.500H5A1.500 1.500 0 0 1 3.500 17z"/>',
  section: '<path d="M4 6h16"/><rect x="4" y="10" width="7" height="9" rx="2"/><rect x="13" y="10" width="7" height="9" rx="2"/>',
  code: '<path d="m8.500 7.500-5 4.500 5 4.500m7-9 5 4.500-5 4.500"/>',
  person: '<circle cx="12" cy="9" r="3.700"/><path d="M5 20c.700-4 3.500-6 7-6s6.300 2 7 6"/>',
};

export const icon = (name: string) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.800" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]}</svg>`;

export const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

export type Child = Node | string | false | null | undefined | 0 | "";

/** Creates an element. Text always goes in as text, so game names can't inject markup. */
export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children.filter((c): c is Node | string => !!c));
  return node;
}

export function iconEl(name: string) {
  const span = el("span", { className: "icon" });
  span.innerHTML = icon(name);
  return span;
}

export const button = (label: string, className: string, onclick: () => void, iconName?: string) =>
  el("button", { type: "button", className, onclick }, iconName && iconEl(iconName), label);

export const image = (src: string, className: string) => el("img", { src, className, alt: "", draggable: false });
