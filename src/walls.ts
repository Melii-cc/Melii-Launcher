// Backgrounds for the library, drawn in the main color. theme.css has their shapes.
import { el, image } from "./dom";
import type { Text } from "./strings";

export const WALLS: Record<string, Text> = {
  plain: "Plain",
  blobs: "Blobs",
  moving: "Moving blobs",
  waves: "Waves",
  glow: "Glow",
  picture: "My picture",
};

const WAVES = `<svg viewBox="0 0 1200 760" preserveAspectRatio="none" aria-hidden="true">
<path d="M0 330C190 230 330 250 520 340s400 120 680-40V760H0z"/>
<path d="M0 480C240 560 360 390 620 450s380 130 580 10V760H0z"/>
<path d="M0 640C160 560 380 580 600 640s420 40 600-50V760H0z"/></svg>`;

/** Fills an element with a background. Used for the library itself and for the small previews. */
export function paintWall(node: HTMLElement, wall: string, picture: string | null) {
  const key = `${wall} ${wall === "picture" ? picture : ""}`;
  if (node.dataset.shown === key) return; // so moving blobs don't jump back
  node.dataset.shown = key;
  node.dataset.wall = wall;
  if (wall === "waves") node.innerHTML = WAVES;
  else if (wall === "picture" && picture) node.replaceChildren(image(picture, ""));
  else if (wall === "blobs" || wall === "moving") node.replaceChildren(...Array.from({ length: 6 }, () => el("i")));
  else node.replaceChildren();
}
