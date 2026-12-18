// The assistant conversation: kept here so it survives moving between pages.
import { api, events, type AssistantEvent } from './api';
import { app } from './app.svelte';

export interface Step { tool: string; input: any; result?: any }
export interface Turn {
  id: number;
  prompt: string;
  engine: string;
  steps: Step[];
  texts: string[];
  error: string | null;
  done: boolean;
}

class Assistant {
  turns = $state<Turn[]>([]);
  busy = $derived(this.turns.some((t) => !t.done));
  private next = 1;
  private listening = false;

  async listen() {
    if (this.listening) return;
    this.listening = true;
    await events.assistant((e) => this.apply(e));
  }

  private apply(e: AssistantEvent) {
    const t = this.turns.find((x) => x.id === e.turn);
    if (!t) return;
    if (e.kind === 'status') t.engine = e.text ?? '';
    else if (e.kind === 'text' && e.text) t.texts.push(e.text);
    else if (e.kind === 'error') t.error = e.text ?? 'Something went wrong.';
    else if (e.kind === 'tool' && e.tool) {
      if (e.result === undefined) t.steps.push({ tool: e.tool, input: e.input });
      else {
        // Fill in the matching step that hasn't got its result yet.
        const s = t.steps.find((x) => x.tool === e.tool && x.result === undefined && JSON.stringify(x.input) === JSON.stringify(e.input));
        if (s) s.result = e.result;
        else t.steps.push({ tool: e.tool, input: e.input, result: e.result });
        if (['create_playlist', 'add_to_playlist'].includes(e.tool)) app.refreshSoon();
      }
    } else if (e.kind === 'done') t.done = true;
  }

  async ask(prompt: string) {
    await this.listen();
    const turn: Turn = { id: this.next++, prompt, engine: '', steps: [], texts: [], error: null, done: false };
    this.turns = [turn, ...this.turns];
    try {
      await api.assistantAsk(prompt, turn.id);
    } catch (e) {
      const t = this.turns.find((x) => x.id === turn.id)!;
      t.error = String(e);
      t.done = true;
    }
  }

  async reset() {
    await api.assistantReset();
    this.turns = [];
  }
}

export const assistant = new Assistant();

/** What a step is doing, for the progress line. */
export function stepLabel(s: Step): string {
  const i = s.input ?? {};
  switch (s.tool) {
    case 'listening_profile': return 'Reading your listening history';
    case 'search_library': return `Searching your library for “${i.query ?? ''}”`;
    case 'search_youtube_music': return `Searching YouTube Music for “${i.query ?? ''}”`;
    case 'youtube_artist': return `Looking up ${i.name ?? 'an artist'}`;
    case 'youtube_album': return 'Opening an album';
    case 'list_playlists': return 'Checking your playlists';
    case 'create_playlist': return `Making “${i.name ?? 'a playlist'}”`;
    case 'add_to_playlist': return 'Adding to the playlist';
    case 'library_issues': return 'Checking your library';
    case 'find_album_art': return 'Looking for album art';
    case 'set_album_art': return 'Saving a cover';
    case 'propose_cleanup': return `Suggesting fixes: ${i.title ?? ''}`;
    case 'play': return 'Starting playback';
    case 'now_playing': return 'Checking what’s playing';
    default: return s.tool;
  }
}
