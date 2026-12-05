## Balance-round rules for the play and replay screens (docs/europe.md, "Balance round"):
## fortress walls, treaties and scaled province income, read from a log header
## (`ReplayLog.header()` / `GameSession.header()`) and a board (`state(pos)`). Static helpers.
extends RefCounted


## The fortress on t ({territory, name, walls, home_only, home}), or {} when none.
static func fortress(hd: Dictionary, t: int) -> Dictionary:
	for f in hd.get("fortresses", []):
		if int(f.territory) == t:
			return f
	return {}


## Walls t has for its holder `owner` now (0: none, or home-only walls held by another nation).
static func walls(hd: Dictionary, t: int, owner: int) -> int:
	var f := fortress(hd, t)
	if f.is_empty():
		return 0
	if bool(f.home_only) and int(f.home) != owner:
		return 0
	return int(f.walls)


## territory -> {walls, active} for the badge layer's fortress icons.
static func fortress_marks(hd: Dictionary, owner: PackedInt32Array) -> Dictionary:
	var out := {}
	for f in hd.get("fortresses", []):
		var t := int(f.territory)
		var o: int = owner[t] if t < owner.size() else -1
		out[t] = {"walls": int(f.walls), "active": walls(hd, t, o) > 0}
	return out


## Tooltip lines for t's fortress (empty without one).
static func fortress_lines(hd: Dictionary, t: int, owner: int, names: PackedStringArray) -> PackedStringArray:
	var out := PackedStringArray()
	var f := fortress(hd, t)
	if f.is_empty():
		return out
	var home := int(f.home)
	var home_name: String = names[home] if home >= 0 and home < names.size() else "its home nation"
	var w := walls(hd, t, owner)
	out.append("Fortress: %s, %d walls%s" % [f.name, int(f.walls), "" if w > 0 else " (not in force)"])
	if bool(f.home_only):
		out.append("  Walls count only while %s holds it" % home_name)
	else:
		out.append("  Walls count for any holder")
	out.append("  Walls fight as extra defending infantry and take the first hits")
	return out


## Where the treaties are: the board's (`state.treaties`: starting ones, accepted offers,
## broken ones gone) when it has them, else the header's starting treaties.
static func tsrc(hd: Dictionary, state: Dictionary) -> Dictionary:
	return state if state.has("treaties") else hd


const TREATY_KINDS := {"peace": "peace", "access": "military access", "trade": "trade"}


## The treaty keeping a and b at peace in `round` ({players, rounds, name}), or {}.
static func treaty_between(hd: Dictionary, a: int, b: int, round: int) -> Dictionary:
	for tr in hd.get("treaties", []):
		var p: PackedInt32Array = tr.players
		if ((p[0] == a and p[1] == b) or (p[0] == b and p[1] == a)) and int(tr.rounds) >= maxi(1, round):
			return tr
	return {}


## "the Peace of Basel (France–Prussia)".
static func treaty_name(tr: Dictionary, names: PackedStringArray) -> String:
	var p: PackedInt32Array = tr.players
	var pair := "%s–%s" % [names[p[0]] if p[0] < names.size() else "?", names[p[1]] if p[1] < names.size() else "?"]
	if str(tr.get("name", "")) != "":
		return "%s (%s)" % [tr.name, pair]
	return "the %s treaty %s" % [TREATY_KINDS.get(str(tr.get("kind", "peace")), ""), pair]


## Treaties still in force in `round`, one line each: "France–Prussia: the Peace of Basel, through round 6".
static func treaty_lines(hd: Dictionary, round: int, names: PackedStringArray) -> PackedStringArray:
	var out := PackedStringArray()
	for tr in hd.get("treaties", []):
		if int(tr.rounds) < maxi(1, round):
			continue
		var p: PackedInt32Array = tr.players
		var what := str(tr.get("name", ""))
		if what == "":
			what = TREATY_KINDS.get(str(tr.get("kind", "peace")), "treaty")
		out.append("%s–%s: %s, through round %d" % [names[p[0]] if p[0] < names.size() else "?",
			names[p[1]] if p[1] < names.size() else "?", what, int(tr.rounds)])
	return out


## Why `seat` can't attack, march to or land on t, if a treaty is the reason ("" otherwise).
static func treaty_refusal(hd: Dictionary, state: Dictionary, seat: int, t: int, names: PackedStringArray) -> String:
	var owner: PackedInt32Array = state.get("owner", PackedInt32Array())
	if t < 0 or t >= owner.size() or owner[t] == seat:
		return ""
	var tr := treaty_between(tsrc(hd, state), seat, owner[t], int(state.get("round", 0)))
	if tr.is_empty():
		return ""
	return "At peace with %s through round %d: %s. No attack, march or landing on its land until then." % [
		names[owner[t]] if owner[t] < names.size() else "?", int(tr.rounds), treaty_name(tr, names)]


static func scaled(hd: Dictionary) -> bool:
	return int(hd.get("income_scale", 0)) > 1 and not (hd.get("province_points", PackedInt32Array()) as PackedInt32Array).is_empty()


## Scaled income: the points t pays its holder now (its value, plus the home bonus while its
## home nation holds it).
static func points_at(hd: Dictionary, t: int, owner: int) -> int:
	var pp: PackedInt32Array = hd.get("province_points", PackedInt32Array())
	if t >= pp.size():
		return 0
	var hm: PackedInt32Array = hd.get("home_of", PackedInt32Array())
	return pp[t] + (int(hd.get("home_points", 0)) if t < hm.size() and hm[t] == owner else 0)


## Per territory, the points each pays now (the income layer).
static func point_values(hd: Dictionary, owner: PackedInt32Array) -> PackedInt32Array:
	var out := PackedInt32Array()
	for t in owner.size():
		out.append(points_at(hd, t, owner[t]))
	return out


## The income line for `seat` in its reinforce phase: "Provinces: 50 pts + 3 carried = 53 → 10
## (5 pts each), 3 carried to next turn". The board's carry is already the new one (the latest
## turn_end comes after this seat's turn started); the carry it started with is below the scale,
## so it follows from the points: (new carry − points) mod scale.
static func income_text(hd: Dictionary, state: Dictionary, seat: int) -> String:
	if not scaled(hd):
		return ""
	var pts: PackedInt32Array = state.get("points", PackedInt32Array())
	var carry: PackedInt32Array = state.get("income_carry", PackedInt32Array())
	if seat >= pts.size():
		return ""
	var scale := int(hd.income_scale)
	# No turn_end yet: the game's first turns, nothing carried before.
	var before := posmod(int(carry[seat]) - pts[seat], scale) if seat < carry.size() else 0
	var total: int = pts[seat] + before
	var s := "Provinces: %d pts" % pts[seat]
	if before > 0:
		s += " + %d carried = %d" % [before, total]
	return s + " → %d (%d pts each), %d carried to next turn." % [total / scale, scale, total % scale]
