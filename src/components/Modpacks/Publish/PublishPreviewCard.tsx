import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

interface PublishPreviewCardProps {
  name: string;
  shortDescription: string;
  minecraftVersion: string;
  modloader: string;
  modloaderVersion: string;
  logoFile: File | null;
  bannerFile: File | null;
}

function useObjectUrl(file: File | null): string | null {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!file) {
      setUrl(null);
      return;
    }
    const objectUrl = URL.createObjectURL(file);
    setUrl(objectUrl);
    return () => URL.revokeObjectURL(objectUrl);
  }, [file]);
  return url;
}

/** What the card will look like in Explore, updated while the form is filled in. */
export function PublishPreviewCard({
  name, shortDescription, minecraftVersion, modloader, modloaderVersion, logoFile, bannerFile,
}: PublishPreviewCardProps) {
  const { t } = useTranslation();
  const logoUrl = useObjectUrl(logoFile);
  const bannerUrl = useObjectUrl(bannerFile);

  return (
    <section aria-label={t('publishModpack.preview.title')}>
      <h2 className="mb-3 text-sm font-medium uppercase tracking-wider text-fg-muted">
        {t('publishModpack.preview.title')}
      </h2>
      <div className="card flex flex-col space-y-3">
        <div className="relative flex h-24 items-center justify-center overflow-hidden rounded-lg bg-gradient-to-br from-lumina-700 to-lumina-900 p-3">
          {bannerUrl && (
            <div
              className="absolute inset-0 bg-cover bg-center opacity-35"
              style={{ backgroundImage: `url(${bannerUrl})` }}
            />
          )}
          {bannerUrl && <div className="absolute inset-0 bg-black/40" />}
          {logoUrl ? (
            <img src={logoUrl} alt="" className="relative z-10 max-h-full max-w-full object-contain" />
          ) : (
            <span className="relative z-10 text-5xl font-bold text-fg opacity-20" aria-hidden="true">
              {(name || '?').charAt(0).toUpperCase()}
            </span>
          )}
        </div>
        <h3 className="truncate text-base font-semibold text-fg">{name || t('publishModpack.preview.noName')}</h3>
        <p className="line-clamp-2 min-h-[2.5rem] text-sm text-fg-secondary">{shortDescription}</p>
        <div className="flex flex-wrap items-center gap-2 text-xs text-fg-secondary">
          {minecraftVersion && <span className="badge badge-neutral">{`MC ${minecraftVersion}`}</span>}
          {modloader && (
            <span className="badge badge-neutral capitalize">{modloader} {modloaderVersion}</span>
          )}
        </div>
      </div>
    </section>
  );
}

export default PublishPreviewCard;
