// External links: open in the browser, and a right-click menu to open or
// copy the address. Every button that leads outside ryTunes goes through here.
import { openUrl } from '@tauri-apps/plugin-opener';
import { app } from './app.svelte';
import type { MenuItem } from './app.svelte';

const ok = (url: string) => /^(https?:|mailto:)/i.test(url);

export async function openLink(url: string) {
  if (!ok(url)) return;
  try {
    await openUrl(url);
  } catch (e) {
    app.notify(`Couldn't open the browser: ${e}`);
  }
}

export async function copyLink(url: string) {
  try {
    await navigator.clipboard.writeText(url);
    app.notify('Link copied');
  } catch {
    app.notify("Couldn't copy the link");
  }
}

export const linkItems = (url: string, label = 'Open in browser'): MenuItem[] => [
  { label, action: () => openLink(url) },
  { label: 'Copy link', action: () => copyLink(url) },
];

/** `use:link={url}`: click opens the link, right-click offers Open / Copy link. */
export function link(node: HTMLElement, url: string) {
  let current = url;
  const click = (e: MouseEvent) => { e.preventDefault(); e.stopPropagation(); openLink(current); };
  const menu = (e: MouseEvent) => { e.preventDefault(); e.stopPropagation(); app.openMenu(e, linkItems(current)); };
  node.addEventListener('click', click);
  node.addEventListener('contextmenu', menu);
  if (!node.title) node.title = current;
  return {
    update(u: string) { current = u; },
    destroy() { node.removeEventListener('click', click); node.removeEventListener('contextmenu', menu); },
  };
}
