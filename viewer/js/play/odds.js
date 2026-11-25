// Battle odds for the attack popover: a port of crates/engine/src/battle.rs (single-roll
// distributions by enumeration, blitz P(win) and expected survivors by DP over the Markov chain).

/** Outcomes of one roll: [{al, dl, p}] (attacker losses, defender losses, probability). */
export function rollDistribution(att, def) {
  if (!(att >= 1 && att <= 3 && def >= 1 && def <= 2)) throw new Error(`bad dice ${att}v${def}`);
  const n = att + def;
  const total = 6 ** n;
  const pairs = Math.min(att, def);
  const counts = new Array(pairs + 1).fill(0); // index = defender losses
  for (let code = 0; code < total; code++) {
    let c = code;
    const a = [], d = [];
    for (let i = 0; i < att; i++) { a.push((c % 6) + 1); c = Math.floor(c / 6); }
    for (let i = 0; i < def; i++) { d.push((c % 6) + 1); c = Math.floor(c / 6); }
    a.sort((x, y) => y - x);
    d.sort((x, y) => y - x);
    let dl = 0;
    for (let i = 0; i < pairs; i++) if (a[i] > d[i]) dl++;
    counts[dl]++;
  }
  const out = [];
  counts.forEach((c, dl) => { if (c > 0) out.push({ al: pairs - dl, dl, p: c / total }); });
  return out;
}

const ROLLS = [1, 2, 3].map((a) => [1, 2].map((d) => rollDistribution(a, d)));

/** Single-roll table for `att` dice against `def` dice. */
export function rollTable(att, def) { return ROLLS[att - 1][def - 1]; }

/**
 * Blitz odds. `a` counts the armies that can fight (the territory's armies minus 1), `d` the
 * defenders. Tables grow on demand.
 */
export class BattleOdds {
  constructor() { this.max = -1; }

  ensure(n) {
    if (n <= this.max) return;
    const max = Math.max(n, 2 * this.max, 32);
    const w = max + 1;
    const pWin = new Float64Array(w * w), eAtt = new Float64Array(w * w), eDef = new Float64Array(w * w);
    for (let a = 0; a <= max; a++) {
      for (let d = 0; d <= max; d++) {
        const i = a * w + d;
        if (d === 0) { pWin[i] = 1; eAtt[i] = a; continue; }
        if (a === 0) { eDef[i] = d; continue; }
        let pw = 0, ea = 0, ed = 0;
        for (const { al, dl, p } of ROLLS[Math.min(a, 3) - 1][Math.min(d, 2) - 1]) {
          const j = (a - al) * w + (d - dl);
          pw += p * pWin[j]; ea += p * eAtt[j]; ed += p * eDef[j];
        }
        pWin[i] = pw; eAtt[i] = ea; eDef[i] = ed;
      }
    }
    Object.assign(this, { max, w, _pw: pWin, _ea: eAtt, _ed: eDef });
  }

  /** P(attacker conquers) in a blitz. */
  pWin(a, d) {
    if (d <= 0) return 1;
    if (a <= 0) return 0;
    this.ensure(Math.min(Math.max(a, d), 400));
    if (a > this.max || d > this.max) {
      // Very large battles: scale down keeping the ratio (as the engine does).
      const s = this.max / Math.max(a, d);
      return this.pWin(Math.round(a * s), Math.max(1, Math.round(d * s)));
    }
    return this._pw[a * this.w + d];
  }

  /** [expected attacker survivors (of a), expected defender survivors]. */
  expectedSurvivors(a, d) {
    this.ensure(Math.min(Math.max(a, d), 400));
    const i = Math.min(a, this.max) * this.w + Math.min(d, this.max);
    return [this._ea[i], this._ed[i]];
  }
}

export const odds = new BattleOdds();
