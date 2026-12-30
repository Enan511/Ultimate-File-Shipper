import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Snapshot } from '../types';

export const desktop = isTauri();
export const initialSnapshot: Snapshot = {
  settings: {
    port: 8080,
    interfaceIp: null,
    mode: 'lan',
    pin: '',
    autoStop: false,
    expiresMinutes: null,
    bandwidthMbps: null,
    minimizeToTray: true,
    notifications: true,
    sound: true,
    clipboardWatch: false,
  },
  server: {
    online: false,
    port: 8080,
    url: null,
    pin: '',
    tunnelStatus: 'disabled',
    lastError: null,
  },
  items: [],
  library: { roots: [], scanning: false },
  interfaces: [],
  peers: [],
  transfers: [],
  totalBytes: 0,
  bandwidthBps: 0,
  uptimeSeconds: 0,
};
export async function command<T = Snapshot>(
  name: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (!desktop)
    throw new Error(
      'This is the interface preview. Launch the desktop app with npm run desktop to share files.',
    );
  return invoke<T>(name, args);
}
export async function copyText(text: string): Promise<void> {
  if (desktop) await command<void>('copy_text', { text });
  else await navigator.clipboard.writeText(text);
}
let audio: AudioContext | undefined;
export function enableAudio() {
  try {
    audio ??= new AudioContext();
    void audio.resume();
  } catch {
    /* Audio is optional. */
  }
}
export function chime() {
  if (!audio || audio.state !== 'running') return;
  const at = audio.currentTime;
  [659.25, 987.77].forEach((frequency, index) => {
    const oscillator = audio!.createOscillator(),
      gain = audio!.createGain();
    oscillator.type = 'sine';
    oscillator.frequency.value = frequency;
    gain.gain.setValueAtTime(0, at + index * 0.09);
    gain.gain.linearRampToValueAtTime(0.045, at + index * 0.09 + 0.015);
    gain.gain.exponentialRampToValueAtTime(0.001, at + index * 0.09 + 0.4);
    oscillator.connect(gain).connect(audio!.destination);
    oscillator.start(at + index * 0.09);
    oscillator.stop(at + index * 0.09 + 0.45);
  });
}
