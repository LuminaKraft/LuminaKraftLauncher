/** What the Rust side hid from a log before it was copied or shared (see share_log.rs) */
export interface RedactionCounts {
  tokens: number;
  ips: number;
  emails: number;
  paths: number;
}

type Translate = (_key: string, _options?: Record<string, unknown>) => string;

const ORDER: (keyof RedactionCounts)[] = ['tokens', 'ips', 'emails', 'paths'];

/**
 * "2 tokens, 1 IP and 3 user paths" in the active language, or null when nothing was hidden.
 */
export function formatHiddenList(counts: RedactionCounts | null | undefined, t: Translate, language: string): string | null {
  if (!counts) return null;
  const parts = ORDER
    .filter((kind) => (counts[kind] ?? 0) > 0)
    .map((kind) => t(`shareLog.count.${kind}`, { count: counts[kind] }));
  if (parts.length === 0) return null;
  // Intl.ListFormat is ES2021; the project's TS lib is older, so it is looked up at runtime
  const ListFormat = (Intl as unknown as { ListFormat?: ListFormatConstructor }).ListFormat;
  try {
    if (ListFormat) {
      return new ListFormat(language, { style: 'long', type: 'conjunction' }).format(parts);
    }
  } catch {
    // Unknown locale: fall through to the plain list
  }
  return parts.join(', ');
}

type ListFormatConstructor = new (
  _locale: string,
  _options: { style: 'long'; type: 'conjunction' },
) => { format: (_list: string[]) => string };
