export const generationDelays = [500, 1000, 2000, 3000];

export function generationChoice(value) {
  const debounceMs = generationDelays.find(ms => String(ms) === value);
  return { enabled: debounceMs !== undefined, debounceMs: debounceMs ?? 1000 };
}
