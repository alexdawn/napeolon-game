// AI presets for the new-game form. A preset is a spec string in the arena's
// `kind:key=value,...` syntax; MCTS presets take the think-time cap (time_ms).

export const DEFAULT_TIME_MS = 300;

export const PRESETS = [
  { id: 'greedy', label: 'Greedy', spec: () => 'greedy' },
  { id: 'wolf', label: 'Wolf', spec: () => 'wolf' },
  { id: 'hahn-best', label: 'Hahn (best: supply=border, attack=high, reinforce=border)', spec: () => 'hahn:supply=border,attack=high,reinforce=border' },
  { id: 'hahn', label: 'Hahn (default)', spec: () => 'hahn' },
  { id: 'mcts-strong', label: 'MCTS strong (puct, greedy rollouts, learned eval)', spec: (t) => `mcts:selection=puct,rollout_policy=greedy,eval=learned,time_ms=${t}` },
  { id: 'mcts', label: 'MCTS (default settings)', spec: (t) => `mcts:time_ms=${t}` },
  { id: 'aggressive', label: 'Aggressive (baseline)', spec: () => 'aggressive' },
  { id: 'passive', label: 'Passive (baseline)', spec: () => 'passive' },
  { id: 'random', label: 'Random (baseline)', spec: () => 'random' },
];

export function presetSpec(id, timeMs = DEFAULT_TIME_MS) {
  const p = PRESETS.find((x) => x.id === id);
  return p ? p.spec(timeMs) : null;
}

/** The preset whose spec equals `spec` at this think time, or 'custom'. */
export function matchPreset(spec, timeMs = DEFAULT_TIME_MS) {
  const s = String(spec || '').trim();
  const p = PRESETS.find((x) => x.spec(timeMs) === s);
  return p ? p.id : 'custom';
}

/** Does this preset depend on the think time? */
export function usesTime(id) {
  return presetSpec(id, 1) !== presetSpec(id, 2);
}
