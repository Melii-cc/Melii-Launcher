// Menu tones are made on the fly; the rest are short sound files.

import { prefs } from "./prefs";
import type { Text } from "./strings";

const DING = new URL("./sounds/ding.wav", import.meta.url).href;

/** What can play when a game starts. "custom" is the user's own file. */
export const START_SOUNDS: Record<string, { label: Text; url?: string }> = {
  start: { label: "Game start", url: new URL("./sounds/start.wav", import.meta.url).href },
  winner: { label: "Winner", url: new URL("./sounds/winner.wav", import.meta.url).href },
  drag: { label: "Drag start", url: new URL("./sounds/drag.wav", import.meta.url).href },
  none: { label: "No sound" },
  custom: { label: "My sound" },
};

/** Imported sounds can be whole songs, so only their beginning plays. */
const LONGEST = 4;
const FADE = 0.4;

let audio: AudioContext | undefined;
const files = new Map<string, Promise<AudioBuffer>>();

function tone(from: number, to: number, seconds: number, loudness: number, delay = 0) {
  const context = (audio ??= new AudioContext());
  const start = context.currentTime + delay;
  const oscillator = context.createOscillator();
  const gain = context.createGain();
  oscillator.type = "sine";
  oscillator.frequency.setValueAtTime(from, start);
  oscillator.frequency.exponentialRampToValueAtTime(to, start + seconds);
  gain.gain.setValueAtTime(0.0001, start);
  gain.gain.exponentialRampToValueAtTime((loudness * prefs.volume) / 100, start + Math.min(0.03, seconds / 4));
  gain.gain.exponentialRampToValueAtTime(0.0001, start + seconds);
  oscillator.connect(gain).connect(context.destination);
  oscillator.start(start);
  oscillator.stop(start + seconds);
}

const TONES = {
  move: () => tone(620, 560, 0.07, 0.16),
  select: () => (tone(520, 540, 0.12, 0.2), tone(780, 800, 0.16, 0.16, 0.05)),
  back: () => (tone(620, 600, 0.1, 0.16), tone(440, 420, 0.15, 0.16, 0.05)),
};

export function sound(name: keyof typeof TONES) {
  if (prefs.sound) TONES[name]();
}

function load(context: AudioContext, url: string) {
  let buffer = files.get(url);
  if (!buffer) {
    buffer = fetch(url)
      .then((response) => response.arrayBuffer())
      .then((data) => context.decodeAudioData(data));
    buffer.catch(() => files.delete(url));
    files.set(url, buffer);
  }
  return buffer;
}

/** Where the sound really begins, so silence at the front causes no delay. */
function firstSound(buffer: AudioBuffer) {
  const samples = buffer.getChannelData(0);
  const index = samples.findIndex((sample) => Math.abs(sample) > 0.01);
  return Math.max(index, 0) / buffer.sampleRate;
}

async function playFile(url: string, loudness: number) {
  if (!prefs.sound) return;
  const context = (audio ??= new AudioContext());
  const buffer = await load(context, url);
  const offset = firstSound(buffer);
  const length = Math.min(buffer.duration - offset, LONGEST);
  const source = context.createBufferSource();
  const gain = context.createGain();
  const now = context.currentTime;
  source.buffer = buffer;
  gain.gain.value = (loudness * prefs.volume) / 100;
  if (length === LONGEST) {
    gain.gain.setValueAtTime(gain.gain.value, now + length - FADE);
    gain.gain.linearRampToValueAtTime(0, now + length);
  }
  source.connect(gain).connect(context.destination);
  source.start(now, offset, length);
}

/** Deliberately quiet. */
export const ding = () => void playFile(DING, 0.2).catch(() => {});

/** Plays the chosen game start sound; `own` is the imported file. Fails if it can't be read. */
export async function startSound(own: string | null) {
  const url = prefs.startSound === "custom" ? own : START_SOUNDS[prefs.startSound].url;
  if (url) await playFile(url, 0.8);
}
