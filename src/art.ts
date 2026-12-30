// Draws a one-of-a-kind landscape for games that have no image yet.

function randomFrom(seed: string) {
  let state = 2166136261;
  for (const char of seed) state = Math.imul(state ^ char.charCodeAt(0), 16777619);
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const drawn = new Map<string, string>();

export function landscape(seed: string, width: number, height: number): string {
  const key = `${width}x${height} ${seed}`;
  let art = drawn.get(key);
  if (!art) drawn.set(key, (art = draw(seed, width, height)));
  return art;
}

function draw(seed: string, width: number, height: number): string {
  const random = randomFrom(seed);
  const hue = Math.floor(random() * 360);
  const color = (l: number, c: number, shift = 0) => `oklch(${l} ${c} ${(hue + shift + 360) % 360})`;
  const sunX = width * (0.46 + random() * 0.2);
  const sunY = height * (0.26 + random() * 0.14);
  const sunR = Math.min(width, height) * (0.09 + random() * 0.06);

  let stars = "";
  for (let i = 0; i < 50; i++) {
    const r = (0.4 + random() * 0.9).toFixed(1);
    stars += `<circle cx="${(random() * width).toFixed()}" cy="${(random() * height * 0.55).toFixed()}" r="${r}" opacity="${(0.2 + random() * 0.6).toFixed(2)}"/>`;
  }

  let ridges = "";
  const layers = 5;
  for (let layer = 0; layer < layers; layer++) {
    const depth = layer / (layers - 1);
    const base = height * (0.5 + depth * 0.36);
    const rise = height * (0.17 - depth * 0.07);
    const waves = [1.3, 2.9, 6.7, 15].map((f) => ({ f: f * (0.8 + random() * 0.5), p: random() * 6.28 }));
    let path = `M0 ${height}`;
    for (let step = 0; step <= 90; step++) {
      const x = step / 90;
      const y = waves.reduce((sum, w, i) => sum + Math.sin(x * w.f * 3.1 + w.p) / (1 + i * 1.7), 0);
      path += `L${(x * width).toFixed(1)} ${(base - y * rise * 0.6).toFixed(1)}`;
    }
    ridges += `<path d="${path}L${width} ${height}Z" fill="${color(0.46 - depth * 0.33, 0.09 - depth * 0.06, -18 * depth)}"/>`;
  }

  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}">
<defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${color(0.32, 0.09, -30)}"/><stop offset=".62" stop-color="${color(0.68, 0.12)}"/><stop offset="1" stop-color="${color(0.8, 0.11, 28)}"/></linearGradient>
<radialGradient id="g"><stop offset="0" stop-color="${color(0.9, 0.09, 30)}" stop-opacity=".55"/><stop offset="1" stop-color="${color(0.8, 0.1, 30)}" stop-opacity="0"/></radialGradient></defs>
<rect width="100%" height="100%" fill="url(#s)"/><g fill="#fff">${stars}</g>
<circle cx="${sunX}" cy="${sunY}" r="${sunR * 3.4}" fill="url(#g)"/><circle cx="${sunX}" cy="${sunY}" r="${sunR}" fill="${color(0.93, 0.05, 30)}"/>${ridges}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}
