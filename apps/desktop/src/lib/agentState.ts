const labels = new Map([
  ["born", "Born, not yet awake"],
  ["awake", "Awake"],
  ["paused", "Paused"],
  ["asleep", "Asleep"],
  ["retired", "Retired"],
]);

export function stateLabel(state: string): string {
  return labels.get(state) ?? state;
}
