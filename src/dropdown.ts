// A round dropdown menu in the launcher's own style.
import { setFont } from "./fonts";
import { el, iconEl } from "./dom";

export interface Option {
  value: string;
  label: string;
  /** Shows the label in this title font. */
  font?: string;
}

export interface Dropdown {
  node: HTMLElement;
  value: string;
  set(options: Option[], value: string): void;
}

/** The label is a function because the language can change. */
export function dropdown(label: () => string, options: Option[], value: string, picked: (value: string) => void): Dropdown {
  const current = el("span", { className: "current" });
  const opener = el("button", { type: "button", className: "opener" }, current, iconEl("down"));
  const list = el("div", { className: "options", popover: "auto" });
  list.setAttribute("role", "listbox");
  opener.setAttribute("aria-haspopup", "listbox");
  // The browser closes it on Esc or a click elsewhere, and places it at its button.
  opener.popoverTargetElement = list;

  const items = () => [...list.children] as HTMLElement[];
  const chosen = () => items().find((item) => item.dataset.value === dropdown.value);

  const dropdown: Dropdown = {
    node: el("div", { className: "dropdown" }, opener, list),
    value,
    set(options, value) {
      dropdown.value = value;
      list.replaceChildren(
        ...options.map((option) => {
          const text = el("span", {}, option.label);
          if (option.font) {
            text.className = "title";
            setFont(text, option.font);
          }
          const item = el("button", { type: "button", tabIndex: -1 }, text, iconEl("check"));
          item.dataset.value = option.value;
          item.setAttribute("role", "option");
          item.onclick = () => {
            dropdown.value = option.value;
            mark();
            list.hidePopover();
            picked(option.value);
          };
          return item;
        }),
      );
      mark();
    },
  };

  function mark() {
    const text = chosen()?.firstChild?.textContent ?? "";
    current.textContent = text;
    list.setAttribute("aria-label", label());
    opener.setAttribute("aria-label", `${label()}: ${text}`);
    for (const item of items()) item.setAttribute("aria-selected", String(item === chosen()));
  }

  list.ontoggle = (event) => {
    if ((event as ToggleEvent).newState === "open") (chosen() ?? items()[0])?.focus();
  };
  opener.onkeydown = (event) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    list.showPopover({ source: opener } as never);
  };
  list.onkeydown = (event) => {
    const all = items();
    const index = all.indexOf(document.activeElement as HTMLElement);
    const next = { ArrowUp: index - 1, ArrowDown: index + 1, Home: 0, End: all.length - 1 }[event.key];
    if (event.key === "Tab") list.hidePopover();
    if (next === undefined) return;
    event.preventDefault();
    all[(next + all.length) % all.length].focus();
  };

  dropdown.set(options, value);
  return dropdown;
}
