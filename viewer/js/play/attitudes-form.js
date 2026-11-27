// New-game form parts for attitudes (docs/attitudes.md): the difficulty select lives in
// play.html; here are the per-seat personality select and the request fields.

export const PERSONALITIES = ['neutral', 'trusting', 'vengeful', 'grudger', 'fearful', 'opportunist', 'balancer'];

export const PERSONALITY_NOTES = {
  neutral: 'remembers harm and help, forgives in time',
  trusting: 'warms quickly, forgives quickly',
  vengeful: 'hits back hard and long',
  grudger: 'never forgives, never warms',
  fearful: 'appeases whoever is stronger',
  opportunist: 'short memory, preys on the weak',
  balancer: 'gangs up on the leader',
};

/** Personality select for an AI seat (value kept in seat.personality; '' is random). */
export function personalitySelect(seat, i, names = PERSONALITIES) {
  const sel = document.createElement('select');
  sel.className = 'seat-personality';
  sel.setAttribute('aria-label', `Seat ${i + 1} personality`);
  sel.title = 'Personality: how this AI reacts to harm and help (used unless Difficulty is Off)';
  const add = (value, text) => { const o = document.createElement('option'); o.value = value; o.textContent = text; sel.appendChild(o); };
  add('', 'Random personality');
  for (const n of names) add(n, `${n[0].toUpperCase()}${n.slice(1)}${PERSONALITY_NOTES[n] ? ` (${PERSONALITY_NOTES[n]})` : ''}`);
  sel.value = names.includes(seat.personality) ? seat.personality : '';
  sel.addEventListener('change', () => { seat.personality = sel.value; });
  return sel;
}

/** The request's attitude fields: difficulty from the form, personality per seat. */
export function attitudeConfig(seats) {
  const d = document.getElementById('f-difficulty');
  return {
    difficulty: d ? d.value : 'off',
    personalities: seats.map((s) => (s.type === 'ai' && s.personality ? s.personality : null)),
  };
}
