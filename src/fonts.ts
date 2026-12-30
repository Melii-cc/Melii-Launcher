// Title fonts. All of them are free to ship (Open Font License) or come with Windows.
import "@fontsource-variable/source-serif-4/wght.css";
import "@fontsource/caveat-brush/latin-400.css";
import "@fontsource/cinzel/latin-700.css";
import "@fontsource/creepster/latin-400.css";
import "@fontsource/orbitron/latin-700.css";
import "@fontsource/press-start-2p/latin-400.css";
// Japanese for the serif titles; the other fonts use Yu Gothic, which comes with Windows.
import "@fontsource/noto-serif-jp/japanese-500.css";
import type { Text } from "./strings";

interface Font {
  label: Text;
  family: string;
  weight: number;
  /** Evens out how big the fonts look next to each other. */
  scale: number;
  axes?: string;
}

export const FONTS: Record<string, Font> = {
  serif: { label: "Serif", family: '"Source Serif 4 Variable", "Noto Serif JP", Georgia, serif', weight: 500, scale: 0.94 },
  normal: { label: "Normal", family: 'Bahnschrift, "Segoe UI", "Yu Gothic UI", Meiryo, sans-serif', weight: 700, scale: 1, axes: '"wdth" 75' },
  horror: { label: "Horror", family: '"Creepster", "Noto Serif JP", fantasy', weight: 400, scale: 1.08 },
  pixel: { label: "Pixel", family: '"Press Start 2P", "Yu Gothic UI", monospace', weight: 400, scale: 0.58 },
  fantasy: { label: "Fantasy", family: '"Cinzel", "Noto Serif JP", serif', weight: 700, scale: 0.86 },
  scifi: { label: "Sci-fi", family: '"Orbitron", "Yu Gothic UI", sans-serif', weight: 700, scale: 0.8 },
  brush: { label: "Brush", family: '"Caveat Brush", "Yu Gothic UI", cursive', weight: 400, scale: 1.12 },
};

/** Gives an element a title font. Without a font it follows the launcher's own. */
export function setFont(node: HTMLElement, name: string | null) {
  const font = name && FONTS[name];
  const set = (key: string, value: string) =>
    font ? node.style.setProperty(key, value) : node.style.removeProperty(key);
  set("--title-family", font ? font.family : "");
  set("--title-weight", font ? String(font.weight) : "");
  set("--title-scale", font ? String(font.scale) : "");
  set("--title-axes", font ? (font.axes ?? "normal") : "");
}
