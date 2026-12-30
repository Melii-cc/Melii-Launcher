// Animations that need to know where things are. The rest live in theme.css.
import { el } from "./dom";
import { prefs } from "./prefs";

export const CALM = "cubic-bezier(0.22, 0.8, 0.24, 1)";
export const moves = () => prefs.performance === "high";
export const fades = () => prefs.performance !== "low";

const inView = (box: DOMRect) => box.bottom > 0 && box.top < innerHeight;

/** Runs a change to a list of cards, then lets every card glide from its old place to its new one. */
export function glide(list: HTMLElement, change: () => void) {
  const cards = () => [...list.querySelectorAll<HTMLElement>(".tile")];
  const old = new Map(moves() ? cards().map((card) => [card.dataset.id, card.getBoundingClientRect()]) : []);
  change();
  if (!old.size || document.body.matches(".entering, .opening") || !list.checkVisibility({ visibilityProperty: true })) return;
  for (const card of cards()) {
    const from = old.get(card.dataset.id);
    const to = card.getBoundingClientRect();
    if (!inView(to) && !(from && inView(from))) continue;
    if (!from) card.animate([{ opacity: 0, scale: 0.86 }, {}], { duration: 380, easing: CALM });
    else if (Math.abs(from.left - to.left) + Math.abs(from.top - to.top) > 1) {
      card.animate([{ translate: `${from.left - to.left}px ${from.top - to.top}px` }, { translate: "0 0" }], {
        duration: 460,
        easing: CALM,
      });
    }
  }
}

/** Grows an element out of a card, like an app folder on a phone. With `back` it shrinks into it. */
export async function unfold(panel: HTMLElement, card: Element | null, back = false) {
  if (!fades()) return;
  let small: Keyframe = { opacity: 0 };
  if (moves() && card) {
    const from = card.getBoundingClientRect();
    const to = panel.getBoundingClientRect();
    const x = from.left + from.width / 2 - to.left - to.width / 2;
    const y = from.top + from.height / 2 - to.top - to.height / 2;
    small = { opacity: 0, transform: `translate(${x}px, ${y}px) scale(${from.width / to.width}, ${from.height / to.height})` };
  }
  const animation = panel.animate([small, { opacity: 1, transform: "none" }], {
    duration: back ? 300 : 460,
    easing: back ? "cubic-bezier(0.5, 0, 0.3, 1)" : CALM,
    direction: back ? "reverse" : "normal",
    fill: "both",
  });
  await animation.finished.catch(() => {});
  if (!back) animation.cancel();
}

const rest = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** The logo greets you, dips, then flies towards you while the launcher opens up behind it. */
export async function openCurtain(curtain: HTMLElement, greeting: Promise<string>, opened: () => void) {
  const logo = curtain.querySelector("img")!;
  const text = curtain.querySelector("p")!;
  if (!fades()) {
    text.textContent = await greeting;
    await rest(900);
    opened();
    return curtain.remove();
  }
  const shown = logo.animate(
    moves() ? [{ opacity: 0, scale: 0.72 }, { opacity: 1, scale: 1 }] : [{ opacity: 0 }, { opacity: 1 }],
    { duration: 650, easing: CALM, fill: "both" },
  ).finished;
  await Promise.all([shown, greeting]);
  const letters = [...new Intl.Segmenter().segment(await greeting)].map(({ segment }) => el("span", {}, segment));
  text.replaceChildren(...letters);
  letters.forEach((letter, index) =>
    letter.animate([{ opacity: 0, translate: moves() ? "0 0.6em" : "0 0", filter: moves() ? "blur(6px)" : "none" }, { filter: "blur(0)" }], {
      duration: 620,
      delay: moves() ? index * 32 : 0,
      easing: CALM,
      fill: "backwards",
    }),
  );
  await rest(1250 + (moves() ? letters.length * 32 : 0));
  text.animate([{}, { opacity: 0, translate: moves() ? "0 14px" : "0 0" }], { duration: 320, easing: "ease-in", fill: "forwards" });
  setTimeout(opened, moves() ? 350 : 0);
  if (moves()) {
    logo.animate([{ scale: 1 }, { scale: 0.84, offset: 0.28, easing: "ease-in" }, { scale: 7, opacity: 0 }], {
      duration: 950,
      easing: "ease-in-out",
      fill: "both",
    });
    await curtain.animate([{ "--hole": "-3px" }, { "--hole": "-3px", offset: 0.22 }, { "--hole": "130vmax" }], {
      duration: 1250,
      easing: "cubic-bezier(0.6, 0, 0.3, 1)",
      fill: "both",
    }).finished;
  } else {
    await curtain.animate([{}, { opacity: 0 }], { duration: 350, fill: "both" }).finished;
  }
  curtain.remove();
}
