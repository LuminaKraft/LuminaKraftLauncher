import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronDown, ChevronRight, File as FileIcon, Folder, ShieldAlert, ShieldCheck, Loader2, X } from 'lucide-react';
import { openExternal, privacyPolicyUrl } from '../../utils/openExternal';
import { buildTree, checkState, leafIndexes, type DroppedFile, type TreeNode } from '../../utils/droppedFiles';
import { scanFile, hasVirusTotalKey, saveVirusTotalKey, clearVirusTotalKey, type ScanStatus, type VtErrorCode } from '../../utils/virusTotal';

export interface ScanState { status: ScanStatus; error?: VtErrorCode }
export type ScanMap = Record<string, ScanState>; // keyed by DroppedFile.path

interface Props {
  files: DroppedFile[];
  onFilesChange: (_files: DroppedFile[]) => void;
  scans: ScanMap;
  onScansChange: (_update: (_prev: ScanMap) => ScanMap) => void;
  protectedMode: boolean;
  /** Whether a base ZIP is loaded; otherwise the selection can become the modpack */
  hasArchive: boolean;
  onCreateZip: () => void;
  onClear: () => void;
}

const STATUS_STYLE: Record<ScanStatus | 'skipped', string> = {
  pending: 'bg-surface-raised text-fg-muted',
  scanning: 'bg-blue-900/30 text-accent',
  clean: 'bg-green-900/30 text-green-400',
  suspicious: 'bg-yellow-900/30 text-yellow-400',
  blocked: 'bg-red-900/30 text-red-400',
  error: 'bg-red-900/30 text-red-400',
  skipped: 'bg-surface-raised text-fg-muted',
};

function Check({ state, onChange, disabled }: { state: 'all' | 'some' | 'none'; onChange: () => void; disabled?: boolean }) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => { if (ref.current) ref.current.indeterminate = state === 'some'; }, [state]);
  return (
    <input ref={ref} type="checkbox" checked={state === 'all'} disabled={disabled} onChange={onChange}
      className="w-4 h-4 accent-blue-500 flex-shrink-0 disabled:opacity-40" />
  );
}

const CONSENT_KEY = 'luminakraft:vt-privacy-accepted';
const readConsent = () => { try { return localStorage.getItem(CONSENT_KEY) === '1'; } catch { return false; } };

export default function DroppedFilesPanel({ files, onFilesChange, scans, onScansChange, protectedMode, hasArchive, onCreateZip, onClear }: Props) {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState<Set<string>>(() => new Set());
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [keyInput, setKeyInput] = useState('');
  // Nothing is sent to VirusTotal until the player has read the privacy notice once
  const [consented, setConsented] = useState(readConsent);
  const accept = () => { try { localStorage.setItem(CONSENT_KEY, '1'); } catch { /* still accepted for this session */ } setConsented(true); };
  const queue = useRef<Promise<void>>(Promise.resolve());
  const started = useRef<Set<string>>(new Set());
  const tree = useMemo(() => buildTree(files), [files]);

  useEffect(() => { hasVirusTotalKey().then(setHasKey); }, []);

  const setScan = useCallback((path: string, s: ScanState) => onScansChange((prev) => ({ ...prev, [path]: s })), [onScansChange]);

  // Scans run one at a time: the free VirusTotal key allows only 4 requests per minute
  const scan = useCallback((targets: DroppedFile[]) => {
    for (const f of targets) {
      setScan(f.path, { status: 'pending' });
      const removed = () => !filesRef.current.some((x) => x.path === f.path);
      queue.current = queue.current.then(async () => {
        if (removed()) return; // dropped from the list while waiting its turn: spend no quota on it
        const outcome = await scanFile(f.file, () => setScan(f.path, { status: 'scanning' }), removed);
        if (removed()) return;
        setScan(f.path, { status: outcome.status, error: outcome.error });
        // A blocked file can never be included
        if (outcome.status === 'blocked') onFilesChange(filesRef.current.map((x) => (x.path === f.path ? { ...x, selected: false } : x)));
      });
    }
  }, [setScan, onFilesChange]);

  const filesRef = useRef(files);
  filesRef.current = files;

  // Protected mode: scan every new file right away
  useEffect(() => {
    if (!protectedMode || !consented || hasKey === false) return;
    if (hasKey === null) return;
    // Forget removed files, so dropping the same file again is scanned again
    const present = new Set(files.map((f) => f.path));
    started.current.forEach((p) => { if (!present.has(p)) started.current.delete(p); });
    const fresh = files.filter((f) => !started.current.has(f.path));
    fresh.forEach((f) => started.current.add(f.path));
    if (fresh.length) scan(fresh);
  }, [files, protectedMode, consented, hasKey, scan]);

  const toggle = (node: TreeNode) => {
    // Blocked files can never be included, so they do not count when deciding the direction
    const leaves = leafIndexes(node).filter((i) => scans[files[i].path]?.status !== 'blocked');
    const turnOn = !leaves.every((i) => files[i].selected);
    onFilesChange(files.map((f, i) => (leaves.includes(i) ? { ...f, selected: turnOn } : f)));
  };

  const saveKey = async () => {
    if (!keyInput.trim()) return;
    await saveVirusTotalKey(keyInput);
    setKeyInput('');
    setHasKey(true);
    started.current.clear();
  };

  const selectedCount = files.filter((f) => f.selected).length;

  const renderNode = (node: TreeNode, depth: number) => {
    const isLeaf = node.fileIndex !== undefined;
    const file = isLeaf ? files[node.fileIndex!] : null;
    const scanState: ScanState | undefined = file ? scans[file.path] : undefined;
    const status: ScanStatus | 'skipped' = scanState?.status ?? 'skipped';
    const blocked = status === 'blocked';
    const expanded = open.has(node.path);
    return (
      <div key={node.path}>
        <div className="flex items-center gap-2 py-1 pr-2 hover:bg-surface-raised/60 rounded" style={{ paddingLeft: `${depth * 1.25}rem` }}>
          {isLeaf ? <span className="w-4 flex-shrink-0" /> : (
            <button type="button" onClick={() => setOpen((s) => { const n = new Set(s); if (n.has(node.path)) n.delete(node.path); else n.add(node.path); return n; })}
              className="text-fg-muted flex-shrink-0">
              {expanded ? <ChevronDown className="w-4 h-4" /> : <ChevronRight className="w-4 h-4" />}
            </button>
          )}
          <Check state={checkState(node, files)} onChange={() => toggle(node)} disabled={blocked} />
          {isLeaf ? <FileIcon className="w-4 h-4 text-fg-muted flex-shrink-0" /> : <Folder className="w-4 h-4 text-accent flex-shrink-0" />}
          <span className="text-sm text-fg truncate min-w-0 flex-1" title={node.path}>{node.name}</span>
          {file && <span className="text-xs text-fg-muted flex-shrink-0">{`${(file.file.size / 1024 / 1024).toFixed(2)} MB`}</span>}
          {file && (protectedMode || scanState) && (
            <span className={`text-xs px-1.5 py-0.5 rounded flex items-center gap-1 flex-shrink-0 ${STATUS_STYLE[status]}`}
              title={scanState?.error ? t(`publishModpack.droppedFiles.errors.${scanState.error}`) : undefined}>
              {status === 'scanning' && <Loader2 className="w-3 h-3 animate-spin" />}
              {t(`publishModpack.droppedFiles.status.${status}`)}
            </span>
          )}
          {file && status === 'error' && (
            <button type="button" disabled={!consented} onClick={() => scan([file])} className="text-xs text-accent hover:underline flex-shrink-0">
              {t('publishModpack.droppedFiles.scanAgain')}
            </button>
          )}
        </div>
        {!isLeaf && expanded && node.children.map((c) => renderNode(c, depth + 1))}
      </div>
    );
  };

  const firstError = Object.values(scans).find((s) => s.error)?.error;

  return (
    <div className="bg-surface rounded-lg p-4 shadow-md" role="region" aria-label={t('publishModpack.droppedFiles.title')}>
      <div className="flex items-center justify-between gap-3 flex-wrap mb-2">
        <h3 className="text-base font-semibold text-fg">{t('publishModpack.droppedFiles.title')}</h3>
        <div className="flex items-center gap-3 text-xs text-fg-muted">
          <span>{t('publishModpack.droppedFiles.selected', { count: selectedCount, total: files.length })}</span>
          <button type="button" onClick={onClear} className="flex items-center gap-1 hover:text-red-400">
            <X className="w-3.5 h-3.5" />{t('publishModpack.droppedFiles.remove')}
          </button>
        </div>
      </div>

      <div className={`flex items-start gap-2 text-xs rounded-lg p-2 mb-3 ${protectedMode ? 'bg-green-900/20 text-green-300' : 'bg-yellow-900/20 text-yellow-300'}`}>
        {protectedMode ? <ShieldCheck className="w-4 h-4 flex-shrink-0" /> : <ShieldAlert className="w-4 h-4 flex-shrink-0" />}
        <span>{t(protectedMode ? 'publishModpack.droppedFiles.protectedNotice' : 'publishModpack.droppedFiles.openNotice')}</span>
      </div>

      <div className="max-h-[min(20rem,40vh)] overflow-y-auto border border-line rounded-lg p-1">
        {tree.map((n) => renderNode(n, 0))}
      </div>

      {firstError && <p className="text-xs text-red-400 mt-2">{t(`publishModpack.droppedFiles.errors.${firstError}`)}</p>}

      <div className="flex items-center gap-2 flex-wrap mt-3">
        {!protectedMode && (
          <button type="button" disabled={selectedCount === 0 || hasKey === false || !consented}
            onClick={() => scan(files.filter((f) => f.selected))}
            className="px-3 py-1.5 text-sm rounded-lg bg-surface-raised border border-line-strong text-fg hover:border-blue-500 disabled:opacity-40">
            {t('publishModpack.droppedFiles.scanSelected')}
          </button>
        )}
        {!hasArchive && (
          <button type="button" disabled={selectedCount === 0} onClick={onCreateZip}
            className="px-3 py-1.5 text-sm rounded-lg bg-blue-600 text-white hover:bg-blue-500 disabled:opacity-40">
            {t('publishModpack.droppedFiles.createZip')}
          </button>
        )}
        {hasArchive && <span className="text-xs text-fg-muted">{t('publishModpack.droppedFiles.addToPack')}</span>}
      </div>

      <div className="mt-3 border-t border-line pt-3">
        <label className="text-xs font-medium text-fg-secondary">{t('publishModpack.droppedFiles.key.label')}</label>
        {/* Always shown, so it is read before any file can be sent to VirusTotal */}
        <p role="note" className="flex items-start gap-2 text-xs rounded-lg p-2 mt-1 bg-yellow-900/20 text-yellow-300">
          <ShieldAlert className="w-4 h-4 flex-shrink-0" />
          <span className="flex-1">
            {t('publishModpack.droppedFiles.key.privacy')}{' '}
            <button type="button" className="underline hover:text-yellow-100"
              onClick={() => openExternal(privacyPolicyUrl(i18n.language)).catch((e) => console.error('Failed to open URL:', e))}>
              {t('publishModpack.droppedFiles.key.privacyLink')}
            </button>
          </span>
          {!consented && (
            <button type="button" onClick={accept} className="px-2 py-1 rounded bg-yellow-700/40 text-yellow-100 hover:bg-yellow-700/60 flex-shrink-0">
              {t('publishModpack.droppedFiles.key.privacyAccept')}
            </button>
          )}
        </p>
        {hasKey ? (
          <div className="flex items-center gap-3 mt-1 text-xs text-green-400">
            {t('publishModpack.droppedFiles.key.saved')}
            <button type="button" className="text-fg-muted hover:text-red-400"
              onClick={async () => { await clearVirusTotalKey(); setHasKey(false); }}>
              {t('publishModpack.droppedFiles.key.remove')}
            </button>
          </div>
        ) : (
          <div className="flex gap-2 mt-1">
            <input type="password" autoComplete="off" value={keyInput} onChange={(e) => setKeyInput(e.target.value)}
              placeholder={t('publishModpack.droppedFiles.key.placeholder')}
              className="flex-1 min-w-0 px-3 py-1.5 text-sm rounded-lg bg-surface-raised border border-line-strong text-fg" />
            <button type="button" onClick={saveKey} className="px-3 py-1.5 text-sm rounded-lg bg-surface-raised border border-line-strong text-fg hover:border-blue-500">
              {t('publishModpack.droppedFiles.key.save')}
            </button>
          </div>
        )}
        <p className="text-xs text-fg-muted mt-1">{t('publishModpack.droppedFiles.key.help')}</p>
      </div>
    </div>
  );
}
