// Shared radio state: presets (shown on the Radio page and starred
// everywhere a station appears) and recently played stations.
import { api, type Station } from './api';
import { app } from './app.svelte';

class RadioState {
  presets = $state<Station[]>([]);
  recent = $state<Station[]>([]);
  loaded = false;

  async load() {
    const h = await api.radioHome();
    this.presets = h.presets;
    this.recent = h.recent;
    this.loaded = true;
  }
  isPreset(s: Station) {
    return this.presets.some((p) => p.uuid === s.uuid);
  }
  async toggle(s: Station) {
    const on = !this.isPreset(s);
    this.presets = await api.radioSetPreset(s, on);
    app.notify(on ? `Saved “${s.name}” as preset ${this.presets.length}` : `Removed “${s.name}” from presets`);
  }
  async move(s: Station, by: number) {
    const i = this.presets.findIndex((p) => p.uuid === s.uuid);
    const j = i + by;
    if (i < 0 || j < 0 || j >= this.presets.length) return;
    const next = [...this.presets];
    [next[i], next[j]] = [next[j], next[i]];
    this.presets = next;
    await api.radioOrderPresets(next.map((p) => p.uuid));
  }
  async play(s: Station) {
    try {
      await api.radioPlayStation(s);
      this.recent = [s, ...this.recent.filter((r) => r.uuid !== s.uuid)].slice(0, 12);
    } catch (e) {
      app.notify(String(e));
    }
  }
  playing(s: Station) {
    return app.current?.albumId === `radio:${s.uuid}`;
  }
}

export const radio = new RadioState();

/// The listener's country from the system language (e.g. en-US → US).
export function homeCountry(): string {
  const tag = navigator.languages?.find((l) => /-[A-Za-z]{2}$/.test(l)) ?? navigator.language ?? '';
  const m = tag.match(/-([A-Za-z]{2})$/);
  return m ? m[1].toUpperCase() : '';
}

export function countryName(code: string): string {
  try {
    return new Intl.DisplayNames(undefined, { type: 'region' }).of(code) ?? code;
  } catch {
    return code;
  }
}

export function stationLine(s: Station): string {
  const tags = s.tags.slice(0, 2).join(', ');
  return [s.country, tags].filter(Boolean).join(' · ');
}
