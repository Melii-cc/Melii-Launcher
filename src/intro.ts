// The first start: a few questions, one after the other, that slide past.
import { button, el } from "./dom";
import { t } from "./i18n";
import { CALM, fades, moves } from "./motion";
import { sound } from "./sounds";
import { paintWall } from "./walls";

export interface Step {
  title: () => string;
  text?: () => string;
  content: () => HTMLElement;
}

export interface Intro {
  /** Builds the current step again, e.g. in another language. */
  redraw(): void;
}

export function startIntro(host: HTMLElement, steps: Step[], finish: () => void): Intro {
  const wall = el("div", { className: "wall" });
  const stage = el("div", { className: "stage" });
  const back = button("", "plain", () => go(index - 1), "left");
  const next = button("", "main", () => go(index + 1));
  const dots = el("div", { className: "dots" }, ...steps.map(() => el("i")));
  let index = 0;
  let finished = false;

  function build() {
    const { title, text, content } = steps[index];
    const step = el("form", { className: "step" }, el("h1", {}, title()), text && el("p", {}, text()), content());
    // Enter in a text field goes on.
    step.onsubmit = (event) => {
      event.preventDefault();
      if (!document.activeElement?.matches("[type=search]")) go(index + 1);
    };
    return step;
  }

  function labels() {
    back.lastChild!.textContent = t("Back");
    back.inert = !index;
    back.classList.toggle("away", !index);
    next.textContent = t(index === steps.length - 1 ? "Let's go" : "Next");
    [...dots.children].forEach((dot, i) => dot.classList.toggle("on", i === index));
  }

  function show(direction: number) {
    const old = [...stage.children] as HTMLElement[];
    const step = build();
    for (const node of old) {
      node.inert = true;
      if (!fades()) node.remove();
      else {
        const to = { opacity: 0, translate: moves() ? `${direction * -90}px 0` : "0 0" };
        void node.animate([{}, to], { duration: 260, easing: "ease-in", fill: "forwards" }).finished.then(() => node.remove());
      }
    }
    stage.append(step);
    if (fades()) {
      [...step.children].forEach((node, i) =>
        node.animate([{ opacity: 0, translate: moves() ? `${direction * 90}px 0` : "0 0" }, {}], {
          duration: 620,
          delay: (old.length ? 160 : 0) + i * 80,
          easing: CALM,
          fill: "backwards",
        }),
      );
    }
    labels();
    (step.querySelector<HTMLElement>(".line:not([type=search]), input:checked[type=radio]") ?? next).focus({ preventScroll: true });
  }

  function go(to: number) {
    if (to < 0 || finished) return;
    if (to === steps.length) {
      finished = true;
      return finish();
    }
    sound(to > index ? "select" : "back");
    const direction = Math.sign(to - index);
    index = to;
    show(direction);
  }

  paintWall(wall, "moving", null);
  // The label is its own node, so the icon stays when the text changes.
  back.append(el("span"));
  host.replaceChildren(wall, stage, el("div", { className: "intro-bar" }, back, dots, next));
  show(1);

  return {
    redraw() {
      const step = build();
      stage.replaceChildren(step);
      labels();
      if (fades()) step.animate([{ opacity: 0 }, {}], { duration: 380 });
      step.querySelector<HTMLElement>("input:checked")?.focus({ preventScroll: true });
    },
  };
}
