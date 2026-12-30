// The notification for an unlocked achievement. The backend opens and closes its window.
import { convertFileSrc } from "@tauri-apps/api/core";
import { el, iconEl, image } from "./dom";
import { setLanguage, t } from "./i18n";
import { CALM, fades, moves } from "./motion";
import { applyPrefs } from "./prefs";

declare global {
  interface Window {
    POPUP: { game: string; language: string | null; name: string; icon: string | null };
  }
}

const { game, language, name, icon } = window.POPUP;
/** Shorter than the time the window stays open; see src-tauri/src/popup.rs. */
const LEAVE_AFTER = 4600;

applyPrefs();
setLanguage(language);

const picture = icon ? image(convertFileSrc(icon), "") : iconEl("trophy");
if (icon) picture.onerror = () => picture.replaceWith(iconEl("trophy"));
const card = el(
  "div",
  { className: "unlocked achievement" },
  picture,
  el("div", {}, el("span", {}, t("Achievement unlocked")), el("strong", {}, name), el("span", {}, game)),
);
document.body.append(card);

const away = { opacity: 0, translate: moves() ? "0 24px" : "0 0" };
if (fades()) card.animate([away, {}], { duration: 600, easing: CALM });
if (moves()) picture.animate([{ scale: 0.6 }, { scale: 1.12, offset: 0.6 }, { scale: 1 }], { duration: 700, delay: 200, easing: "ease-out" });
setTimeout(() => {
  if (fades()) card.animate([{}, away], { duration: 350, easing: "ease-in", fill: "forwards" });
  else card.remove();
}, LEAVE_AFTER);
