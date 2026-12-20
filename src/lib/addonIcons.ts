// Icons an addon can name in its manifest ("lucide:<name>").
import {
  RadioTower, Radio, Podcast, Music, Music2, Globe, Mic, Headphones, Disc3, Tv, Waves, Sparkles, Library,
  AudioLines, Guitar, Piano, Drum, Speaker, Satellite, Rss, Cloud, Puzzle, Star, Heart, Flame, Moon, Sun, HardDrive, Cpu,
} from 'lucide-svelte';

const icons: Record<string, typeof Puzzle> = {
  'radio-tower': RadioTower, radio: Radio, podcast: Podcast, music: Music, 'music-2': Music2, globe: Globe, mic: Mic,
  headphones: Headphones, disc: Disc3, 'disc-3': Disc3, tv: Tv, waves: Waves, sparkles: Sparkles, library: Library,
  'audio-lines': AudioLines, guitar: Guitar, piano: Piano, drum: Drum, speaker: Speaker, satellite: Satellite, rss: Rss,
  cloud: Cloud, puzzle: Puzzle, star: Star, heart: Heart, flame: Flame, moon: Moon, sun: Sun, 'hard-drive': HardDrive, cpu: Cpu,
};

/** A lucide component for "lucide:<name>" icons, else null (an image address, or unknown → Puzzle). */
export function addonIcon(icon: string): typeof Puzzle | null {
  if (icon.startsWith('https://') || icon.startsWith('http://')) return null;
  return icons[icon.replace(/^lucide:/, '')] ?? Puzzle;
}
export function addonIconUrl(icon: string): string | null {
  return icon.startsWith('https://') || icon.startsWith('http://') ? icon : null;
}
