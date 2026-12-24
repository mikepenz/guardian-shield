import { mount } from 'svelte';
import './app.css';
import { useAccent } from './lib/accent.svelte';
import App from './App.svelte';
import Menu from './Menu.svelte';

useAccent();
const dark = matchMedia('(prefers-color-scheme: dark)');
const theme = () => document.documentElement.toggleAttribute('data-dark', dark.matches);
dark.addEventListener('change', theme);
theme();
// In the app, macOS draws frosted glass behind the page. A browser has nothing there.
document.documentElement.toggleAttribute('data-glass', '__TAURI_INTERNALS__' in window);

const menu = location.hash === '#menu';
document.documentElement.toggleAttribute('data-menu', menu);
mount(menu ? Menu : App, { target: document.getElementById('app')! });
