// Look, sound and performance choices. They live in the webview's own storage.

import { FONTS, setFont } from "./fonts";
import type { Text } from "./strings";
import { WALLS } from "./walls";

/** Each color comes as a pastel for icons and buttons, and a dark one for backgrounds. */
export const COLORS = {
  Rose: { light: "#f6c3cd", dark: "#4a1e30" },
  Coral: { light: "#f9b8aa", dark: "#521f1c" },
  Peach: { light: "#fbd0b1", dark: "#4c2b1b" },
  Sand: { light: "#e6d8c4", dark: "#3d3226" },
  Butter: { light: "#f5e4a3", dark: "#40371a" },
  Lemon: { light: "#f4f1a0", dark: "#383a12" },
  Pistachio: { light: "#d3e5ab", dark: "#2c3d1b" },
  Sage: { light: "#c0d4bd", dark: "#24382a" },
  Mint: { light: "#b5e5cc", dark: "#143d31" },
  Aqua: { light: "#a9e4e6", dark: "#0f3d46" },
  Sky: { light: "#b7d7f6", dark: "#17345a" },
  Periwinkle: { light: "#b9c5f8", dark: "#1f2d66" },
  Lavender: { light: "#cdc6f4", dark: "#2d285c" },
  Lilac: { light: "#dcc3f5", dark: "#3a225f" },
  Orchid: { light: "#ebc4ea", dark: "#45214b" },
  Cloud: { light: "#d6dce4", dark: "#2b323c" },
} as const;

export const PERFORMANCE = {
  high: ["High", "All animations"],
  medium: ["Medium", "Simple fades"],
  low: ["Low", "No animations"],
} as const satisfies Record<string, readonly [Text, Text]>;

export type Color = keyof typeof COLORS;
export type Performance = keyof typeof PERFORMANCE;

const STARTS = { start: 1, winner: 1, drag: 1, none: 1, custom: 1 };

const read = <T extends string>(key: string, valid: object, fallback: T) => {
  const value = localStorage.getItem(key);
  return value !== null && value in valid ? (value as T) : fallback;
};

export const prefs = {
  color: read<Color>("color", COLORS, "Sky"),
  performance: read<Performance>("performance", PERFORMANCE, "high"),
  font: read<string>("font", FONTS, "serif"),
  startSound: read<string>("startSound", STARTS, "start"),
  wall: read<string>("wall", WALLS, "plain"),
  sound: localStorage.getItem("sound") !== "off",
  volume: Number(localStorage.getItem("volume")) || 50,
};

export function applyPrefs() {
  const root = document.documentElement;
  root.style.setProperty("--main", COLORS[prefs.color].light);
  root.style.setProperty("--dark", COLORS[prefs.color].dark);
  setFont(root, prefs.font);
  root.dataset.performance = prefs.performance;
}

export function savePrefs() {
  localStorage.setItem("color", prefs.color);
  localStorage.setItem("font", prefs.font);
  localStorage.setItem("startSound", prefs.startSound);
  localStorage.setItem("wall", prefs.wall);
  localStorage.setItem("performance", prefs.performance);
  localStorage.setItem("sound", prefs.sound ? "on" : "off");
  localStorage.setItem("volume", String(prefs.volume));
  applyPrefs();
}
