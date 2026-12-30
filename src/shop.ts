// The shop: games that can be downloaded into the library.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { landscape } from "./art";
import { $, button, el, iconEl, image } from "./dom";
import { language, locale, t, translate } from "./i18n";
import { CALM, fades, moves } from "./motion";
import { sound } from "./sounds";
import type { Text } from "./strings";

/** One text, or one for each language. */
type Texts = string | Record<string, string> | null;

/** What a game says in its info file. */
export interface Info {
  review: number | null;
  developer: string | null;
  released: string | null;
  description: string | null;
}

interface Item {
  id: string;
  title: string;
  category: string;
  description: Texts;
  coverUrl: string | null;
  version: string | null;
  size: number | null;
  published: string | null;
  build: string | null;
  problem: string | null;
}

interface Preview {
  icon: string | null;
  background: string | null;
  info: Info | null;
}

interface Progress {
  id: string;
  unpacking: boolean;
  done: number;
  total: number | null;
}

/** What the shop needs to know about a game in the library. */
export interface Owned {
  shopId: string | null;
  shopBuild: string | null;
  running: boolean;
  missing: boolean;
}

export interface Host<G extends Owned> {
  games: () => G[];
  play: (game: G) => void;
  refresh: () => Promise<void>;
  toast: (message: string, isError?: boolean) => void;
}

const SECTIONS: Record<string, Text> = { melii: "Godot Games – Melii", other: "Other" };

export const inLanguage = (texts: Texts) => (typeof texts === "string" ? texts : (texts?.[language()] ?? texts?.en ?? ""));

/** Five stars, as many of them yellow as the review gives, also halves. */
export function starsEl(review: number | null | undefined) {
  if (review === null || review === undefined) return null;
  const half = Math.round(review * 2) / 2;
  const row = (className: string) => el("span", { className }, ...Array.from({ length: 5 }, () => iconEl("star")));
  const filled = row("filled");
  filled.style.width = `${half * 20}%`;
  const label = t("{0} of 5 stars", review.toLocaleString(locale()));
  const node = el("span", { className: "stars", title: label }, row("unfilled"), filled);
  node.setAttribute("role", "img");
  node.setAttribute("aria-label", label);
  return node;
}

/** Dates like "30 December 2026" in the launcher's language. Anything unclear stays as written. */
export function releaseDate(text: string) {
  const clear = /[a-z]{3}/i.test(text) || /^\d{4}-\d\d-\d\d$/.test(text);
  const date = new Date(/^\d{4}-/.test(text) ? `${text}T00:00` : text);
  return clear && !isNaN(date.getTime()) ? date.toLocaleDateString(locale(), { dateStyle: "long" }) : text;
}

export function createShop<G extends Owned>(host: Host<G>) {
  let items: Item[] | null = null;
  let loading = false;
  /** The game whose page is open. */
  let opened: string | null = null;
  let gridScroll = 0;
  const previews = new Map<string, Preview>();
  /** Downloads that are going on. Each has its own object, so a cancelled one can't touch the next. */
  const installs = new Map<string, Progress>();

  const sectionOf = (item: Item) => (item.category in SECTIONS ? item.category : "other");
  const owned = (item: Item) => host.games().find((game) => game.shopId === item.id && !game.missing);
  const isOld = (item: Item, game: G) => !!item.build && game.shopBuild !== item.build;
  const picture = (path: string | null | undefined) => path && convertFileSrc(path);

  async function install(item: Item) {
    if (installs.has(item.id)) return;
    const mine: Progress = { id: item.id, unpacking: false, done: 0, total: item.size };
    installs.set(item.id, mine);
    render();
    const current = () => installs.get(item.id) === mine;
    try {
      const { updated } = await invoke<{ updated: boolean }>("install_game", { id: item.id });
      if (current()) installs.delete(item.id);
      await host.refresh();
      host.toast(t(updated ? "Updated {0}" : "Added {0}", item.title));
      void load(true);
    } catch (error) {
      // Whoever cancelled it doesn't need to be told.
      if (current()) {
        installs.delete(item.id);
        host.toast(`${item.title}: ${translate(String(error))}`, true);
      }
    }
    render();
  }

  function cancel(item: Item) {
    installs.delete(item.id);
    void invoke("cancel_install", { id: item.id });
    render();
  }

  /** The buttons on a game's page: they depend on whether it's here, on its way, or neither. */
  function actions(item: Item) {
    if (installs.has(item.id)) {
      const bar = el("div", { className: "offer-progress" }, el("span", {}), el("progress", { max: 1 }));
      return [bar, button(t("Cancel"), "soft", () => cancel(item))];
    }
    const game = owned(item);
    if (!game) {
      const get = button(t("Download"), "play", () => void install(item), "import");
      get.disabled = !item.build;
      return [get];
    }
    const play = button(t(game.running ? "Running" : "Play"), "play", () => host.play(game), "play");
    play.disabled = game.running;
    return isOld(item, game) ? [play, button(t("Update"), "soft", () => void install(item), "import")] : [play];
  }

  /** Moves the bars without drawing everything again. */
  function showProgress() {
    for (const node of $("offers").querySelectorAll<HTMLElement>("[data-id]")) {
      const progress = installs.get(node.dataset.id!);
      const bar = node.querySelector("progress");
      if (!progress || !bar) continue;
      const part = progress.total ? Math.min(progress.done / progress.total, 1) : 0;
      if (progress.unpacking || !progress.total) bar.removeAttribute("value");
      else bar.value = part;
      const label = node.querySelector(".offer-progress span");
      if (label) label.textContent = progress.unpacking ? t("Unpacking") : t("Downloading {0}%", Math.floor(part * 100));
      const stop = node.querySelector<HTMLButtonElement>(".offer-progress + button");
      if (stop) stop.disabled = progress.unpacking;
    }
  }

  function card(item: Item) {
    const preview = previews.get(item.id);
    const game = owned(item);
    const ribbon = game && t(isOld(item, game) ? "Update" : "Installed");
    const art = picture(preview?.icon) ?? item.coverUrl ?? picture(preview?.background) ?? (preview && landscape(item.id, 480, 480));
    const node = el(
      "button",
      { className: "offer", title: item.title, onclick: () => open(item) },
      el(
        "span",
        { className: "offer-art" },
        art && image(art, ""),
        ribbon && el("span", { className: "ribbon" }, ribbon),
        installs.has(item.id) && el("progress", { max: 1 }),
      ),
      el("span", { className: "offer-name" }, item.title),
      starsEl(preview?.info?.review),
    );
    node.dataset.id = item.id;
    return node;
  }

  function grid(list: Item[]) {
    const retry = list.some((item) => item.problem) && !loading && button(t("Try again"), "dark", () => void load(true), "reset");
    const sections = Object.entries(SECTIONS).map(([id, name]) => {
      const mine = list.filter((item) => sectionOf(item) === id);
      const bar = el("div", { className: "section-bar" }, el("h2", { className: "title" }, t(name)));
      const content = mine.length
        ? el("div", { className: "offer-list" }, ...mine.map(card))
        : el("p", { className: "offer-none" }, t("Nothing here yet."));
      return el("section", {}, bar, content);
    });
    return [...sections, ...(retry ? [retry] : [])];
  }

  /** A game's own page: the large picture, what it's about, and facts on the right. */
  function details(item: Item) {
    const preview = previews.get(item.id);
    const info = preview?.info;
    const art = picture(preview?.background) ?? item.coverUrl ?? picture(preview?.icon) ?? landscape(item.id, 1280, 720);
    const about = info?.description || inLanguage(item.description);
    const size = item.size && `${Math.max(1, Math.round(item.size / 1e6)).toLocaleString(locale())} MB`;
    const released = info?.released ?? item.published?.slice(0, 10);
    const fact = (label: Text, value: string | null | undefined | 0) =>
      value && el("div", { className: "stat" }, el("span", {}, t(label)), el("strong", {}, value));
    const back = el("button", { className: "round", title: t("Back to the shop"), onclick: close }, iconEl("left"));
    back.setAttribute("aria-label", back.title);
    const node = el(
      "article",
      { className: "offer-page" },
      el("div", { className: "offer-head" }, back, el("h2", { className: "title" }, item.title)),
      el(
        "div",
        { className: "offer-main" },
        el("div", { className: "offer-picture" }, image(art, "")),
        el("div", { className: "offer-actions" }, ...actions(item), starsEl(info?.review)),
        about && el("p", { className: "offer-about" }, about),
        item.problem && el("p", { className: "offer-none" }, translate(item.problem)),
        fact("Download size", size),
      ),
      el(
        "aside",
        { className: "card" },
        fact("Developer", info?.developer),
        fact("Release date", released && releaseDate(released)),
        fact("Version", item.version),
      ),
    );
    if (!node.querySelector("aside")!.childElementCount) node.querySelector("aside")!.remove();
    node.dataset.id = item.id;
    return node;
  }

  function render() {
    const host = $("offers");
    const item = items?.find((item) => item.id === opened);
    if (opened && items && !item) opened = null;
    $("shop").classList.toggle("in-page", !!item);
    if (!items) {
      const text = loading ? t("Loading the shop") : t("The shop can't be reached. Check your internet connection.");
      return host.replaceChildren(el("div", { className: "none" }, el("p", {}, text)));
    }
    // The same button keeps the focus.
    const focused = host.contains(document.activeElement) && [...host.querySelectorAll("button")].indexOf(document.activeElement as HTMLButtonElement);
    const scroll = host.scrollTop;
    host.replaceChildren(...(item ? [details(item)] : grid(items)));
    host.scrollTop = scroll;
    showProgress();
    if (typeof focused === "number") host.querySelectorAll("button")[focused]?.focus({ preventScroll: true });
  }

  function enter(from: string) {
    if (fades()) $("offers").animate([{ opacity: 0, translate: moves() ? from : "0 0" }, {}], { duration: 420, easing: CALM });
  }

  function open(item: Item) {
    sound("select");
    gridScroll = $("offers").scrollTop;
    opened = item.id;
    render();
    $("offers").scrollTop = 0;
    const page = $("offers");
    (page.querySelector<HTMLElement>(".offer-actions button:enabled") ?? page.querySelector<HTMLElement>(".round"))?.focus({ preventScroll: true });
    enter("0 26px");
  }

  /** Back to all games. Returns whether a game's page was open. */
  function close() {
    if (!opened) return false;
    const id = opened;
    sound("back");
    opened = null;
    render();
    $("offers").scrollTop = gridScroll;
    $("offers").querySelector<HTMLElement>(`[data-id="${id}"]`)?.focus({ preventScroll: true });
    enter("0 -26px");
    return true;
  }

  async function load(again = false) {
    if (loading) return;
    loading = true;
    if (!items) render();
    try {
      items = await invoke<Item[]>("get_shop", { again });
    } catch (error) {
      host.toast(translate(String(error)), true);
    }
    loading = false;
    render();
    // Pictures and reviews come out of each game's .zip, so they follow a moment later.
    await Promise.all(
      (items ?? []).map(async ({ id }) => {
        const preview = await invoke<Preview>("get_preview", { id }).catch(() => ({ icon: null, background: null, info: null }));
        if (JSON.stringify(preview) === JSON.stringify(previews.get(id))) return;
        previews.set(id, preview);
        render();
      }),
    );
  }

  void listen<Progress>("shop-progress", ({ payload }) => {
    const mine = installs.get(payload.id);
    if (!mine) return;
    Object.assign(mine, payload);
    showProgress();
  });

  return { load, render, close };
}
