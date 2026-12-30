import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { landscape } from "./art";
import { $, button, el, icon, iconEl, image, type Child } from "./dom";
import { dropdown } from "./dropdown";
import { FONTS, setFont } from "./fonts";
import { language, LANGUAGES, locale, setLanguage, t, translate } from "./i18n";
import { startIntro, type Step } from "./intro";
import { CALM, fades, glide, moves, openCurtain, unfold } from "./motion";
import { applyPrefs, COLORS, PERFORMANCE, prefs, savePrefs, type Color, type Performance } from "./prefs";
import { createShop, inLanguage, releaseDate, starsEl, type Info } from "./shop";
import { ding, sound, START_SOUNDS, startSound } from "./sounds";
import type { Text } from "./strings";
import { paintWall, WALLS } from "./walls";

interface Game {
  id: string;
  name: string;
  kind: "exe" | "project" | "pck" | "unity" | "unreal" | "steam";
  path: string;
  args: string;
  icon: string | null;
  cover: string | null;
  background: string | null;
  gameBackground: string | null;
  gameCover: string | null;
  font: string | null;
  description: string | null;
  about: string | null;
  favorite: boolean;
  folder: string | null;
  section: string | null;
  lastPlayed: number | null;
  playSeconds: number;
  running: boolean;
  missing: boolean;
  playable: boolean;
  shareable: boolean;
  /** Brings its own achievements, which can be reset. */
  achievements: boolean;
  added: number;
  source: string | null;
  files: string[];
  /** Which game of the shop this is, and which build of it. */
  shopId: string | null;
  shopBuild: string | null;
  /** The shop's description, for each language. */
  shopText: Record<string, string> | string | null;
  /** What the game's own info file says. */
  info: Info | null;
}

interface Group {
  id: string;
  name: string;
  kind: "folder" | "section";
  /** The section a folder is in. */
  section: string | null;
}

interface Library {
  games: Game[];
  godotPath: string | null;
  avatar: string | null;
  libraryBackground: string | null;
  startSound: string | null;
  logo: string | null;
  groups: Group[];
  autostart: boolean;
  importable: number;
  name: string | null;
  language: string | null;
  /** Whether the questions of the first start were answered. */
  introduced: boolean;
}

interface AddResult {
  added: string[];
  /** Games that a .zip brought a new version of. */
  updated: string[];
  skipped: { path: string; reason: string }[];
}

interface Achievement {
  name: string;
  description: string;
  icon: string | null;
  unlocked: number | null;
  /** Still a secret. */
  hidden: boolean;
}

interface SteamGame {
  appId: number;
  name: string;
  cover: string | null;
  added: boolean;
}

type Page = "home" | "library" | "shop" | "settings";

/** Games that can be opened in their engine's editor. */
const PROJECTS: Partial<Record<Game["kind"], string>> = { project: "Godot", unity: "Unity", unreal: "Unreal" };
const GAMES = (...more: string[]) => [{ name: t("Games"), extensions: ["exe", ...more, "godot", "uproject", "pck"] }];
const IMAGES = () => [{ name: t("Images"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp"] }];
const SOUNDS = () => [{ name: t("Sounds"), extensions: ["mp3", "wav", "ogg", "flac", "m4a"] }];

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
const fileName = (path: string) => path.split(/[\\/]/).pop()!;

/** Text in a title font: the game's own if it has one. */
function title<K extends "h1" | "span">(tag: K, className: string, game: Game) {
  const node = el(tag, { className: `title ${className}`, title: game.name } as Partial<HTMLElementTagNameMap[K]>, game.name);
  setFont(node, game.font);
  return node;
}

let library: Library = {
  games: [],
  godotPath: null,
  avatar: null,
  libraryBackground: null,
  startSound: null,
  logo: null,
  groups: [],
  autostart: false,
  importable: 0,
  name: null,
  language: null,
  introduced: true,
};
let loaded = "";
let selectedId = localStorage.getItem("selected");
let shownArt = "";
let favoritesOnly = false;
let launching = false;
let entering = 0;
let achievements: { id: string; list: Achievement[]; error: string } = { id: "", list: [], error: "" };
let allAchievements = false;
/** Games picked with Shift in the library. */
const picked = new Set<string>();
let openedFolder: string | null = null;
let order = localStorage.getItem("sort") ?? "recent";

const selected = () => library.games.find((g) => g.id === selectedId);
const page = () => document.body.dataset.page as Page;

const file = (path: string | null) => path && convertFileSrc(path);
const backgroundOf = (g: Game) =>
  file(g.background ?? g.gameBackground ?? g.cover ?? g.gameCover) ?? landscape(g.path, 1600, 900);
const coverOf = (g: Game) => file(g.cover ?? g.gameCover ?? g.background ?? g.gameBackground) ?? landscape(g.path, 300, 400);
const hasOwnImage = (g: Game) => !!(g.cover ?? g.gameCover ?? g.background ?? g.gameBackground);

function toast(message: string, isError = false) {
  const node = el("div", { className: isError ? "toast error" : "toast" }, message);
  $("toasts").append(node);
  setTimeout(
    async () => {
      if (fades()) await node.animate([{}, { opacity: 0, translate: moves() ? "0 12px" : "0 0" }], 220).finished;
      node.remove();
    },
    isError ? 7000 : 3500,
  );
}

/** Runs a backend command, shows any error, then refreshes the screen. */
async function run<T = null>(command: string, args?: Record<string, unknown>): Promise<T | undefined> {
  try {
    const result = await invoke<T>(command, args);
    await refresh();
    return result;
  } catch (error) {
    toast(translate(String(error)), true);
    await refresh();
  }
}

async function refresh() {
  const next = await invoke<Library>("get_library");
  const text = JSON.stringify(next);
  if (text === loaded) return;
  loaded = text;
  library = next;
  if (setLanguage(library.language)) renderChoices();
  if (!selected()) selectedId = homeGames()[0]?.id ?? null;
  render();
}

/** What games and folders are sorted by. */
type Sortable = Pick<Game, "name" | "lastPlayed" | "playSeconds">;
const byName = (a: Sortable, b: Sortable) => a.name.localeCompare(b.name, locale());
const byRecent = (a: Sortable, b: Sortable) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0) || byName(a, b);
const byTime = (a: Sortable, b: Sortable) => b.playSeconds - a.playSeconds || byName(a, b);

const ORDERS: Record<string, { label: Text; sort: (a: Sortable, b: Sortable) => number }> = {
  recent: { label: "Recently played", sort: byRecent },
  time: { label: "Most played", sort: byTime },
  name: { label: "Name", sort: byName },
  sections: { label: "Sections", sort: byName },
};
if (!(order in ORDERS)) order = "recent";

const groupsOf = (kind: Group["kind"]) => library.groups.filter((g) => g.kind === kind);
const gamesIn = (folder: Group) => library.games.filter((g) => g.folder === folder.id).sort(byName);

/** A folder counts as played when its games were. */
function sortableFolder(folder: Group): Sortable {
  const games = gamesIn(folder);
  return {
    name: folder.name,
    lastPlayed: Math.max(0, ...games.map((g) => g.lastPlayed ?? 0)),
    playSeconds: games.reduce((sum, g) => sum + g.playSeconds, 0),
  };
}

const mostPlayed = () => [...library.games].sort(byTime).find((g) => g.playSeconds > 0);
const mostRecent = () => [...library.games].sort(byRecent).find((g) => g.lastPlayed);

/** Home shows the most played game first, then whatever was played last. */
function homeGames() {
  const top = mostPlayed();
  return [...library.games].sort((a, b) => Number(b === top) - Number(a === top) || byRecent(a, b));
}

function tagOf(game: Game) {
  if (game.running) return t("Running");
  if (game.missing) return t("Missing");
  if (game === mostPlayed()) return t("Most Played");
  if (game === mostRecent()) return t("Most Recent");
  return game.lastPlayed ? "" : t("New");
}

const tagEl = (game: Game) => {
  const tag = tagOf(game);
  return tag && el("span", { className: "tag" }, tag);
};

function playTime(seconds: number) {
  if (!seconds) return t("0 min");
  if (seconds < 60) return t("Under 1 min");
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return t("{0} min", minutes);
  return t("{0} hours", (minutes / 60).toLocaleString(language(), { minimumFractionDigits: 1, maximumFractionDigits: 1 }));
}

function lastPlayed(timestamp: number | null) {
  if (!timestamp) return t("Never");
  const day = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  const days = Math.round((day(Date.now()) - day(timestamp * 1000)) / 86400000);
  if (days > 13) return new Date(timestamp * 1000).toLocaleDateString(locale());
  const text = new Intl.RelativeTimeFormat(language(), { numeric: "auto" }).format(-days, "day");
  return text[0].toUpperCase() + text.slice(1);
}

function select(id: string) {
  if (id === selectedId) return;
  selectedId = id;
  localStorage.setItem("selected", id);
  allAchievements = false;
  showDetails(false);
  render();
}

/** Switches between the game's first screen and the details below it. */
function showDetails(open: boolean) {
  // At the start neither is set yet, and the page would show both on top of each other.
  const view = open ? "details" : "main";
  if (document.body.dataset.view === view) return;
  document.body.dataset.view = view;
  $("details").inert = !open;
  $("details").scrollTop = 0;
  $("hero").inert = open;
  renderMore();
}

function renderMore() {
  const open = document.body.dataset.view === "details";
  $("more").replaceChildren(iconEl(open ? "up" : "down"), t(open ? "Back" : "Details"));
}

/** The game before (-1) or after (1) the selected one, in the order of the home list. */
function neighbour(step: number) {
  const games = homeGames();
  const index = games.findIndex((g) => g.id === selectedId);
  return index < 0 ? undefined : games[index + step];
}

function step(direction: number) {
  const next = neighbour(direction);
  if (!next || launching) return;
  sound("move");
  select(next.id);
  slideHero(`${direction * 50}px 0`);
}

function slideHero(from: string) {
  if (!fades()) return;
  $("hero").animate([{ opacity: 0, translate: moves() ? from : "0 0" }, {}], { duration: 420, easing: CALM });
}

function show(next: Page) {
  if (next === page()) return;
  sound(next === "library" ? "back" : "select");
  document.body.dataset.page = next;
  showDetails(false);
  picked.clear();
  renderPicker();
  document.body.classList.add("entering");
  clearTimeout(entering);
  entering = setTimeout(() => document.body.classList.remove("entering"), 1000);
  renderNav();
  void loadAchievements();
  if (next === "library") $("grid").querySelector<HTMLElement>('[aria-current="true"]')?.focus();
  else (document.activeElement as HTMLElement | null)?.blur();
}

function render() {
  if (!library.games.length && page() === "home") document.body.dataset.page = "library";
  document.body.classList.toggle("busy", library.games.some((g) => g.running));
  for (const id of picked) if (!library.games.some((g) => g.id === id)) picked.delete(id);
  renderNav();
  renderStats();
  renderHero();
  renderDetails();
  renderList();
  renderGrid();
  renderFolder();
  renderSettings();
  shop.render();
  void renderBackdrop();
}

const shop = createShop<Game>({
  games: () => library.games,
  play: (game) => void play(game),
  refresh,
  toast,
});

function renderNav() {
  for (const id of ["home", "library", "shop", "settings"]) $(id).inert = page() !== id;
  $("nav-library").setAttribute("aria-pressed", String(page() === "library"));
  $("nav-shop").setAttribute("aria-pressed", String(page() === "shop"));
  $("profile").setAttribute("aria-pressed", String(page() === "settings"));
  $<HTMLButtonElement>("nav-delete").disabled = !selected() || page() === "shop";
  const game = selected();
  $("nav-delete").title = game ? t("Delete {0}", game.name) : t("Delete this game");
}

function renderStats() {
  const game = selected();
  $("stats").hidden = !game;
  if (!game) return;
  const stat = (label: string, value: string) =>
    el("div", { className: "stat" }, el("span", {}, label), el("strong", {}, value));
  $("stats").replaceChildren(
    stat(t("Played"), playTime(game.playSeconds)),
    stat(t("Last played"), game.running ? t("Playing now") : lastPlayed(game.lastPlayed)),
  );
}

function renderHero() {
  const game = selected();
  const star = $("star");
  $("previous").hidden = !neighbour(-1);
  $("next").hidden = !neighbour(1);
  if (!game) return;

  star.classList.toggle("on", game.favorite);
  star.title = t(game.favorite ? "Remove from favorites" : "Add to favorites");
  star.setAttribute("aria-label", star.title);
  star.setAttribute("aria-pressed", String(game.favorite));

  const main = mainAction(game);
  const customize = button(t("Customize"), "text", () => customizeGame(game), "edit");

  $("hero").replaceChildren(
    el("div", { className: "tag-row" }, tagEl(game), game.source && el("span", { className: "tag" }, game.source)),
    title("h1", "", game),
    el("p", { className: "about" }, game.missing ? t("This game was moved or deleted: {0}", game.path) : game.about || inLanguage(game.shopText)),
    el(
      "div",
      { className: "actions" },
      main,
      starsEl(game.info?.review),
      customize,
    ),
  );
}

/** What kind of game it is and where it came from. */
function sourceOf(game: Game) {
  if (game.kind === "steam") return "Steam";
  const engine = PROJECTS[game.kind];
  if (engine) return t("{0} project", engine);
  if (game.kind === "pck") return "Godot .pck";
  return game.source ? `${game.source} .exe` : ".exe";
}

const dateOf = (timestamp: number) => new Date(timestamp * 1000).toLocaleDateString(locale());
const dateAndTime = (timestamp: number) => new Date(timestamp * 1000).toLocaleString(locale(), { dateStyle: "medium", timeStyle: "short" });

/** Below the first screen: facts about the game, and its achievements if it has any. */
function renderDetails() {
  const game = selected();
  if (!game) return $("details").replaceChildren();
  const fact = (label: string, value: string) => el("div", { className: "stat" }, el("span", {}, label), el("strong", {}, value));
  $("details").replaceChildren(
    el(
      "div",
      { className: "card" },
      el("h2", {}, t("About this game")),
      el(
        "div",
        { className: "facts" },
        fact(t("Source"), sourceOf(game)),
        fact(t("Played"), playTime(game.playSeconds)),
        fact(t("Last played"), lastPlayed(game.lastPlayed)),
        fact(t("Added"), dateOf(game.added)),
        game.info?.developer && fact(t("Developer"), game.info.developer),
        game.info?.released && fact(t("Release date"), releaseDate(game.info.released)),
      ),
      el(
        "div",
        { className: "location" },
        el("div", { className: "stat" }, el("span", {}, t("File location")), el("p", { className: "path" }, game.path)),
        !game.missing && button(t("View"), "soft", () => run("show_in_folder", { id: game.id }), "folder"),
      ),
    ),
    el("div", { id: "achievements", className: "card", hidden: true }),
  );
  renderAchievements();
  void loadAchievements();
}

async function loadAchievements() {
  const game = selected();
  if (!game || (game.kind !== "steam" && !game.achievements) || page() !== "home") return;
  let error = "";
  const list = await invoke<Achievement[]>("achievements", { id: game.id, language: language() }).catch((reason) => {
    // Helps whoever is making the game to find a mistake in its files.
    error = translate(String(reason));
    return [];
  });
  const next = { id: game.id, list, error };
  if (game.id !== selectedId || JSON.stringify(next) === JSON.stringify(achievements)) return;
  achievements = next;
  renderAchievements();
}

function renderAchievements() {
  const { id, list, error } = achievements;
  const card = $("achievements");
  if (!card) return;
  const game = selected();
  card.hidden = !game || id !== game.id || (!list.length && !error);
  if (!game || card.hidden) return;
  const unlocked = list.filter((a) => a.unlocked !== null).length;
  const shown = allAchievements ? list : list.slice(0, 8);
  const reset = game.achievements && button(t("Reset achievements"), "soft", () => confirmReset(game), "reset");
  if (reset) reset.disabled = !unlocked && !error;
  card.replaceChildren(el("div", { className: "card-head" }, el("h2", {}, t("Achievements")), reset));
  if (error) return card.append(el("p", { className: "path" }, error));
  card.append(
    el("div", { className: "progress-row" }, el("progress", { max: list.length, value: unlocked }), t("{0} of {1}", unlocked, list.length)),
    el("div", { className: "achievements" }, ...shown.map(achievementEl)),
  );
  if (list.length > 8) {
    card.append(button(allAchievements ? t("Show fewer") : t("Show all {0}", list.length), "soft", toggleAchievements));
  }
}

/** Opens or closes the full list: it changes height while the extra achievements fade. */
async function toggleAchievements() {
  const game = selectedId;
  const grid = () => $("achievements").querySelector<HTMLElement>(".achievements")!;
  const extra = () => [...grid().children].slice(8);
  const from = grid().offsetHeight;
  const open = !allAchievements;
  sound("move");
  if (!open && fades()) {
    await Promise.all(extra().map((node) => node.animate([{}, { opacity: 0 }], { duration: 200, fill: "both" }).finished));
    if (selectedId !== game) return;
  }
  allAchievements = open;
  renderAchievements();
  if (!fades()) return;
  if (moves()) {
    const to = grid().offsetHeight;
    grid().animate([{ height: `${from}px`, overflow: "clip" }, { height: `${to}px`, overflow: "clip" }], { duration: 480, easing: CALM });
  }
  extra().forEach((node, index) =>
    node.animate([{ opacity: 0, translate: moves() ? "0 14px" : "0 0" }, {}], {
      duration: 420,
      delay: 60 + Math.min(index, 20) * 28,
      easing: CALM,
      fill: "backwards",
    }),
  );
}

function achievementEl({ name, description, icon, unlocked, hidden }: Achievement) {
  const picture = icon ? image(icon.startsWith("https:") ? icon : convertFileSrc(icon), "") : iconEl("trophy");
  // Steam's icons come from its website, so offline a trophy takes their place.
  if (icon) picture.onerror = () => picture.replaceWith(iconEl("trophy"));
  return el(
    "div",
    { className: unlocked === null ? "achievement locked" : "achievement" },
    picture,
    el(
      "div",
      {},
      el("strong", {}, name || t("Hidden achievement")),
      el("span", {}, hidden ? t("Hidden until you unlock it") : description),
      el("span", { className: "when" }, unlocked === null ? t("Locked") : unlocked ? t("Unlocked {0}", dateAndTime(unlocked)) : t("Unlocked")),
    ),
  );
}

function confirmReset(game: Game) {
  if (library.games.find((g) => g.id === game.id)?.running) return toast(t("Close the game before resetting its achievements."), true);
  showDialog(
    t("Reset the achievements of {0}?", game.name),
    el("p", {}, t("All of them will be locked again.")),
    el(
      "div",
      { className: "dialog-actions" },
      button(t("Cancel"), "soft", closeDialog),
      button(t("Reset achievements"), "danger", async () => {
        closeDialog();
        try {
          await invoke("reset_achievements", { id: game.id });
          toast(t("The achievements are locked again"));
        } catch (error) {
          toast(translate(String(error)), true);
        }
        void loadAchievements();
      }),
    ),
  );
}

/** The big button: what it does depends on the state the game is in. */
function mainAction(game: Game) {
  if (game.missing) return button(t("Find game"), "play", () => relocate(game), "search");
  if (game.running && game.kind === "steam") {
    const running = button(t("Running"), "play", () => {});
    running.disabled = true;
    return running;
  }
  if (game.running) return button(t("Close game"), "play", () => confirmStop(game), "stop");
  if (!game.playable) return button(t("Open in {0}", PROJECTS[game.kind]!), "play", () => openEditor(game), "code");
  return button(t("Play"), "play", () => play(game), "play");
}

const openEditor = (game: Game) => run("open_editor", { id: game.id });

/** Replaces a list's cards while keeping the scroll position and keyboard focus. */
function replaceCards(list: HTMLElement, cards: HTMLElement[]) {
  const isGrid = list.id === "grid";
  const focusedId = isGrid && (document.activeElement as HTMLElement | null)?.dataset.id;
  const focused = list.contains(document.activeElement);
  const scroll = list.scrollTop;
  list.replaceChildren(...cards);
  list.scrollTop = scroll;
  const current = list.querySelector<HTMLElement>('[aria-current="true"]');
  // The library stays where it was scrolled to.
  if (!isGrid) current?.scrollIntoView({ block: "nearest" });
  const target = focusedId ? list.querySelector<HTMLElement>(`[data-id="${focusedId}"]`) : current;
  if (focused) target?.focus({ preventScroll: true });
}

function gameCard(game: Game, className: string, onclick: (event: MouseEvent) => void, ...content: Child[]) {
  const card = el("button", { className, title: game.name, onclick }, ...content);
  card.ondblclick = (event) => {
    if (!event.shiftKey && !picked.size) void play(game);
  };
  card.oncontextmenu = (event) => {
    event.preventDefault();
    showMenu(game, card, event);
  };
  card.dataset.id = game.id;
  card.setAttribute("aria-current", String(game.id === selectedId));
  return card;
}

function renderList() {
  replaceCards(
    $("list"),
    homeGames().map((game) =>
      gameCard(
        game,
        "item",
        () => {
          if (game.id === selectedId) return;
          sound("move");
          select(game.id);
          slideHero("0 22px");
        },
        image(coverOf(game), "thumb"),
        el("span", { className: "item-text" }, tagEl(game), el("span", { className: "name" }, game.name)),
      ),
    ),
  );
}

function tileArt(game: Game) {
  const art = image(coverOf(game), "art");
  // A game's own square picture often has its name in it, right up to the edge.
  if (!game.cover && game.gameCover) {
    art.onload = () => art.classList.toggle("square", Math.abs(art.naturalWidth / art.naturalHeight - 1) < 0.1);
  }
  return art;
}

function tile(game: Game) {
  const card = gameCard(
    game,
    picked.has(game.id) ? "tile picked" : "tile",
    (event) => {
      if (event.shiftKey || picked.size) return togglePicked(game.id);
      void closeFolder(true);
      select(game.id);
      show("home");
    },
    tileArt(game),
    !hasOwnImage(game) && game.icon && image(convertFileSrc(game.icon), "badge"),
    el("span", { className: "tile-text" }, tagEl(game), title("span", "name", game)),
    game.favorite && iconEl("star"),
    picked.has(game.id) && el("span", { className: "mark" }, iconEl("check")),
  );
  makeDraggable(card, game.id);
  return card;
}

function folderArt(folder: Group) {
  const covers = gamesIn(folder).slice(0, 4);
  return el("span", { className: "folder-art" }, ...covers.map((game) => image(coverOf(game), "")));
}

function folderTile(folder: Group) {
  const card = el(
    "button",
    {
      className: openedFolder === folder.id ? "tile folder open" : "tile folder",
      title: folder.name,
      onclick: () => openFolder(folder.id),
    },
    folderArt(folder),
    el("span", { className: "tile-text" }, el("span", { className: "title name" }, folder.name)),
  );
  card.oncontextmenu = (event) => {
    event.preventDefault();
    openMenu(
      [
        menuItem(t("Open"), "folder", () => openFolder(folder.id)),
        menuItem(t("Rename or change games"), "edit", () => editGroup("folder", folder)),
        groupsOf("section").length > 0 && menuItem(t("Move to"), "section", () => showMoveMenu([folder.id], event)),
        menuItem(t("Remove folder"), "trash", () => run("remove_group", { id: folder.id }), "risky"),
      ],
      card,
      event,
    );
  };
  card.dataset.id = folder.id;
  makeDraggable(card, folder.id);
  return card;
}

const tiles = (games: Game[], folders: Group[] = []) =>
  el(
    "div",
    { className: "tiles" },
    ...[
      ...games.map((game) => ({ by: game as Sortable, card: () => tile(game) })),
      ...folders.map((folder) => ({ by: sortableFolder(folder), card: () => folderTile(folder) })),
    ]
      .sort((a, b) => ORDERS[order].sort(a.by, b.by))
      .map(({ card }) => card()),
  );

/** Everything in the library: flat while searching, otherwise with folders and maybe sections. */
function gridContent(): HTMLElement[] {
  const query = $<HTMLInputElement>("search").value.trim().toLowerCase();
  if (query || favoritesOnly) {
    const games = library.games.filter((g) => g.name.toLowerCase().includes(query) && (!favoritesOnly || g.favorite));
    const message = t(favoritesOnly && !query ? "No favorites here yet." : "No games match your search.");
    return games.length ? [tiles(games)] : [el("div", { className: "none" }, el("p", {}, message))];
  }
  const loose = library.games.filter((g) => !g.folder);
  const folders = groupsOf("folder");
  const sections = groupsOf("section");
  if (!loose.length && !library.groups.length) {
    const message = t("Drop an .exe, a .zip or a Godot, Unity or Unreal project anywhere in this window.");
    return [el("div", { className: "none" }, el("p", {}, message), button(t("Add games"), "play", showImport, "import"))];
  }
  if (order !== "sections") return [tiles(loose, folders)];
  if (!sections.length) {
    const hint = el("div", { className: "none" }, t("Sections put your games in groups with a name above them."));
    hint.append(button(t("New section"), "dark", () => editGroup("section"), "plus"));
    return [hint, tiles(loose, folders)];
  }
  const content = sections.map((section) => {
    const mine = (item: { section: string | null }) => item.section === section.id;
    return sectionEl(section, loose.filter(mine), folders.filter(mine));
  });
  const rest = [loose.filter((g) => !g.section), folders.filter((f) => !f.section)] as const;
  if (rest[0].length + rest[1].length) content.push(sectionEl(null, ...rest));
  return content;
}

function sectionEl(section: Group | null, games: Game[], folders: Group[]) {
  const name = section?.name ?? t("Other games");
  const bar = el("div", { className: "section-bar" }, el("h2", { className: "title" }, name));
  if (section) {
    const more = el("button", { className: "round", title: t("Change {0}", name) }, iconEl("edit"));
    more.setAttribute("aria-label", more.title);
    const sections = groupsOf("section");
    const move = (up: boolean) => run("move_section", { id: section.id, up });
    const showOptions = (event: MouseEvent) => {
      event.preventDefault();
      openMenu(
        [
          menuItem(t("Rename or change games"), "edit", () => editGroup("section", section)),
          section !== sections[0] && menuItem(t("Move up"), "up", () => move(true)),
          section !== sections.at(-1) && menuItem(t("Move down"), "down", () => move(false)),
          menuItem(t("Remove section"), "trash", () => run("remove_group", { id: section.id }), "risky"),
        ],
        more,
        event,
      );
    };
    more.onclick = bar.oncontextmenu = showOptions;
    bar.append(more);
  }
  const node = el(
    "section",
    { className: "section" },
    bar,
    games.length + folders.length ? tiles(games, folders) : el("p", { className: "empty" }, t("Drag games here")),
  );
  node.dataset.section = section?.id ?? "";
  return node;
}

function renderGrid() {
  $("tab-all").setAttribute("aria-pressed", String(!favoritesOnly));
  $("tab-favorites").setAttribute("aria-pressed", String(favoritesOnly));
  glide($("grid"), () => replaceCards($("grid"), gridContent()));
  renderPicker();
}

function togglePicked(id: string) {
  sound("move");
  if (!picked.delete(id)) picked.add(id);
  renderGrid();
  renderFolder();
}

function clearPicked() {
  picked.clear();
  renderGrid();
  renderFolder();
}

/** The bar for everything that can be done with the picked games. */
function renderPicker() {
  const bar = $("picker");
  bar.classList.toggle("shown", picked.size > 0);
  bar.inert = !picked.size;
  document.body.classList.toggle("picking", picked.size > 0);
  if (!picked.size) return; // keeps its text while it slides away
  const ids = [...picked];
  const move = el("button", { type: "button", className: "soft" }, iconEl("folder"), t("Move to"));
  move.onclick = (event) => showMoveMenu(ids, event);
  bar.replaceChildren(
    el("strong", {}, t("{0} selected", ids.length)),
    move,
    button(t("Delete"), "danger", () => confirmDelete(library.games.filter((g) => picked.has(g.id))), "trash"),
    button(t("Cancel"), "soft", clearPicked),
  );
}

async function moveTo(ids: string[], target: Group | null) {
  picked.clear();
  if ((await run("place", { ids, target: target?.id ?? null })) === undefined) return;
  sound("select");
  renderGrid();
  if (target?.kind === "section" && order !== "sections") toast(t("Moved to {0}", target.name));
}

/** Lists every folder and section that games, or a folder, can go to. */
function showMoveMenu(ids: string[], event: MouseEvent) {
  const items = [...library.games, ...groupsOf("folder")].filter((item) => ids.includes(item.id));
  const hasFolder = items.some((item) => "kind" in item && item.kind === "folder");
  const inside = items.find((item) => "folder" in item && item.folder);
  const grouped = inside || items.some((item) => item.section);
  const to = (group: Group) => menuItem(group.name, group.kind, () => moveTo(ids, group));
  openMenu(
    [
      ...(hasFolder ? [] : groupsOf("folder").map(to)),
      ...groupsOf("section").map(to),
      !hasFolder && menuItem(t("New folder"), "plus", () => editGroup("folder", undefined, ids)),
      menuItem(t("New section"), "plus", () => editGroup("section", undefined, ids)),
      grouped && menuItem(t(inside ? "Take out of folder" : "Take out of section"), "close", () => moveTo(ids, null)),
    ],
    event.currentTarget as HTMLElement | null,
    event,
  );
}

/** Creates a folder or section, or changes its name and what's in it. */
function editGroup(kind: Group["kind"], group?: Group, start?: string[]) {
  const folders = kind === "section" ? groupsOf("folder") : [];
  const games = library.games.filter((g) => kind === "folder" || !g.folder).sort(byName);
  const isIn = (item: Game | Group) =>
    start ? start.includes(item.id) : !!group && (kind === "folder" ? (item as Game).folder : item.section) === group.id;
  const name = el("input", { value: group?.name ?? "", required: true, maxLength: 40, placeholder: t("Name") });
  const card = (item: Game | Group, art: HTMLElement) =>
    el("label", { title: item.name }, art, el("input", { type: "checkbox", value: item.id, checked: isIn(item) }), item.name);
  const covers = el(
    "div",
    { className: "covers" },
    ...folders.map((folder) => card(folder, folderArt(folder))),
    ...games.map((game) => card(game, image(coverOf(game), "art"))),
  );
  const form = el(
    "form",
    {
      onsubmit: async (event) => {
        event.preventDefault();
        const members = [...covers.querySelectorAll<HTMLInputElement>("input:checked")].map((box) => box.value);
        closeDialog();
        picked.clear();
        const id = await run<string>("save_group", { id: group?.id ?? null, name: name.value, kind, members });
        if (!id || group) return;
        await closeFolder(true);
        if (kind === "section") setOrder("sections");
        show("library");
        renderGrid();
        const made = kind === "folder" ? `[data-id="${id}"]` : `[data-section="${id}"]`;
        $("grid").querySelector(made)?.scrollIntoView({ block: "nearest", behavior: moves() ? "smooth" : "auto" });
      },
    },
    name,
    covers,
    el("div", { className: "dialog-actions" }, button(t("Cancel"), "soft", closeDialog), el("button", { className: "main" }, t("Save"))),
  );
  showDialog(group ? t("Change {0}", group.name) : t(kind === "folder" ? "New folder" : "New section"), form);
  name.focus();
}

/** Drag a card onto a folder, a section or another game to put them together. */
function makeDraggable(card: HTMLElement, id: string) {
  card.onpointerdown = (down) => {
    if (down.button || down.shiftKey) return;
    const isFolder = card.classList.contains("folder");
    const ids = picked.has(id) ? [...picked] : [id];
    let ghost: HTMLElement | undefined;
    let drop: { node: Element | null; act: () => void } | null = null;

    const find = (x: number, y: number): typeof drop => {
      const under = document.elementFromPoint(x, y);
      if (openedFolder) {
        if (under?.closest(".folder-panel, .folder-name, #picker")) return null;
        return { node: null, act: () => void moveTo(ids, null) };
      }
      const over = under?.closest<HTMLElement>("#grid .tile");
      const section = under?.closest<HTMLElement>(".section");
      const other = section && section !== card.closest(".section");
      if (over && !isFolder && !ids.includes(over.dataset.id!)) {
        const folder = library.groups.find((g) => g.id === over.dataset.id);
        if (folder) return { node: over, act: () => void moveTo(ids, folder) };
        if (!other) return { node: over, act: () => editGroup("folder", undefined, [over.dataset.id!, ...ids]) };
      }
      if (!other) return null;
      const target = library.groups.find((g) => g.id === section.dataset.section) ?? null;
      return { node: section, act: () => void moveTo(ids, target) };
    };
    const mark = (next: typeof drop) => {
      if (next?.node !== drop?.node) {
        drop?.node?.classList.remove("drop");
        next?.node?.classList.add("drop");
      }
      drop = next;
    };
    const move = (event: PointerEvent) => {
      const x = event.clientX - down.clientX;
      const y = event.clientY - down.clientY;
      if (!ghost) {
        if (Math.hypot(x, y) < 8) return;
        const box = card.getBoundingClientRect();
        ghost = card.cloneNode(true) as HTMLElement;
        ghost.classList.add("ghost");
        ghost.removeAttribute("aria-current");
        if (ids.length > 1) ghost.append(el("span", { className: "count" }, String(ids.length)));
        Object.assign(ghost.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
        (openedFolder ? $("folder") : document.body).append(ghost);
        document.body.classList.add("dragging");
        card.classList.add("lifted");
      }
      ghost.style.translate = `${x}px ${y}px`;
      const grid = $("grid").getBoundingClientRect();
      if (event.clientY > grid.bottom - 60) $("grid").scrollTop += 14;
      else if (event.clientY < grid.top + 40) $("grid").scrollTop -= 14;
      mark(find(event.clientX, event.clientY));
    };
    const end = (event: PointerEvent) => {
      for (const type of ["pointermove", "pointerup", "pointercancel"] as const) window.removeEventListener(type, type === "pointermove" ? move : end);
      if (!ghost) return;
      // Letting go of a dragged card is not a click on it.
      const swallow = (click: MouseEvent) => click.stopPropagation();
      window.addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => window.removeEventListener("click", swallow, true));
      const { act } = drop ?? {};
      mark(null);
      ghost.remove();
      card.classList.remove("lifted");
      document.body.classList.remove("dragging");
      if (event.type === "pointerup") act?.();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
  };
}

const folderCard = (id: string) => $("grid").querySelector(`[data-id="${id}"]`);

/** Opens a folder like on a phone: it grows out of its card. */
function openFolder(id: string) {
  const card = folderCard(id);
  openedFolder = id;
  const dialog = $<HTMLDialogElement>("folder");
  sound("select");
  renderFolder();
  // Only what's inside an open dialog can be used, so these come along.
  dialog.append($("menu"), $("picker"));
  dialog.showModal();
  dialog.querySelector<HTMLElement>(".tile")?.focus({ preventScroll: true });
  void unfold(dialog.querySelector(".folder-panel")!, card);
  card?.classList.add("open");
}

async function closeFolder(quick = false) {
  const dialog = $<HTMLDialogElement>("folder");
  if (!dialog.open || dialog.classList.contains("closing")) return;
  const card = openedFolder && folderCard(openedFolder);
  if (!quick) {
    sound("back");
    dialog.classList.add("closing");
    await unfold(dialog.querySelector(".folder-panel")!, card || null, true);
  }
  dialog.close();
  leaveFolder();
}

function leaveFolder() {
  openedFolder = null;
  document.body.append($("menu"));
  $("library").append($("picker"));
  $("folder").classList.remove("closing");
  $("grid").querySelector(".folder.open")?.classList.remove("open");
}

function renderFolder() {
  if (!openedFolder) return;
  const folder = library.groups.find((g) => g.id === openedFolder);
  if (!folder) return void closeFolder(true);
  const dialog = $("folder");
  const games = gamesIn(folder);
  const name = el("input", { value: folder.name, maxLength: 40, spellcheck: false });
  name.setAttribute("aria-label", t("Folder name"));
  name.onchange = () => {
    const members = gamesIn(folder).map((g) => g.id);
    if (name.value.trim()) void run("save_group", { id: folder.id, name: name.value, kind: "folder", members });
    else name.value = folder.name;
  };
  name.onkeydown = (event) => {
    if (event.key === "Enter") name.blur();
  };
  const close = el("button", { className: "round", title: t("Close folder"), onclick: () => closeFolder() }, iconEl("close"));
  close.setAttribute("aria-label", close.title);
  const add = el("button", { className: "tile add", title: t("Add games") }, iconEl("plus"), t("Add games"));
  add.onclick = () => editGroup("folder", folder);
  const scroll = dialog.querySelector(".folder-panel")?.scrollTop ?? 0;
  const focusedId = (dialog.contains(document.activeElement) && (document.activeElement as HTMLElement).dataset.id) || "";
  dialog.querySelectorAll(".folder-name, .folder-panel").forEach((node) => node.remove());
  const panel = el("div", { className: "folder-panel" }, el("div", { className: "tiles" }, ...games.map(tile), add));
  dialog.prepend(el("div", { className: "folder-name title" }, name, close), panel);
  panel.scrollTop = scroll;
  if (focusedId) dialog.querySelector<HTMLElement>(`[data-id="${focusedId}"]`)?.focus({ preventScroll: true });
}

function menuItem(label: string, iconName: string, action: () => void, className = "") {
  const node = button(label, className, () => ($("menu").hidePopover(), action()), iconName);
  node.setAttribute("role", "menuitem");
  return node;
}

/** Opens the menu at the pointer or, from the keyboard, on the card it belongs to. */
function openMenu(items: (HTMLElement | false | undefined | null)[], card: HTMLElement | null, event: MouseEvent) {
  const menu = $("menu");
  menu.replaceChildren(...items.filter((node) => !!node));
  sound("move");
  menu.showPopover();
  const box = card?.getBoundingClientRect();
  const fromKeyboard = event.detail === 0 && event.button !== 2;
  const x = fromKeyboard && box ? box.left + 20 : event.clientX;
  const y = fromKeyboard && box ? box.top + 20 : event.clientY;
  const left = Math.max(10, Math.min(x, innerWidth - menu.offsetWidth - 10));
  const top = Math.max(10, Math.min(y, innerHeight - menu.offsetHeight - 10));
  menu.style.left = `${left}px`;
  menu.style.top = `${top}px`;
  menu.style.transformOrigin = `${x - left}px ${y - top}px`;
  menu.querySelector("button")?.focus();
}

/** The right-click menu of a game. */
function showMenu(game: Game, card: HTMLElement, event: MouseEvent) {
  openMenu(
    [
      !game.missing && !game.running && game.playable && menuItem(t("Play"), "play", () => play(game)),
      menuItem(t("Customize"), "edit", () => customizeGame(game)),
      menuItem(
        t(game.favorite ? "Remove favorite" : "Favorite"),
        "star",
        () => toggleFavorite(game),
        game.favorite ? "starred" : "",
      ),
      menuItem(t("Move to"), "section", () => showMoveMenu([game.id], event)),
      !game.missing && menuItem(t("File location"), "folder", () => run("show_in_folder", { id: game.id })),
      game.achievements && !game.running && menuItem(t("Reset achievements"), "reset", () => confirmReset(game)),
      menuItem(t("Delete"), "trash", () => confirmDelete([game]), "risky"),
    ],
    card,
    event,
  );
}

async function renderBackdrop() {
  const game = selected();
  const art = game ? backgroundOf(game) : landscape("empty library", 1600, 900);
  if (art === shownArt) return;
  shownArt = art;
  const picture = image(art, "");
  try {
    await picture.decode();
  } catch {
    // A broken image simply leaves the plain background visible.
  }
  if (art !== shownArt) return; // another game was picked meanwhile
  const backdrop = $("backdrop");
  const old = [...backdrop.children];
  backdrop.append(picture);
  setTimeout(() => old.forEach((node) => node.remove()), prefs.performance === "low" ? 0 : 600);
}

function avatarContent() {
  return library.avatar ? image(convertFileSrc(library.avatar), "") : iconEl("person");
}

/** The library and the shop share their background. */
function paintWalls(wall: string, picture: string | null) {
  for (const id of ["wall", "shop-wall"]) paintWall($(id), wall, picture);
}

function renderSettings() {
  $("profile").replaceChildren(avatarContent());
  $("avatar-preview").replaceChildren(avatarContent());
  $("avatar-clear").hidden = !library.avatar;
  if (document.activeElement !== $("name")) $<HTMLInputElement>("name").value = library.name ?? "";
  languages.set(Object.entries(LANGUAGES).map(([value, label]) => ({ value, label })), language());
  $<HTMLInputElement>("autostart").checked = library.autostart;
  const picture = file(library.libraryBackground);
  if (!localStorage.getItem("wall")) prefs.wall = picture ? "picture" : "plain";
  if (prefs.wall === "picture" && !picture) prefs.wall = "plain";
  paintWalls(prefs.wall, picture);
  renderWalls(picture);
  $("library-clear").hidden = !picture;
  $("logo-preview").replaceChildren(image(logoUrl(), ""));
  $("logo-clear").hidden = !library.logo;
  // Known before the library is loaded the next time the launcher opens.
  localStorage.setItem("logo", logoUrl());
  renderStarts();
  $("godot-path").textContent = library.godotPath ?? t("Not found. Choose it to run Godot projects.");
  $<HTMLInputElement>("sound").checked = prefs.sound;
  $<HTMLInputElement>("volume").value = String(prefs.volume);
  $<HTMLInputElement>("volume").disabled = !prefs.sound;
}

const DEFAULT_LOGO = new URL("./logo.png", import.meta.url).href;
const logoUrl = () => file(library.logo) ?? DEFAULT_LOGO;

/** Draws a picture as the 256 pixel PNG that Windows icons are made from. */
async function iconPng(url: string) {
  const picture = await createImageBitmap(await (await fetch(url)).blob());
  const canvas = el("canvas", { width: 256, height: 256 });
  const scale = 256 / Math.max(picture.width, picture.height);
  const [width, height] = [picture.width * scale, picture.height * scale];
  const context = canvas.getContext("2d")!;
  context.imageSmoothingQuality = "high";
  context.drawImage(picture, (256 - width) / 2, (256 - height) / 2, width, height);
  const png = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/png"));
  return [...new Uint8Array(await png!.arrayBuffer())];
}

async function useLogo(source: string | null) {
  if ((await run("set_custom", { slot: "logo", source })) === undefined) return;
  try {
    await invoke("set_icon", { png: source && (await iconPng(logoUrl())) });
    toast(t(source ? "Your icon is set" : "The icon is back to normal"));
  } catch (error) {
    toast(typeof error === "string" ? translate(error) : t("That picture can't be used as an icon."), true);
    if (source) await run("set_custom", { slot: "logo", source: null });
  }
}

function showSection(id: string) {
  for (const tab of $("sections").querySelectorAll("button")) {
    const active = tab.dataset.section === id;
    tab.setAttribute("aria-pressed", String(active));
    $(tab.dataset.section!).hidden = !active;
  }
}

const playStart = () => startSound(file(library.startSound));

/** Builds a group of radio buttons that save a preference when picked. */
function radios(
  host: HTMLElement,
  names: string[],
  current: string,
  content: (name: string) => Child[],
  pick: (name: string) => void,
  picked = () => sound("select"),
) {
  host.replaceChildren(
    ...names.map((name) =>
      el(
        "label",
        {},
        el("input", {
          type: "radio",
          name: host.id,
          value: name,
          checked: name === current,
          onchange: () => {
            pick(name);
            savePrefs();
            picked();
          },
        }),
        ...content(name),
      ),
    ),
  );
}

const colorChoices = (host: HTMLElement) => radios(
  host,
  Object.keys(COLORS),
  prefs.color,
  (name) => {
    const { light, dark } = COLORS[name as Color];
    const swatch = el("span", { className: "swatch" });
    // Light half, dark half, and a wave between them that turns white when picked.
    swatch.innerHTML = `<svg viewBox="0 0 54 54" aria-hidden="true"><circle cx="27" cy="27" r="25" fill="${light}"/><path d="M2 27C10 16 18 16 27 27s17 11 25 0A25 25 0 0 1 2 27z" fill="${dark}"/><path d="M2 27C10 16 18 16 27 27s17 11 25 0" fill="none" stroke="currentColor" stroke-width="3.5"/><circle cx="27" cy="27" r="25" fill="none" stroke="currentColor" stroke-width="3.5"/></svg>`;
    return [swatch, t(name as Color)];
  },
  (name) => (prefs.color = name as Color),
);

const fontChoices = () => radios(
  $("fonts"),
  ["serif", "normal"],
  prefs.font,
  (name) => {
    const sample = el("span", { className: "title" }, t(FONTS[name].label));
    setFont(sample, name);
    return [sample];
  },
  (name) => (prefs.font = name),
);

const performanceChoices = () => radios(
  $("performance"),
  Object.keys(PERFORMANCE),
  prefs.performance,
  (name) => {
    const [title, text] = PERFORMANCE[name as Performance];
    return [el("strong", {}, t(title)), t(text)];
  },
  (name) => (prefs.performance = name as Performance),
);

let wallChoices = "";

function renderWalls(picture: string | null) {
  const key = `${picture} ${prefs.wall}`;
  if (key === wallChoices) return;
  wallChoices = key;
  radios(
    $("walls"),
    Object.keys(WALLS).filter((name) => name !== "picture" || picture),
    prefs.wall,
    (name) => {
      const preview = el("span", { className: "wall" });
      paintWall(preview, name, picture);
      return [preview, t(WALLS[name])];
    },
    (name) => {
      prefs.wall = name;
      wallChoices = `${picture} ${name}`;
      paintWalls(name, picture);
    },
  );
}

const starts = dropdown(() => t("Game start sound"), [], "", (name) => {
  prefs.startSound = name;
  savePrefs();
  void playStart().catch(() => toast(t("That sound can't be played."), true));
});
$("starts").append(starts.node);

function renderStarts() {
  if (prefs.startSound === "custom" && !library.startSound) prefs.startSound = "start";
  const names = Object.keys(START_SOUNDS).filter((name) => name !== "custom" || library.startSound);
  starts.set(names.map((value) => ({ value, label: t(START_SOUNDS[value].label) })), prefs.startSound);
}

async function importSound() {
  const source = await open({ title: t("Choose a sound"), filters: SOUNDS() });
  if (source) await useSound(source);
}

async function useSound(source: string) {
  if ((await run("set_custom", { slot: "startSound", source })) === undefined) return;
  prefs.startSound = "custom";
  try {
    await playStart();
  } catch {
    toast(t("That sound can't be played."), true);
    await run("set_custom", { slot: "startSound", source: null });
  }
  renderStarts();
  savePrefs();
}

async function toggleFavorite(game = selected()) {
  if (!game) return;
  const favorite = !game.favorite;
  if (favorite) ding();
  else sound("back");
  if ((await run("set_favorite", { id: game.id, favorite })) === undefined || !favorite) return;
  const star = page() === "home" ? $("star") : $("grid").querySelector(`[data-id="${game.id}"] > .icon`);
  if (star && prefs.performance === "high") celebrate(star);
}

/** The star pops and throws white confetti. */
function celebrate(star: Element) {
  star.animate([{ scale: 0.4, rotate: "-50deg" }, { scale: 1.5, rotate: "12deg", offset: 0.45 }, { scale: 1, rotate: "0deg" }], {
    duration: 620,
    easing: "ease-out",
  });
  const box = star.getBoundingClientRect();
  const random = (from: number, to: number) => from + Math.random() * (to - from);
  for (let i = 0; i < 34; i++) {
    const piece = el("i", { className: "confetti" });
    const size = random(4, 9);
    Object.assign(piece.style, {
      left: `${box.left + box.width / 2}px`,
      top: `${box.top + box.height / 2}px`,
      width: `${size}px`,
      height: `${size * random(0.5, 1.6)}px`,
      borderRadius: i % 3 ? "2px" : "50%",
    });
    document.body.append(piece);
    const angle = random(0, Math.PI * 2);
    const reach = random(40, 150);
    const x = Math.cos(angle) * reach;
    const y = Math.sin(angle) * reach - 50;
    const turn = random(-540, 540);
    piece
      .animate(
        [
          { transform: "translate(-50%, -50%) scale(0.3)", easing: "cubic-bezier(0.1, 0.8, 0.3, 1)" },
          { transform: `translate(${x}px, ${y}px) rotate(${turn / 2}deg)`, opacity: 1, offset: 0.45, easing: "ease-in" },
          { transform: `translate(${x * 1.2}px, ${y + 130}px) rotate(${turn}deg)`, opacity: 0 },
        ],
        { duration: random(900, 1500) },
      )
      .finished.finally(() => piece.remove());
  }
}

/** The menus fade away, the game's art takes the whole window, then it fades into the game. */
async function play(game: Game) {
  if (game.missing || game.running || !game.playable || launching) return;
  launching = true;
  const screen = $("launch");
  const { performance } = prefs;
  try {
    select(game.id);
    document.body.dataset.page = "home";
    renderNav();
    void playStart().catch(() => {});
    if (performance !== "low") {
      const name = screen.querySelector("p")!;
      name.textContent = game.name;
      setFont(name, game.font);
      document.body.classList.add("launching");
      await wait(performance === "high" ? 2100 : 700);
    }
    const before = library.games.find((g) => g.id === game.id)?.lastPlayed;
    await run("launch_game", { id: game.id });
    const started = library.games.find((g) => g.id === game.id);
    // Stay dark while the game opens its window on top of us.
    if (performance !== "low" && (started?.running || started?.lastPlayed !== before)) await wait(1800);
  } finally {
    document.body.classList.remove("launching");
    launching = false;
  }
}

async function handleAdded(adding: Promise<AddResult | undefined>) {
  const result = await adding;
  if (!result) return;
  closeDialog();
  if (result.added.length) {
    sound("select");
    select(result.added[0]);
    show("home");
    toast(result.added.length === 1 ? t("Added {0}", selected()?.name ?? "") : t("Added {0} game|Added {0} games", result.added.length));
  }
  if (result.updated.length) {
    if (!result.added.length) {
      sound("select");
      select(result.updated[0]);
      show("home");
    }
    void loadAchievements();
    for (const id of result.updated) toast(t("Updated {0}", library.games.find((g) => g.id === id)?.name ?? ""));
  }
  for (const { path, reason } of result.skipped.slice(0, 3)) toast(`${fileName(path)}: ${translate(reason)}`, true);
}

async function addPaths(paths: string[]) {
  const zips = paths.filter((path) => path.toLowerCase().endsWith(".zip"));
  // Big games take a while to unpack, so this stays until it's done.
  const note = zips.length > 0 && el("div", { className: "toast" }, t("Unpacking {0}", zips.map(fileName).join(", ")));
  if (note) $("toasts").append(note);
  try {
    await handleAdded(run<AddResult>("add_games", { paths }));
  } finally {
    if (note) note.remove();
  }
}

async function pickFiles() {
  const paths = await open({
    multiple: true,
    title: t("Choose games"),
    filters: GAMES("zip"),
  });
  if (paths) await addPaths(paths);
}

async function pickFolders() {
  const paths = await open({ multiple: true, directory: true, title: t("Choose project folders") });
  if (paths) await addPaths(paths);
}

async function relocate(game: Game) {
  const path = await open({
    title: t("Find {0}", game.name),
    filters: GAMES(),
  });
  if (path) await run("relocate_game", { id: game.id, path });
}

function showDialog(title: string, ...content: Child[]) {
  const dialog = $<HTMLDialogElement>("dialog");
  const heading = el("h2", { id: "dialog-title" }, title);
  dialog.setAttribute("aria-labelledby", heading.id);
  dialog.replaceChildren(heading, ...content.filter((c): c is Node | string => !!c));
  if (!dialog.open) {
    sound("select");
    dialog.showModal();
  }
}

const closeDialog = () => $<HTMLDialogElement>("dialog").close();

function showImport() {
  const count = library.importable;
  showDialog(
    t("Add games"),
    el(
      "div",
      { className: "dropzone" },
      iconEl("import"),
      el("strong", {}, t("Drop games here")),
      el("span", {}, t("An .exe, a .zip, or a Godot, Unity or Unreal project")),
      el(
        "div",
        { className: "row" },
        button(t("Select file"), "main", pickFiles),
        button(t("Select project folder"), "soft", pickFolders),
      ),
    ),
    count > 0 &&
      el(
        "div",
        { className: "found" },
        t("Godot knows {0} more project on this PC.|Godot knows {0} more projects on this PC.", count),
        button(t("Import all"), "soft", () => handleAdded(run<AddResult>("import_projects"))),
      ),
    el(
      "div",
      { className: "found" },
      t("Organize"),
      el(
        "div",
        { className: "row" },
        button(t("New folder"), "soft", () => editGroup("folder"), "folder"),
        button(t("New section"), "soft", () => editGroup("section"), "section"),
      ),
    ),
    el("div", { className: "dialog-actions" }, button(t("Cancel"), "soft", closeDialog)),
  );
}

/** Covers of the installed Steam games to pick from. */
function steamPicker(games: SteamGame[], changed: (count: number) => void) {
  const boxes = games.map((game) =>
    el("input", { type: "checkbox", value: String(game.appId), checked: game.added, disabled: game.added }),
  );
  const chosen = () => boxes.filter((box) => box.checked && !box.disabled).map((box) => Number(box.value));
  const update = () => changed(chosen().length);
  const search = el("input", { type: "search", className: "line", placeholder: t("Search your Steam games"), spellcheck: false });
  const cards = games.map((game, index) =>
    el(
      "label",
      { title: game.added ? t("{0} is already in your library", game.name) : game.name },
      game.cover ? image(convertFileSrc(game.cover), "art") : el("span", { className: "blank" }),
      boxes[index],
      game.name,
    ),
  );
  search.oninput = () => {
    const query = search.value.trim().toLowerCase();
    cards.forEach((card, index) => (card.hidden = !games[index].name.toLowerCase().includes(query)));
  };
  const grid = el("div", { id: "steam", className: "covers", onchange: update }, ...cards);
  const all = button(t("Select all"), "soft", () => {
    const open = boxes.filter((box, index) => !box.disabled && !cards[index].hidden);
    const check = open.some((box) => !box.checked);
    for (const box of open) box.checked = check;
    update();
  });
  return { search, grid, all, chosen };
}

async function showSteam() {
  let games: SteamGame[];
  try {
    games = await invoke<SteamGame[]>("list_steam");
  } catch (error) {
    return toast(translate(String(error)), true);
  }
  const add = button(t("Import"), "main", () => handleAdded(run<AddResult>("import_steam", { appIds: chosen() })));
  const update = (count: number) => {
    add.textContent = count ? t("Import {0} game|Import {0} games", count) : t("Import");
    add.disabled = !count;
  };
  const { search, grid, all, chosen } = steamPicker(games, update);
  update(0);
  showDialog(
    t("Import Steam games"),
    games.length ? search : el("p", {}, t("No installed Steam games were found.")),
    grid,
    el("div", { className: "dialog-actions" }, all, button(t("Cancel"), "soft", closeDialog), add),
  );
}

/** Makes a setup file for a friend, after asking whether the Godot games should come along. */
function showShare() {
  const games = library.games.filter((g) => g.shareable && !g.missing).sort(byName);
  const boxes = games.map((game) => el("input", { type: "checkbox", value: game.id, checked: true }));
  const list = el(
    "div",
    { className: "share-games" },
    ...games.map((game, index) => el("label", { className: "check" }, boxes[index], game.name)),
  );
  const choices = el("div", { id: "share-choice", className: "choices" });
  const create = button(t("Create setup"), "main", () => {
    const withGames = choices.querySelector<HTMLInputElement>("input:checked")!.value === "with";
    void makeSetup(withGames ? boxes.filter((box) => box.checked).map((box) => box.value) : []);
  });
  const update = () => {
    const withGames = choices.querySelector<HTMLInputElement>("input:checked")?.value === "with";
    list.hidden = !withGames;
    create.disabled = withGames && !boxes.some((box) => box.checked);
  };
  const choice = (value: string, label: string, checked: boolean, disabled = false) =>
    el("label", {}, el("input", { type: "radio", name: "share", value, checked, disabled }), label);
  choices.append(
    choice("with", t("With Godot games"), games.length > 0, !games.length),
    choice("without", t("Without games"), !games.length),
  );
  choices.onchange = list.onchange = update;
  update();
  showDialog(
    t("Send to a friend"),
    choices,
    list,
    el("p", {}, t("Your picture, play time, favorites and settings stay on this PC. Your friend starts fresh.")),
    el("div", { className: "dialog-actions" }, button(t("Cancel"), "soft", closeDialog), create),
  );
}

async function makeSetup(ids: string[]) {
  const status = el("p", { role: "status" }, t("Getting ready"));
  showDialog(t("Creating the setup"), el("progress", {}), status);
  const stop = await listen<string>("setup-progress", ({ payload }) => (status.textContent = translate(payload)));
  const path = await run<string>("make_setup", { ids });
  stop();
  if (status.isConnected) closeDialog();
  if (path) toast(t("{0} is in your Downloads folder", fileName(path)));
}

function confirmStop(game: Game) {
  showDialog(
    t("Close {0}?", game.name),
    el("p", {}, t("Anything you haven't saved in the game will be lost.")),
    el(
      "div",
      { className: "dialog-actions" },
      button(t("Cancel"), "soft", closeDialog),
      button(t("Close game"), "danger", () => {
        closeDialog();
        void run("stop_game", { id: game.id });
      }),
    ),
  );
}

function confirmDelete(games: Game[]) {
  if (!games.length) return;
  const many = games.length > 1;
  const steam = games.filter((g) => g.kind === "steam").length;
  const paths = games.flatMap((g) => g.files);
  const files = el("input", { type: "checkbox" });
  const action = button(t("Remove from launcher"), "danger", async () => {
    closeDialog();
    let failed = 0;
    for (const { id, name } of games) {
      await invoke("remove_game", { id, deleteFiles: files.checked }).catch((error) => {
        failed++;
        toast(many ? `${name}: ${translate(String(error))}` : translate(String(error)), true);
      });
    }
    await refresh();
    clearPicked();
    if (failed) return;
    if (page() === "home") show("library");
    const [one, more] = files.checked
      ? (["{0} is in the Recycle Bin", "{0} game is in the Recycle Bin|{0} games are in the Recycle Bin"] as const)
      : (["Removed {0}", "Removed {0} game|Removed {0} games"] as const);
    toast(many ? t(more, games.length) : t(one, games[0].name));
  });
  const detail = el("p", { className: "files", hidden: true }, ...paths.map((path) => el("span", {}, path)));
  const warning = el(
    "p",
    { hidden: true },
    games.some((g) => PROJECTS[g.kind]) && t("Projects go as a whole, including their source code."),
  );
  files.onchange = () => {
    detail.hidden = warning.hidden = !files.checked;
    action.textContent = t(files.checked ? "Move to Recycle Bin" : "Remove from launcher");
  };
  showDialog(
    many ? t("Delete {0} game?|Delete {0} games?", games.length) : t("Delete {0}?", games[0].name),
    el(
      "p",
      {},
      many
        ? [t("They leave the launcher along with their play time."), steam ? t("Steam games stay installed.") : ""].join(" ")
        : steam
          ? t("It leaves the launcher but stays installed. Use Steam to uninstall it.")
          : t("It leaves the launcher along with its play time."),
    ),
    paths.length > 0 &&
      el("label", { className: "check" }, files, t(many ? "Also move the games' files to the Recycle Bin" : "Also move the game's files to the Recycle Bin")),
    warning,
    detail,
    el("div", { className: "dialog-actions" }, button(t("Cancel"), "soft", closeDialog), action),
  );
}

function customizeGame(game: Game) {
  const name = el("input", { value: game.name, required: true, maxLength: 80 });
  const about = el("textarea", { value: game.about ?? "", rows: 3, maxLength: 300 });
  const args = el("input", { value: game.args, placeholder: "--fullscreen", spellcheck: false });
  const sample = title("span", "sample", game);
  const font = dropdown(
    () => t("Name font"),
    [
      { value: "", label: t("Same as the launcher") },
      ...Object.entries(FONTS).map(([value, { label }]) => ({ value, label: t(label), font: value })),
    ],
    game.font ?? "",
    (name) => setFont(sample, name || null),
  );
  name.oninput = () => (sample.textContent = name.value);
  const changes: { slot: string; source: string | null }[] = [];

  const picker = (label: string, slot: string, own: string | null, fallback: string) => {
    const status = el("span", { className: "hint" }, own ? t("Your image") : fallback);
    const set = (source: string | null) => {
      changes.push({ slot, source });
      status.textContent = source ? fileName(source) : fallback;
    };
    return el(
      "div",
      { className: "field" },
      label,
      el(
        "div",
        { className: "row" },
        button(t("Choose image"), "soft", async () => {
          const source = await open({ title: label, filters: IMAGES() });
          if (source) set(source);
        }),
        button(t("Reset"), "soft", () => set(null)),
        status,
      ),
    );
  };

  const form = el(
    "form",
    {
      onsubmit: async (event) => {
        event.preventDefault();
        closeDialog();
        const last = new Map(changes.map((change) => [change.slot, change]));
        for (const change of last.values()) await run("set_image", { id: game.id, ...change });
        // An untouched project description keeps following the project.
        const description = about.value === (game.about ?? "") ? game.description : about.value;
        await run("update_game", {
          id: game.id,
          name: name.value,
          description,
          font: font.value || null,
          args: args.value,
        });
      },
    },
    el("label", {}, t("Name"), name),
    el("div", { className: "field" }, t("Name font"), el("div", { className: "row" }, font.node, sample)),
    el("label", {}, t("Description"), about),
    picker(t("Background"), "background", game.background, t(game.gameBackground ? "From the game" : "Generated art")),
    picker(t("Cover"), "cover", game.cover, t(game.gameCover ? "From the game" : "Same as background")),
    el("label", {}, t("Launch options"), args),
    !game.missing &&
      el(
        "div",
        { className: "row" },
        PROJECTS[game.kind] && button(t("Edit in {0}", PROJECTS[game.kind]!), "soft", () => openEditor(game)),
        button(t("File location"), "soft", () => run("show_in_folder", { id: game.id })),
      ),
    el(
      "div",
      { className: "dialog-actions" },
      button(t("Cancel"), "soft", closeDialog),
      el("button", { className: "main" }, t("Save")),
    ),
  );
  showDialog(t("Customize"), form);
}

for (const node of document.querySelectorAll<HTMLElement>("[data-icon]")) {
  node.classList.add("icon");
  node.innerHTML = icon(node.dataset.icon!);
}

const appWindow = getCurrentWindow();
$("minimize").onclick = () => appWindow.minimize();
$("maximize").onclick = () => appWindow.toggleMaximize();
$("close").onclick = () => appWindow.close();
$("profile").onclick = () => show(page() === "settings" ? "library" : "settings");
$("nav-library").onclick = () => show("library");
$("nav-shop").onclick = () => {
  if (page() === "shop") shop.close();
  show("shop");
  void shop.load();
};
$("nav-import").onclick = showImport;
$("nav-delete").onclick = () => {
  const game = selected();
  confirmDelete(picked.size ? library.games.filter((g) => picked.has(g.id)) : game ? [game] : []);
};
for (const node of $("rail").querySelectorAll("button")) {
  node.addEventListener("click", () => {
    if (moves()) node.firstElementChild!.animate([{ scale: 1 }, { scale: 0.76 }, { scale: 1.12 }, { scale: 1 }], 420);
  });
}
$("star").onclick = () => toggleFavorite();
$("search").oninput = renderGrid;
$("tab-all").onclick = () => ((favoritesOnly = false), sound("move"), renderGrid());
$("tab-favorites").onclick = () => ((favoritesOnly = true), sound("move"), renderGrid());

const orders = () => Object.entries(ORDERS).map(([value, { label }]) => ({ value, label: t(label) }));
const sortMenu = dropdown(() => t("Sort games"), orders(), order, setOrder);
$("sort").append(sortMenu.node);

function setOrder(name: string) {
  order = name;
  localStorage.setItem("sort", name);
  sortMenu.set(orders(), name);
  sound("move");
  renderGrid();
}

$("folder").addEventListener("cancel", (event) => {
  event.preventDefault();
  if (picked.size) clearPicked();
  else void closeFolder();
});
$("folder").addEventListener("close", leaveFolder);
// A click next to the folder closes it.
$("folder").onclick = (event) => {
  if (event.target === $("folder")) void closeFolder();
};

async function pickAvatar() {
  const source = await open({ title: t("Choose a profile picture"), filters: IMAGES() });
  if (source) await run("set_custom", { slot: "avatar", source });
}
const clearAvatar = () => run("set_custom", { slot: "avatar", source: null });
$("avatar-pick").onclick = pickAvatar;
$("avatar-clear").onclick = clearAvatar;
$("name").onchange = () => run("set_profile", { name: $<HTMLInputElement>("name").value });
$("name").onkeydown = (event) => {
  if (event.key === "Enter") $("name").blur();
};

const languages = dropdown(() => t("Language"), [], "", async (name) => {
  sound("select");
  await run("set_profile", { language: name });
  if (fades()) $("settings").animate([{ opacity: 0.2 }, {}], { duration: 450, easing: CALM });
});
$("language").append(languages.node);

/** Everything that isn't drawn again on its own when the language changes. */
function renderChoices() {
  colorChoices($("colors"));
  fontChoices();
  performanceChoices();
  wallChoices = "";
  sortMenu.set(orders(), order);
  renderMore();
}
$("library-pick").onclick = async () => {
  const source = await open({ title: t("Choose a library background"), filters: IMAGES() });
  if (!source) return;
  localStorage.setItem("wall", (prefs.wall = "picture"));
  await run("set_custom", { slot: "libraryBackground", source });
};
$("library-clear").onclick = () => run("set_custom", { slot: "libraryBackground", source: null });
$("logo-pick").onclick = async () => {
  const source = await open({ title: t("Choose an icon"), filters: IMAGES() });
  if (source) await useLogo(source);
};
$("logo-clear").onclick = () => useLogo(null);
$("autostart").onchange = () => {
  sound("select");
  void run("set_autostart", { enabled: $<HTMLInputElement>("autostart").checked }).then(renderSettings);
};
$("share").onclick = showShare;
$("more").onclick = () => showDetails(document.body.dataset.view !== "details");
showDetails(false);

// Scrolling doesn't move the page freely: it switches between the two screens.
let switchedAt = 0;
let scrolledAt = 0;
$("scroll").onwheel = (event) => {
  const open = document.body.dataset.view === "details";
  const now = performance.now();
  const rested = now - scrolledAt > 200;
  scrolledAt = now;
  if (event.ctrlKey || !event.deltaY) return;
  if (now - switchedAt < 600) return event.preventDefault();
  // Long details scroll first; only a new turn of the wheel at their top goes back.
  if (open ? event.deltaY > 0 || $("details").scrollTop > 0 || !rested : event.deltaY < 0) return;
  switchedAt = now;
  event.preventDefault(); // the same turn must not scroll the details too
  showDetails(!open);
};
$("start-import").onclick = importSound;
$("previous").onclick = () => step(-1);
$("next").onclick = () => step(1);
for (const tab of $("sections").querySelectorAll("button")) {
  tab.onclick = () => (sound("move"), showSection(tab.dataset.section!));
}
showSection("general");
$("steam-import").onclick = showSteam;
$("godot-pick").onclick = async () => {
  const path = await open({ title: t("Choose Godot"), filters: [{ name: "Godot", extensions: ["exe"] }] });
  if (path) await run("set_godot", { path });
};
$("sound").onchange = () => {
  prefs.sound = $<HTMLInputElement>("sound").checked;
  savePrefs();
  renderSettings();
  sound("select");
};
$("volume").onchange = () => {
  prefs.volume = $<HTMLInputElement>("volume").valueAsNumber;
  savePrefs();
  sound("select");
};

// Only our own menu: the browser's has nothing useful for a launcher.
document.addEventListener("contextmenu", (event) => {
  if (!(event.target as HTMLElement).matches("input, textarea")) event.preventDefault();
});

$("menu").onkeydown = (event) => {
  const step = { ArrowUp: -1, ArrowDown: 1 }[event.key];
  if (!step) return;
  event.preventDefault();
  const items = [...$("menu").querySelectorAll("button")];
  const index = items.indexOf(document.activeElement as HTMLButtonElement);
  items[(index + step + items.length) % items.length].focus();
};

/** Moves the focus through the library's cards, whichever row or section they are in. */
function moveInGrid(key: string) {
  const cards = [...$("grid").querySelectorAll<HTMLElement>(".tile")];
  const from = cards.find((c) => c === document.activeElement) ?? cards.find((c) => c.dataset.id === selectedId);
  let next: HTMLElement | undefined = cards[0];
  if (from && (key === "ArrowLeft" || key === "ArrowRight")) next = cards[cards.indexOf(from) + (key === "ArrowLeft" ? -1 : 1)];
  else if (from) {
    const start = from.getBoundingClientRect();
    const down = key === "ArrowDown" ? 1 : -1;
    const distance = (card: HTMLElement) => {
      const box = card.getBoundingClientRect();
      const rows = (box.top - start.top) * down;
      return rows > start.height / 2 ? rows * 10 + Math.abs(box.left - start.left) : Infinity;
    };
    next = cards.reduce((best, card) => (distance(card) < distance(best) ? card : best), cards[0]);
    if (distance(next) === Infinity) next = undefined;
  }
  if (!next) return;
  sound("move");
  const id = next.dataset.id!;
  if (!next.classList.contains("folder")) select(id);
  const card = $("grid").querySelector<HTMLElement>(`[data-id="${id}"]`);
  card?.focus({ preventScroll: true });
  card?.scrollIntoView({ block: "nearest", behavior: moves() ? "smooth" : "auto" });
}

document.addEventListener("keydown", (event) => {
  if (launching) return event.preventDefault();
  if (introducing()) return;
  if (document.querySelector("[popover]:popover-open, dialog[open]")) return;
  if (event.key === "Escape" && picked.size) return clearPicked();
  if (event.key === "Escape" && page() === "shop" && shop.close()) return;
  if (event.key === "Escape") return show("library");
  if (event.ctrlKey && event.key === "f") {
    event.preventDefault();
    show("library");
    return $("search").focus();
  }
  const target = event.target as HTMLElement;
  if (target.matches("input, select, textarea") || page() === "settings" || page() === "shop") return;

  if (page() === "home" && !event.ctrlKey && !event.altKey && !event.metaKey) {
    const direction = { a: -1, d: 1, arrowleft: -1, arrowright: 1 }[event.key.toLowerCase()];
    if (direction) return step(direction);
    if (event.key === "PageDown" || event.key === "PageUp") return showDetails(event.key === "PageDown");
  }

  if (event.key.startsWith("Arrow")) {
    event.preventDefault();
    if (page() === "library") return moveInGrid(event.key);
    return step(event.key === "ArrowUp" ? -1 : 1);
  }
  if (page() === "library" && event.key === "Delete") return $("nav-delete").click();
  const game = selected();
  if (event.key === "Enter" && game && (target === document.body || target.matches(".item, .tile:not(.folder)"))) {
    if (event.shiftKey) return; // picks the game, like Shift and a click
    event.preventDefault();
    void play(game);
  }
});

void getCurrentWebview().onDragDropEvent(({ payload }) => {
  if (introducing()) return;
  if (payload.type === "enter" && !$<HTMLDialogElement>("dialog").open) showImport();
  document.body.classList.toggle("dropping", payload.type === "enter" || payload.type === "over");
  if (payload.type === "drop" && payload.paths.length) void addPaths(payload.paths);
});
void listen("library-changed", refresh);
void listen<string>("game-failed", ({ payload }) => toast(translate(payload), true));
// The number of new ones; the notification itself is a window of its own.
void listen<number>("achievements-changed", ({ payload }) => {
  if (payload) ding();
  void loadAchievements();
});
window.addEventListener("focus", () => {
  void refresh().then(loadAchievements);
});

applyPrefs();
setLanguage(null);
renderChoices();
const logo = $("curtain").querySelector("img")!;
logo.onerror = () => logo.src !== DEFAULT_LOGO && (logo.src = DEFAULT_LOGO);
logo.src = localStorage.getItem("logo") ?? DEFAULT_LOGO;

const greeting = () => (library.name ? t("Welcome {0}", library.name) : t("Welcome"));

function enterLibrary() {
  document.body.classList.add("opening");
  setTimeout(() => document.body.classList.remove("opening"), 1600);
}

/** The questions of the first start. All of them can be changed later in the settings. */
function introduce(steamGames: SteamGame[]) {
  const curtain = freshCurtain;
  let name = library.name ?? "";
  let steam: ReturnType<typeof steamPicker> | undefined;

  const languageStep: Step = {
    title: () => t("Choose your language"),
    content: () => {
      const host = el("div", { id: "intro-language", className: "choices" });
      radios(host, Object.keys(LANGUAGES), language(), (code) => [LANGUAGES[code as keyof typeof LANGUAGES]], (code) => {
        void run("set_profile", { language: code }).then(() => intro.redraw());
      });
      return host;
    },
  };
  const nameStep: Step = {
    title: () => t("What's your name?"),
    text: () => t("The launcher greets you with it every time it opens."),
    content: () => {
      const input = el("input", { className: "line", value: name, maxLength: 24, placeholder: t("Your name"), spellcheck: false, autocomplete: "off" });
      input.setAttribute("aria-label", t("Your name"));
      input.oninput = () => (name = input.value.trim());
      return input;
    },
  };
  const pictureStep: Step = {
    title: () => (name ? t("Nice to meet you, {0}", name) : t("Your picture")),
    text: () => t("Pick a profile picture if you like."),
    content: () => {
      const picture = el("button", { type: "button", className: "portrait", title: t("Choose picture") });
      picture.setAttribute("aria-label", picture.title);
      const update = () => {
        picture.replaceChildren(avatarContent());
        remove.classList.toggle("away", !library.avatar);
        remove.inert = !library.avatar;
        if (moves()) picture.animate([{ scale: 0.8 }, { scale: 1.05, offset: 0.55 }, { scale: 1 }], { duration: 480, easing: "ease-out" });
      };
      const remove = button(t("Remove"), "plain", () => clearAvatar().then(update));
      picture.onclick = () => pickAvatar().then(update);
      update();
      return el("div", { className: "portrait-row" }, picture, button(t("Choose picture"), "dark", picture.onclick as () => void), remove);
    },
  };
  const colorStep: Step = {
    title: () => t("Pick your color"),
    text: () => t("The whole launcher takes it on."),
    content: () => {
      const host = el("div", { id: "intro-colors", className: "choices" });
      colorChoices(host);
      return host;
    },
  };
  const steamStep: Step = {
    title: () => t("Bring your Steam games"),
    text: () => t("They keep their covers and play time."),
    content: () => {
      // Kept when going back and forth, so the choice stays.
      steam ??= steamPicker(steamGames, () => {});
      return el("div", { className: "steam-step" }, el("div", { className: "row" }, steam.search, steam.all), steam.grid);
    },
  };

  const steps = [!library.language && languageStep, nameStep, pictureStep, colorStep, steamGames.some((g) => !g.added) && steamStep];
  const intro = startIntro($("intro"), steps.filter((step) => !!step), () => {
    const finish = async () => {
      const appIds = steam?.chosen() ?? [];
      if (fades()) await wait(520); // until the curtain covers everything
      document.body.classList.remove("introducing");
      $("intro").replaceChildren();
      colorChoices($("colors"));
      await run("set_profile", { name, language: language(), introduced: true });
      if (appIds.length) await run("import_steam", { appIds });
      return greeting();
    };
    document.body.append(curtain);
    if (fades()) curtain.animate([{ opacity: 0 }, {}], { duration: 480, easing: "ease-out" });
    void openCurtain(curtain, finish(), enterLibrary);
  });
}

const introducing = () => document.body.classList.contains("introducing");
/** For the greeting after the intro; the first one goes away once it has opened. */
const freshCurtain = $("curtain").cloneNode(true) as HTMLElement;

async function begin() {
  await refresh().catch((error) => toast(translate(String(error)), true));
  if (!library.introduced) {
    document.body.classList.add("introducing");
    const games = await invoke<SteamGame[]>("list_steam").catch(() => []);
    opened = () => introduce(games);
  }
  return library.introduced ? greeting() : t("Welcome");
}
let opened = enterLibrary;
void openCurtain($("curtain"), begin(), () => opened());
