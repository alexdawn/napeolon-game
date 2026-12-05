## Dice in the battle modal (playtest 3): the newest round's combat phases (opening salvo,
## ranged, melee) one after another. Each phase shows the attacker's and the defender's dice in
## two rows, coloured by unit type; the dice tumble, settle, the ones that hit flash a small
## starburst, then break apart and fly to the other side's casualties, which appear at the end
## of its row. A phase takes well under a second (`phase_len`, from the playback speed); Skip
## (or `skip()`) jumps to the end.
##
## The counts are the engine's: `phases` comes from the battle event (`battle.phases`: dice and
## hits by firing type, losses by type). The die faces themselves are not logged, so they are
## drawn consistent with the rules: a hit shows a face at or under the unit's value, a miss a
## face above it.
class_name DiceTray
extends Control

signal finished

## Unit colours as on the map's unit bars, plus the marshal's bonus dice.
const TYPE_COLOURS := [Color("#f1ede2"), Color("#e0a526"), Color("#a23b3b"), Color("#8e6fd1")]
const TYPE_NAMES := ["infantry", "cavalry", "artillery", "marshal"]
const PIP := Color("#1d1d1b")
const BURST := Color("#ffd23f")
const BURST_EDGE := Color("#ff7b2b")
const PHASE_NAMES := {"salvo": "Opening salvo", "ranged": "Ranged fire", "melee": "Melee", "round": "Round"}
const LABEL_W := 150.0
const CAS_W := 150.0
const ROW_GAP := 10.0
const H := 104.0
## Casualty order (as the engine takes them): infantry, artillery, cavalry.
const CASUALTY_ORDER := [0, 2, 1]

## [{phase, attacker: {dice, hits, lost, walls}, defender: {...}}] for the round shown.
var phases: Array = []
## Per phase: [attacker dice, defender dice], each die {type, face, hit, target} (target: index
## into the other row's casualty slots, or -1).
var _dice: Array = []
## Per phase: [attacker casualties, defender casualties], each [type] (3: a wall).
var _cas: Array = []
var _t := 0.0
var _playing := false
var phase_len := 0.55
var side_colours := [Color("#7fdc7a"), Color("#ff7b6b")]
var side_names := ["Attacker", "Defender"]
var note := ""  ## under the phase name (e.g. "dice from the losses")
var skip_btn: Button
var _rng := RandomNumberGenerator.new()


func _init() -> void:
	custom_minimum_size = Vector2(0, H)
	mouse_filter = Control.MOUSE_FILTER_PASS
	skip_btn = Button.new()
	skip_btn.text = "Skip ▸▸"
	skip_btn.tooltip_text = "Show the dice at once"
	skip_btn.flat = true
	skip_btn.add_theme_font_size_override("font_size", 12)
	skip_btn.focus_mode = Control.FOCUS_NONE
	skip_btn.position = Vector2(0, H - 24)
	skip_btn.visible = false
	skip_btn.pressed.connect(skip)
	add_child(skip_btn)


## Animate a round: `ph` as in the battle event; `seconds` per phase (0: show at once);
## `seed_text` makes the drawn faces stable for the same round.
func play(ph: Array, seconds: float, seed_text: String) -> void:
	_prepare(ph, seed_text)
	phase_len = seconds
	if seconds <= 0.0 or phases.is_empty():
		_show_end()
		return
	_t = 0.0
	_playing = true
	skip_btn.visible = true
	set_process(true)
	queue_redraw()


## Show a round's dice settled, with no animation.
func show_static(ph: Array, seed_text: String) -> void:
	_prepare(ph, seed_text)
	_show_end()


func clear() -> void:
	phases = []
	_dice = []
	_cas = []
	_playing = false
	note = ""
	skip_btn.visible = false
	set_process(false)
	queue_redraw()


func is_playing() -> bool:
	return _playing


## Jump to the end of the animation.
func skip() -> void:
	if _playing:
		_show_end()


func _show_end() -> void:
	_playing = false
	skip_btn.visible = false
	set_process(false)
	_t = phase_len * phases.size() + 1.0
	queue_redraw()
	finished.emit()


## Total seconds the current animation runs.
func duration() -> float:
	return phase_len * phases.size()


func _process(delta: float) -> void:
	if not _playing:
		set_process(false)
		return
	_t += delta
	if _t >= duration():
		_show_end()
		return
	queue_redraw()


## The index of the phase on screen and the time into it (0..1).
func _now() -> Array:
	if phases.is_empty():
		return [0, 1.0]
	if not _playing:
		return [phases.size() - 1, 1.0]
	var i := mini(int(_t / phase_len), phases.size() - 1)
	return [i, clampf((_t - i * phase_len) / phase_len, 0.0, 1.0)]


static func _arr(v, n: int) -> Array:
	var out := []
	for k in n:
		out.append(int(v[k]) if v != null and k < (v as Array).size() else 0)
	return out


## Faces consistent with the rules: hits at or under the value, misses above it. Attack values:
## infantry 1 (2 beside a gun), cavalry 3, artillery 2; defence 2; marshal dice 2.
static func face_range(type: int, attacker: bool, hit: bool) -> Vector2i:
	var lo_hit := 1
	var hi_hit := 2
	var lo_miss := 3
	if attacker and type == 0:
		hi_hit = 1  # an unsupported infantry hits only on 1; a 2 could have been either
	elif attacker and type == 1:
		hi_hit = 3
		lo_miss = 4
	return Vector2i(lo_hit, hi_hit) if hit else Vector2i(lo_miss, 6)


func _prepare(ph: Array, seed_text: String) -> void:
	phases = ph
	_dice = []
	_cas = []
	_rng.seed = hash(seed_text)
	for p in phases:
		var rows := []
		var cas := []
		for s in 2:
			var side: Dictionary = p.get("attacker" if s == 0 else "defender", {})
			var n := _arr(side.get("dice"), 4)
			var h := _arr(side.get("hits"), 4)
			var dice := []
			for type in 4:
				var group := []
				for k in n[type]:
					group.append(k < h[type])
				for k in range(group.size() - 1, 0, -1):
					var j := _rng.randi_range(0, k)
					var tmp = group[k]
					group[k] = group[j]
					group[j] = tmp
				for hit in group:
					var r := face_range(type, s == 0, hit)
					dice.append({"type": type, "face": _rng.randi_range(r.x, r.y), "hit": hit, "target": -1})
			rows.append(dice)
			var lost := _arr(side.get("lost"), 3)
			var c := []
			for type in CASUALTY_ORDER:
				for k in lost[type]:
					c.append(type)
			for k in int(side.get("walls", 0)):
				c.append(3)
			cas.append(c)
		# Each hit of one side flies to a casualty of the other, in order.
		for s in 2:
			var slot := 0
			for d in rows[s]:
				if d.hit:
					d.target = slot if slot < (cas[1 - s] as Array).size() else -1
					slot += 1
		_dice.append(rows)
		_cas.append(cas)


## Layout: die size and positions for a row of n dice.
func _die_size(n: int) -> float:
	var w := size.x - LABEL_W - CAS_W - 8.0
	if n <= 0:
		return 18.0
	return clampf(w / n - 3.0, 5.0, 18.0)


func _row_y(s: int) -> float:
	return 26.0 + s * (18.0 + ROW_GAP + 8.0)


func _die_pos(s: int, k: int, n: int) -> Vector2:
	var d := _die_size(n)
	return Vector2(LABEL_W + k * (d + 3.0), _row_y(s) + (18.0 - d) * 0.5)


func _cas_pos(s: int, k: int) -> Vector2:
	return Vector2(size.x - CAS_W + 4.0 + (k % 12) * 12.0, _row_y(s) + 3.0 + (k / 12) * 7.0)


func _draw() -> void:
	if phases.is_empty():
		return
	var font := ThemeDB.fallback_font
	var now := _now()
	var i: int = now[0]
	var f: float = now[1]
	var p: Dictionary = phases[i]
	# Header: the phases, the current one bright.
	var x := 0.0
	for k in phases.size():
		var nm: String = PHASE_NAMES.get(str(phases[k].get("phase", "")), str(phases[k].get("phase", "")))
		var col := Color("#f3ead2") if k == i else Color(0.6, 0.57, 0.5)
		draw_string(font, Vector2(x, 14), nm, HORIZONTAL_ALIGNMENT_LEFT, -1, 13, col)
		x += font.get_string_size(nm, HORIZONTAL_ALIGNMENT_LEFT, -1, 13).x + 6.0
		if k < phases.size() - 1:
			draw_string(font, Vector2(x, 14), "›", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, Color(0.6, 0.57, 0.5))
			x += 12.0
	if note != "":
		draw_string(font, Vector2(x + 10.0, 14), note, HORIZONTAL_ALIGNMENT_LEFT, -1, 11, Color(0.6, 0.57, 0.5))
	# Stage times within a phase (fractions of phase_len).
	var settle := 0.35
	var burst_end := 0.55
	var fly_end := 0.92
	for s in 2:
		var dice: Array = _dice[i][s]
		var y := _row_y(s)
		var side: Dictionary = p.get("attacker" if s == 0 else "defender", {})
		var hits := 0
		for d in dice:
			hits += int(d.hit)
		draw_string(font, Vector2(0, y + 13), side_names[s], HORIZONTAL_ALIGNMENT_LEFT, LABEL_W - 52.0, 12, side_colours[s])
		var ht := "%d hit%s" % [hits, "" if hits == 1 else "s"] if f >= settle else "%d dice" % dice.size()
		draw_string(font, Vector2(LABEL_W - 50.0, y + 13), ht, HORIZONTAL_ALIGNMENT_LEFT, 46, 11, Color("#f3ead2"))
		if dice.is_empty():
			draw_string(font, Vector2(LABEL_W, y + 13), "no dice", HORIZONTAL_ALIGNMENT_LEFT, -1, 12, Color(0.6, 0.57, 0.5))
		var n := dice.size()
		var ds := _die_size(n)
		for k in n:
			var d: Dictionary = dice[k]
			var pos := _die_pos(s, k, n)
			var c := Vector2(pos.x + ds * 0.5, pos.y + ds * 0.5)
			if f < settle:
				# Tumbling: random faces, a jitter and a spin.
				var r := RandomNumberGenerator.new()
				r.seed = hash([i, s, k, int(_t * 20.0)])
				var face := r.randi_range(1, 6)
				var jitter := Vector2(r.randf_range(-2, 2), r.randf_range(-3, 1))
				_die(c + jitter, ds, d.type, face, r.randf_range(-0.6, 0.6), 1.0)
				continue
			if d.hit and f < fly_end:
				var b := clampf((f - settle) / (burst_end - settle), 0.0, 1.0)
				if f < burst_end + 0.08:
					_burst(c, ds * (0.7 + 0.9 * b), 1.0 - b * 0.6)
			if d.hit and f >= burst_end:
				# Broken: four fragments fly to the casualty (or fade if there is none).
				var g := clampf((f - burst_end) / (fly_end - burst_end), 0.0, 1.0)
				if g < 1.0:
					var target := c + Vector2(0, -12)
					if int(d.target) >= 0:
						target = _cas_pos(1 - s, int(d.target)) + Vector2(4, 3)
					for q in 4:
						var off := Vector2(-0.25 if q % 2 == 0 else 0.25, -0.25 if q < 2 else 0.25) * ds
						var start := c + off
						var e := g * g * (3.0 - 2.0 * g)
						var mid := start.lerp(target, 0.5) + Vector2(0, -18.0 - 6.0 * q)
						var at := start.lerp(mid, e).lerp(mid.lerp(target, e), e)
						var a := 1.0 if int(d.target) >= 0 else 1.0 - g
						var sz := ds * 0.45 * (1.0 - 0.5 * e)
						draw_rect(Rect2(at - Vector2(sz, sz) * 0.5, Vector2(sz, sz)), Color(TYPE_COLOURS[d.type], a))
				# The die's ghost stays faintly in place.
				_die(c, ds, d.type, int(d.face), 0.0, 0.25)
				continue
			_die(c, ds, d.type, int(d.face), 0.0, 1.0 if d.hit or f < settle else 0.55)
		# Casualties of this side: they appear as the other side's fragments land.
		var cas: Array = _cas[i][s]
		var landed := cas.size() if f >= fly_end else 0
		for k in mini(cas.size(), 24):
			var cp := _cas_pos(s, k)
			var show := k < landed
			var col: Color = Color("#8d8a84") if int(cas[k]) == 3 else TYPE_COLOURS[int(cas[k])]
			draw_rect(Rect2(cp, Vector2(9, 6)), Color(col, 1.0 if show else 0.0))
			if show:
				draw_line(cp, cp + Vector2(9, 6), Color("#c0392b"), 1.5, true)
				draw_line(cp + Vector2(0, 6), cp + Vector2(9, 0), Color("#c0392b"), 1.5, true)
		if cas.size() > 24 and landed > 0:
			draw_string(font, _cas_pos(s, 0) + Vector2(0, 22), "+%d" % (cas.size() - 24), HORIZONTAL_ALIGNMENT_LEFT, -1, 10, Color("#f3ead2"))
		if landed > 0 or (cas.is_empty() and f >= fly_end):
			var lt := "−%d" % cas.size() if not cas.is_empty() else "no losses"
			draw_string(font, Vector2(size.x - 40.0, y + 13), lt, HORIZONTAL_ALIGNMENT_RIGHT, 38, 12, Color("#ff7b6b") if not cas.is_empty() else Color(0.6, 0.57, 0.5))


## A die at centre c, side ds, of unit type `type` showing `face`, rotated `rot`.
func _die(c: Vector2, ds: float, type: int, face: int, rot: float, alpha: float) -> void:
	draw_set_transform(c, rot, Vector2.ONE)
	var r := Rect2(-ds * 0.5, -ds * 0.5, ds, ds)
	var col: Color = TYPE_COLOURS[type]
	draw_rect(r, Color(col, alpha))
	draw_rect(r, Color(0.1, 0.1, 0.1, alpha), false, 1.0)
	var pip := Color(PIP if type != 2 and type != 3 else Color("#f6eed6"), alpha)
	if ds >= 10.0:
		var q := ds * 0.27
		var pr := maxf(1.0, ds * 0.09)
		var spots := {1: [Vector2.ZERO], 2: [Vector2(-q, -q), Vector2(q, q)], 3: [Vector2(-q, -q), Vector2.ZERO, Vector2(q, q)],
			4: [Vector2(-q, -q), Vector2(q, -q), Vector2(-q, q), Vector2(q, q)],
			5: [Vector2(-q, -q), Vector2(q, -q), Vector2.ZERO, Vector2(-q, q), Vector2(q, q)],
			6: [Vector2(-q, -q), Vector2(q, -q), Vector2(-q, 0), Vector2(q, 0), Vector2(-q, q), Vector2(q, q)]}
		for v in spots.get(face, []):
			draw_circle(v, pr, pip)
	draw_set_transform(Vector2.ZERO, 0.0, Vector2.ONE)


## A small starburst behind a die that hit.
func _burst(c: Vector2, rr: float, alpha: float) -> void:
	var pts := PackedVector2Array()
	for k in 16:
		var a := TAU * k / 16.0
		pts.append(c + Vector2(cos(a), sin(a)) * (rr if k % 2 == 0 else rr * 0.5))
	draw_colored_polygon(pts, Color(BURST, alpha))
	pts.append(pts[0])
	draw_polyline(pts, Color(BURST_EDGE, alpha), 1.0, true)


## Dice for a round whose event has no phases (older logs, garrison fights without unit types):
## one "round" consistent with the losses: each side rolls a die per unit it had, as infantry,
## and as many hit as the other side lost.
static func synth_round(att_units: int, def_units: int, att_lost, def_lost) -> Array:
	var al := _arr(att_lost, 3) if att_lost is Array else [int(att_lost), 0, 0]
	var dl := _arr(def_lost, 3) if def_lost is Array else [int(def_lost), 0, 0]
	var at := maxi(att_units, al[0] + al[1] + al[2])
	var dt := maxi(def_units, dl[0] + dl[1] + dl[2])
	var dhits := mini(dl[0] + dl[1] + dl[2], at)
	var ahits := mini(al[0] + al[1] + al[2], dt)
	return [{"phase": "round", "synthetic": true,
		"attacker": {"dice": [at, 0, 0, 0], "hits": [dhits, 0, 0, 0], "lost": al},
		"defender": {"dice": [dt, 0, 0, 0], "hits": [ahits, 0, 0, 0], "lost": dl}}]
