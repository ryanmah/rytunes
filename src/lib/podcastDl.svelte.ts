// Live podcast download state, shared by every episode row.
import { api, events, type PodcastEpisode } from './api';

type Live = { state: 'queued' | 'downloading' | 'failed'; done: number; total: number; error?: string | null };

class PodcastDownloads {
  live = $state<Record<number, Live>>({});
  /** Bumped when a download finishes or is removed, so pages can reload. */
  version = $state(0);

  constructor() {
    events.podcastDownload((e) => {
      if (e.state === 'done') {
        delete this.live[e.id];
        this.version++;
      } else {
        this.live[e.id] = { state: e.state, done: e.done, total: e.total, error: e.error };
      }
    });
    events.podcastsChanged(() => this.version++);
    api.podcastDownloads().then((d) => { for (const id of d.queued) this.live[id] = { state: 'queued', done: 0, total: 0 }; }).catch(() => {});
  }

  status(ep: PodcastEpisode): 'saved' | 'queued' | 'downloading' | 'failed' | 'none' {
    const l = this.live[ep.id];
    if (l) return l.state;
    return ep.downloadPath ? 'saved' : 'none';
  }
  percent(id: number) {
    const l = this.live[id];
    return l && l.total ? Math.round((l.done / l.total) * 100) : 0;
  }
  async download(ids: number[]) {
    for (const id of ids) this.live[id] = { state: 'queued', done: 0, total: 0 };
    await api.podcastDownload(ids);
  }
  async remove(ids: number[]) {
    await api.podcastRemoveDownload(ids);
    for (const id of ids) delete this.live[id];
    this.version++;
  }
}

export const podcastDl = new PodcastDownloads();

