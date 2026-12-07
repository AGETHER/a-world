// Mirrors aworld_core::soul::limits (A_SOUL_SPEC §2.6). The backend checks again; these give
// immediate, field-level feedback in the wizard.
export const LIMITS = {
  name: 40,
  bio: 500,
  avatar: 16,
  values: 5,
  value: 40,
  style: 200,
  goals: 3,
  goalText: 300,
  model: 100,
} as const;

/** Length in Unicode characters, as the backend counts. */
export function chars(text: string): number {
  return [...text].length;
}
