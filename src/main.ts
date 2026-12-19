import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import MiniPlayer from './components/MiniPlayer.svelte';

// The MiniPlayer window loads the same page with #mini.
const mini = location.hash === '#mini';
if (mini) document.documentElement.classList.add('mini-window');
const app = mount(mini ? MiniPlayer : App, { target: document.getElementById('app')! });

export default app;
