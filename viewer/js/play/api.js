// Transport for the play page. Everything goes through this object, so another backend (e.g. a
// WASM build in a Web Worker) can be swapped in without touching the UI. Messages are the ones
// of crates/play/src/api.rs.

async function call(method, path, body) {
  const res = await fetch(path, {
    method,
    headers: body ? { 'Content-Type': 'application/json' } : {},
    body: body ? JSON.stringify(body) : undefined,
  });
  let data;
  try { data = await res.json(); } catch { data = { error: `${res.status} ${res.statusText}` }; }
  if (!res.ok && res.status !== 422) {
    const e = new Error(data.error || `${res.status} ${res.statusText}`);
    e.status = res.status;
    throw e;
  }
  return data;
}

export const httpApi = {
  /** {maps: [{file, id, name, territories, naval, ...}], agent_kinds, default_rules} */
  options: () => call('GET', '/api/options'),
  /** {ok, label, kind, config} or {ok: false, error} */
  validate: (spec) => call('POST', '/api/validate', { spec }),
  validateRules: (rules) => call('POST', '/api/validate_rules', { rules }),
  /** Start a game: {session, seats, log_file, lines, total, prompt, prompt_id, finished, error} or {error, field}. */
  newGame: (cfg) => call('POST', '/api/new', cfg),
  /** Submit an action: {accepted, rejected?, lines (since `since`), total, prompt, prompt_id, finished, error}. */
  action: (session, action, { seat, promptId, since }) =>
    call('POST', '/api/action', { session, action, seat, prompt_id: promptId, since }),
  /** Lines since `since` and the prompt; with `wait`, blocks until a human is prompted. */
  state: (session, since, wait = false) =>
    call('GET', `/api/state?session=${encodeURIComponent(session)}&since=${since}${wait ? '&wait=1' : ''}`),
  abandon: (session) => call('POST', '/api/abandon', { session }),
};
