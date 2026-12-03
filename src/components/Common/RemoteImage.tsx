import React from 'react';
import { useRemoteImage } from '../../hooks/useRemoteImage';

type RemoteImageProps = Omit<React.ImgHTMLAttributes<HTMLImageElement>, 'src'> & {
  src: string | null | undefined;
  /** Shown while the image is loading or cannot be loaded */
  fallback?: React.ReactNode;
};

export function RemoteImage({ src, fallback = null, alt = '', ...props }: RemoteImageProps) {
  const ready = useRemoteImage(src);
  return ready ? <img src={ready} alt={alt} {...props} /> : <>{fallback}</>;
}
