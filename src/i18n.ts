// Languages. Texts are written in English in the code and looked up in strings.ts.
import { MESSAGES, STRINGS, type Text } from "./strings";

export const LANGUAGES = { en: "English", de: "Deutsch", fr: "Français", pl: "Polski", ja: "日本語" } as const;
export type Language = keyof typeof LANGUAGES;

const isLanguage = (name: string | null): name is Language => !!name && name in LANGUAGES;
const ofWindows = navigator.languages.map((name) => name.slice(0, 2)).find(isLanguage) ?? "en";

let current: Language = "en";
export const language = () => current;
/** For dates and numbers. English follows the PC's own region. */
export const locale = () => (current === "en" ? undefined : current);

/** A text in the chosen language. Texts with "|" have plural forms for the first number. */
export function t(text: Text, ...values: (string | number)[]): string {
  const index = Object.keys(LANGUAGES).indexOf(current);
  let found: string = index ? STRINGS[text][index - 1] : text;
  if (found.includes("|")) {
    const forms = found.split("|");
    const form = new Intl.PluralRules(current).select(Number(values[0]));
    found = forms[form === "one" ? 0 : form === "few" ? 1 : forms.length - 1];
  }
  return found.replace(/\{(\d)\}/g, (_, position) => String(values[position]));
}

const PATTERNS = (Object.keys(MESSAGES) as (keyof typeof MESSAGES)[]).map((text) => ({
  text,
  pattern: new RegExp(`^${text.replace(/[.*+?^$()[\]\\]/g, "\\$&").replace(/\{\d\}/g, "(.+)")}$`, "s"),
}));

/** Translates what the backend says. Anything unknown, like Windows' own errors, stays as it is. */
export function translate(message: string) {
  for (const { text, pattern } of PATTERNS) {
    const match = pattern.exec(message);
    if (match) return t(text, ...match.slice(1));
  }
  return message;
}

/** The texts written in index.html, and how to replace each. */
const fixed: (() => void)[] = [];

function collect() {
  const add = (text: string | null, set: (translated: string) => void) => {
    const key = text?.trim().replace(/\s+/g, " ");
    if (key && key in STRINGS) fixed.push(() => set(t(key as Text)));
  };
  for (const node of document.body.querySelectorAll("*")) {
    for (const name of ["title", "aria-label", "placeholder"]) add(node.getAttribute(name), (text) => node.setAttribute(name, text));
    if (!node.childElementCount) add(node.textContent, (text) => (node.textContent = text));
  }
}
collect();

/** Switches the language, or to that of Windows if none was chosen. Returns whether it changed. */
export function setLanguage(name: string | null) {
  const next = isLanguage(name) ? name : ofWindows;
  if (next === current && document.documentElement.dataset.translated) return false;
  current = next;
  document.documentElement.lang = next;
  document.documentElement.dataset.translated = "yes";
  for (const update of fixed) update();
  return true;
}
