import type { CommandError } from "../api";

export type CommandResult<T> = { status: "ok"; data: T } | { status: "error"; error: CommandError };

/** Field errors keyed by the backend's field names (`identity.name`, `goals[0].priority`). */
export type FieldErrors = Record<string, string>;

/** Maps a backend field path to the wizard field that shows it. */
export function wizardField(field: string): string {
  return field
    .replace(/^identity\./, "")
    .replace(/^personality\.big_five\./, "big_five.")
    .replace(/^personality\./, "")
    .replace(/^motivation\.goals/, "goals")
    .replace(/^meta\.mind\./, "mind.");
}

/** Plain message for an unexpected failure; never "Oops". */
export function describe(error: CommandError): string {
  return error.message.charAt(0).toUpperCase() + error.message.slice(1) + ".";
}
