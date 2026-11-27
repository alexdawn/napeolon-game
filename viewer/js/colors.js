// Colours are CSS custom properties (see css/viewer.css) so light/dark themes swap automatically.
export const SEAT_SLOTS = 8;
export const REGION_SLOTS = 8;

// Scenario nation colours per seat (from the log's setup line), overriding the slots.
let nationColours = null;

/** Use these colours per seat (an array of CSS colours), or null to go back to the slots. */
export function setSeatColours(colours) {
  nationColours = Array.isArray(colours) && colours.length ? colours.slice() : null;
}

export function seatColor(seat) {
  if (!Number.isInteger(seat) || seat < 0) return 'var(--seat-none)';
  if (nationColours && nationColours[seat]) return nationColours[seat];
  if (seat < SEAT_SLOTS) return `var(--seat-${seat})`;
  // More than 8 seats: fall back to generated hues (rare; identity is also given by name/legend).
  return `hsl(${(seat * 137.5) % 360} 55% 50%)`;
}

export function regionColor(region) {
  if (!Number.isInteger(region) || region < 0) return 'var(--region-7)';
  return `var(--region-${region % REGION_SLOTS})`;
}
