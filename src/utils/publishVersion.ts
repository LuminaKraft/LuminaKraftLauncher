/** What the catalog shows for a modpack, written before its new file is uploaded */
export interface PublishedState {
  version: string;
  /** Left out when the new file says nothing about RAM */
  recommendedRam?: number | null;
}

/** The upload may or may not have been registered: nothing may be undone on a guess */
export class UploadUnconfirmed extends Error {
  constructor() {
    super('The upload could not be confirmed');
  }
}

/** The file is registered, but the backend did not finish publishing it */
export class UploadPartial extends Error {
  constructor() {
    super('The upload is registered but publication did not finish');
  }
}

export type PublishVersionResult<T> =
  | { status: 'uploaded'; upload: T }
  /** Nothing was changed */
  | { status: 'not-started'; error: unknown }
  /** The upload failed; `reverted` or `revert-failed` says what the catalog shows now */
  | { status: 'reverted' | 'revert-failed'; error: unknown }
  /** The new version number stays: it is, or may be, published */
  | { status: 'partial' | 'unconfirmed'; error: unknown };

export interface PublishVersionSteps<T> {
  readCurrent: () => Promise<PublishedState>;
  save: (_state: PublishedState) => Promise<{ success: boolean; error?: string }>;
  upload: () => Promise<T>;
}

/**
 * The edge function creates the version entry from `modpacks.version`, so the number has to
 * be saved before the upload. If the upload then fails, the previous one is put back:
 * otherwise players were offered an update that had no file.
 */
export async function publishVersion<T>(steps: PublishVersionSteps<T>, next: PublishedState): Promise<PublishVersionResult<T>> {
  const save = async (state: PublishedState) => {
    const { success, error } = await steps.save(state);
    if (!success) throw new Error(error || 'Failed to update modpack');
  };

  let previous: PublishedState;
  try {
    previous = await steps.readCurrent();
  } catch (error) {
    return { status: 'not-started', error };
  }

  const revert = async (error: unknown): Promise<PublishVersionResult<T>> => {
    const restore: PublishedState = { version: previous.version };
    if (next.recommendedRam !== undefined) restore.recommendedRam = previous.recommendedRam ?? null;
    try {
      await save(restore);
      return { status: 'reverted', error };
    } catch (revertError) {
      console.error('Could not restore the previous version:', revertError);
      return { status: 'revert-failed', error };
    }
  };

  try {
    await save(next);
  } catch (error) {
    // The answer may have been lost after the write
    try {
      const { version } = await steps.readCurrent();
      return version === next.version ? revert(error) : { status: 'not-started', error };
    } catch {
      return { status: 'unconfirmed', error };
    }
  }

  try {
    return { status: 'uploaded', upload: await steps.upload() };
  } catch (error) {
    if (error instanceof UploadPartial) return { status: 'partial', error };
    if (error instanceof UploadUnconfirmed) return { status: 'unconfirmed', error };
    return revert(error);
  }
}
