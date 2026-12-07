// Character Workshop (CHW-3): keep the look in progress on this device between app starts.
// The look is stored in the webview's local storage as a small versioned record. It holds
// option ids only — no soul data, no secrets — and never leaves the device.

import { CATEGORIES, DEFAULT_LOOK, OPTIONS, type CategoryId, type Look } from "./workshop";

export const LOOK_STORAGE_KEY = "aworld.workshop-look";
/**
 * Prefix of the keys a record this version cannot read is copied to before it can be
 * overwritten. Each backup gets its own key, so an older backup is never replaced.
 */
export const LOOK_BACKUP_KEY = "aworld.workshop-look.backup";
export const LOOK_SCHEMA_VERSION = 1;

/** The record as it is written to storage. */
export interface StoredLook {
  version: number;
  /** Category id to option id. May hold categories this version does not know. */
  look: Record<string, unknown>;
}

export interface LoadedLook {
  /** A complete, valid look: every category has an option that exists. */
  look: Look;
  /**
   * Entries of the stored record for categories this version does not know (written by a
   * newer version). They are written back unchanged, so a downgrade does not lose them.
   */
  extra: Record<string, unknown>;
  /** Known categories whose stored option no longer exists and fell back to the default. */
  fellBack: CategoryId[];
  /**
   * False when the stored record could not be read and could not be backed up either. The
   * record must then not be overwritten, so the look lasts for this session only.
   */
  writable: boolean;
}

const KNOWN = new Set<string>(CATEGORIES.map(({ id }) => id));

function fresh(): LoadedLook {
  return { look: { ...DEFAULT_LOOK }, extra: {}, fellBack: [], writable: true };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * Turns a stored record into a valid look. Returns `null` when the record is not a look at
 * all. Unknown or removed option ids fall back to the category default, one category at a
 * time, so one bad entry never throws away the rest of the look.
 */
export function parseLook(raw: unknown): LoadedLook | null {
  if (!isRecord(raw) || typeof raw.version !== "number" || !isRecord(raw.look)) return null;
  const loaded = fresh();
  for (const [key, value] of Object.entries(raw.look)) {
    if (!KNOWN.has(key)) {
      loaded.extra[key] = value;
      continue;
    }
    if (typeof value !== "string") continue;
    const category = key as CategoryId;
    if (OPTIONS[category].some((o) => o.id === value)) loaded.look[category] = value;
    else loaded.fellBack.push(category);
  }
  return loaded;
}

/** The record written for `look`, keeping the entries of newer versions in `extra`. */
export function toStoredLook(look: Look, extra: Record<string, unknown> = {}): StoredLook {
  const entries: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(extra)) if (!KNOWN.has(key)) entries[key] = value;
  for (const { id } of CATEGORIES) entries[id] = look[id];
  return { version: LOOK_SCHEMA_VERSION, look: entries };
}

function safeStorage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** Copies `text` to a new backup key. Returns false when it could not be written. */
function backUp(storage: Storage, text: string): boolean {
  try {
    let key = `${LOOK_BACKUP_KEY}.${Date.now()}`;
    for (let n = 1; storage.getItem(key) !== null; n++)
      key = `${LOOK_BACKUP_KEY}.${Date.now()}-${n}`;
    storage.setItem(key, text);
    return storage.getItem(key) === text;
  } catch {
    return false;
  }
}

/**
 * Loads the saved look, or the default look when nothing is saved. A record that cannot be
 * read (damaged, or written by a newer schema version) is copied to a new backup key first,
 * so the user's data is never deleted by an error. If that copy fails, the result is not
 * `writable` and the record is left alone.
 */
export function loadLook(storage: Storage | null = safeStorage()): LoadedLook {
  if (!storage) return fresh();
  let text: string | null;
  try {
    text = storage.getItem(LOOK_STORAGE_KEY);
  } catch {
    return fresh();
  }
  if (!text) return fresh();

  let parsed: LoadedLook | null;
  let version: unknown;
  try {
    const raw: unknown = JSON.parse(text);
    parsed = parseLook(raw);
    version = isRecord(raw) ? raw.version : undefined;
  } catch {
    parsed = null;
  }
  const loaded = parsed ?? fresh();
  if (!parsed || version !== LOOK_SCHEMA_VERSION) loaded.writable = backUp(storage, text);
  return loaded;
}

/** Saves the look. Returns false when the storage is unavailable or full. */
export function saveLook(
  look: Look,
  extra: Record<string, unknown> = {},
  storage: Storage | null = safeStorage(),
): boolean {
  if (!storage) return false;
  try {
    storage.setItem(LOOK_STORAGE_KEY, JSON.stringify(toStoredLook(look, extra)));
    return true;
  } catch {
    return false;
  }
}
