import { useEffect, useState } from 'react';
import { CATALOG_UPDATED_EVENT } from '../services/catalogEvents';
import { isRemoteImage, loadImage, loadedImage } from '../utils/remoteImage';

const RETRY_DELAYS_MS = [5_000, 15_000, 45_000, 60_000];

/**
 * The `src` for an image, or undefined while it is not available. A remote image
 * that fails is tried again (with growing pauses, and as soon as the connection or
 * the window comes back), so one bad moment does not leave it broken until restart.
 */
export function useRemoteImage(url: string | null | undefined): string | undefined {
  const remote = !!url && isRemoteImage(url);
  const [loaded, setLoaded] = useState<{ url: string; src: string } | null>(null);

  useEffect(() => {
    if (!url || !isRemoteImage(url) || loadedImage(url)) return;
    let stopped = false;
    let loading = false;
    let failures = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const stopRetrying = () => {
      clearTimeout(timer);
      window.removeEventListener('online', attempt);
      window.removeEventListener('focus', attempt);
      window.removeEventListener(CATALOG_UPDATED_EVENT, attempt);
    };
    function attempt() {
      if (stopped || loading) return;
      loading = true;
      clearTimeout(timer);
      loadImage(url!).then(
        src => {
          if (stopped) return;
          stopRetrying();
          setLoaded({ url: url!, src });
        },
        () => {
          loading = false;
          if (stopped) return;
          timer = setTimeout(attempt, RETRY_DELAYS_MS[Math.min(failures++, RETRY_DELAYS_MS.length - 1)]);
        },
      );
    }

    window.addEventListener('online', attempt);
    window.addEventListener('focus', attempt);
    window.addEventListener(CATALOG_UPDATED_EVENT, attempt);
    attempt();
    return () => {
      stopped = true;
      stopRetrying();
    };
  }, [url]);

  if (!url) return undefined;
  if (!remote) return url;
  return loadedImage(url) ?? (loaded?.url === url ? loaded.src : undefined);
}
