import { invoke } from '@tauri-apps/api/core';

/** Images from here are kept on disk by the launcher (see image_cache.rs) */
const CACHEABLE_PREFIX = 'https://cdn.luminakraft.com/';

const resolved = new Map<string, string>();
const pending = new Map<string, Promise<string>>();

export function isRemoteImage(url: string): boolean {
  return /^https?:\/\//i.test(url);
}

/** The `src` to show for an image already loaded this session */
export function loadedImage(url: string): string | undefined {
  return resolved.get(url);
}

function preload(url: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(url);
    image.onerror = () => reject(new Error(`image failed: ${url}`));
    image.src = url;
  });
}

async function fetchImage(url: string): Promise<string> {
  const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
  if (inTauri && url.startsWith(CACHEABLE_PREFIX)) {
    try {
      return await invoke<string>('get_cached_image', { url });
    } catch {
      // Not cacheable (e.g. SVG) or the download failed: the WebView may still manage
    }
  }
  return preload(url);
}

/** Resolves to a `src` that is ready to paint; rejects when the image cannot be had right now */
export function loadImage(url: string): Promise<string> {
  const ready = resolved.get(url);
  if (ready) return Promise.resolve(ready);
  let task = pending.get(url);
  if (!task) {
    task = fetchImage(url)
      .then(src => {
        resolved.set(url, src);
        return src;
      })
      .finally(() => pending.delete(url));
    pending.set(url, task);
  }
  return task;
}
