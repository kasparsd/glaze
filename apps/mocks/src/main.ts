import { mount } from 'svelte';
import Gallery from './gallery/Gallery.svelte';
import './lib/tokens/index.css';
import './gallery/gallery.css';

mount(Gallery, { target: document.getElementById('app')! });
