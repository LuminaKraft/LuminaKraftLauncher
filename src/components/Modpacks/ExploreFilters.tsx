import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import type { Modpack } from '../../types/launcher';

export interface ExploreFilterState {
  categories: string[];
  loaders: string[];
  minecraftVersion: string;
}

export const EMPTY_EXPLORE_FILTERS: ExploreFilterState = { categories: [], loaders: [], minecraftVersion: '' };

export const CATEGORY_KEYS = ['official', 'partner', 'community'] as const;

/** A modpack without a category is a community one (same rule as the list sections). */
export function modpackMatchesFilters(modpack: Modpack, filters: ExploreFilterState): boolean {
  const category = modpack.category || 'community';
  if (filters.categories.length > 0 && !filters.categories.includes(category)) return false;
  if (filters.loaders.length > 0 && !filters.loaders.includes(modpack.modloader)) return false;
  if (filters.minecraftVersion && modpack.minecraftVersion !== filters.minecraftVersion) return false;
  return true;
}

interface ExploreFiltersProps {
  modpacks: Modpack[];
  filters: ExploreFilterState;
  onChange: (_filters: ExploreFilterState) => void;
}

const toggle = (list: string[], value: string) =>
  list.includes(value) ? list.filter(v => v !== value) : [...list, value];

/** Side column on a wide window, a wrapping row above the list on a normal one. */
export function ExploreFilters({ modpacks, filters, onChange }: ExploreFiltersProps) {
  const { t } = useTranslation();

  const loaders = useMemo(
    () => [...new Set(modpacks.map(m => m.modloader).filter(Boolean))].sort(),
    [modpacks],
  );
  const versions = useMemo(
    () => [...new Set(modpacks.map(m => m.minecraftVersion).filter(Boolean))].sort().reverse(),
    [modpacks],
  );
  const hasFilters = filters.categories.length > 0 || filters.loaders.length > 0 || filters.minecraftVersion !== '';

  const checkbox = (id: string, label: string, checked: boolean, onToggle: () => void) => (
    <label key={id} className="flex cursor-pointer items-center gap-2 text-sm text-fg-secondary hover:text-fg">
      <input type="checkbox" checked={checked} onChange={onToggle} className="h-4 w-4 rounded border-line-strong accent-lumina-600" />
      <span className="capitalize">{label}</span>
    </label>
  );

  return (
    <aside
      aria-label={t('modpacks.filters.title')}
      className="mb-6 flex flex-wrap items-start gap-x-8 gap-y-4 xl:sticky xl:top-0 xl:mb-0 xl:w-56 xl:flex-shrink-0 xl:flex-col xl:gap-5"
    >
      <fieldset className="space-y-2">
        <legend className="mb-2 text-xs font-medium uppercase tracking-wider text-fg-muted">{t('modpacks.filters.category')}</legend>
        {CATEGORY_KEYS.map(key => checkbox(
          key, t(`modpacks.category.${key}`), filters.categories.includes(key),
          () => onChange({ ...filters, categories: toggle(filters.categories, key) }),
        ))}
      </fieldset>

      {loaders.length > 0 && (
        <fieldset className="space-y-2">
          <legend className="mb-2 text-xs font-medium uppercase tracking-wider text-fg-muted">{t('modpacks.filters.loader')}</legend>
          {loaders.map(loader => checkbox(
            loader, loader, filters.loaders.includes(loader),
            () => onChange({ ...filters, loaders: toggle(filters.loaders, loader) }),
          ))}
        </fieldset>
      )}

      {versions.length > 0 && (
        <div>
          <label htmlFor="explore-mc-version" className="mb-2 block text-xs font-medium uppercase tracking-wider text-fg-muted">
            {t('modpacks.filters.minecraft')}
          </label>
          <select
            id="explore-mc-version"
            value={filters.minecraftVersion}
            onChange={(e) => onChange({ ...filters, minecraftVersion: e.target.value })}
            className="input-field w-full"
          >
            <option value="">{t('modpacks.filters.allVersions')}</option>
            {versions.map(v => <option key={v} value={v}>{v}</option>)}
          </select>
        </div>
      )}

      {hasFilters && (
        <button type="button" onClick={() => onChange(EMPTY_EXPLORE_FILTERS)} className="text-sm text-accent hover:underline">
          {t('modpacks.filters.clear')}
        </button>
      )}
    </aside>
  );
}

export default ExploreFilters;
