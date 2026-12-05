## The battle modal's content (playtest 2): a fixed layout, so nothing jumps between rounds.
## Title, a subtitle, the odds, both sides in fixed-size columns (up to MAX_ROWS armies each,
## then "+N more"), the rounds in a fixed-height scrolling table with fixed-width columns,
## the running totals, a note line and the button row (`buttons`, filled by the play scene).
## The newest rounds animate: their numbers count up with a pop and a flash, and the side
## totals count down to what is left.
class_name BattleView
extends PanelContainer

const UnitIcons := preload("res://scripts/unit_icons.gd")
const MAX_ROWS := 4
const ROW_H := 26.0
const ROUND_ROWS := 5
const COL_W := 330.0
const NUM_W := 56.0
const RED := Color("#ff7b6b")
const GREEN := Color("#7fdc7a")
const NEUTRAL := Color("#f2c46b")
const DIM := Color("#c9bfa5")
const TEXT := Color("#f3ead2")

var title: Label
var sub: Label
var odds: Label
var side_heads: Array[Label] = []
var side_rows: Array[VBoxContainer] = []
var side_totals: Array[Label] = []
var side_kinds: Array[HBoxContainer] = []
var round_head: Array[Label] = []
var rounds_grid: GridContainer
var rounds_scroll: ScrollContainer
var rounds_total: Label
var note: Label
var buttons: HBoxContainer
var extra: HBoxContainer  ## watch-mode controls (skip, show AI battles)
var dice: DiceTray  ## the newest round's dice (playtest 3)

var _key := ""  ## identity of the battle shown (rounds animate only within one battle)
var _rounds_shown := 0
var _totals := [-1, -1]
var _tweens: Array[Tween] = []
## Seconds per animated round (0: no animation); set by the play scene from its speed.
var pace := 0.45


func _init() -> void:
	custom_minimum_size = Vector2(COL_W * 2 + 60, 0)
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 6)
	add_child(col)
	title = _label(24, TEXT, HORIZONTAL_ALIGNMENT_CENTER, 34)
	col.add_child(title)
	sub = _label(15, DIM, HORIZONTAL_ALIGNMENT_CENTER, 22)
	col.add_child(sub)
	odds = _label(19, NEUTRAL, HORIZONTAL_ALIGNMENT_CENTER, 28)
	col.add_child(odds)
	var sides := HBoxContainer.new()
	sides.add_theme_constant_override("separation", 16)
	sides.alignment = BoxContainer.ALIGNMENT_CENTER
	col.add_child(sides)
	for i in 2:
		var box := VBoxContainer.new()
		box.custom_minimum_size = Vector2(COL_W, 0)
		box.add_theme_constant_override("separation", 2)
		sides.add_child(box)
		var h := _label(17, GREEN if i == 0 else RED, HORIZONTAL_ALIGNMENT_LEFT, ROW_H)
		box.add_child(h)
		side_heads.append(h)
		var rows := VBoxContainer.new()
		rows.custom_minimum_size = Vector2(COL_W, ROW_H * MAX_ROWS)
		rows.add_theme_constant_override("separation", 0)
		box.add_child(rows)
		side_rows.append(rows)
		var tot := _label(20, TEXT, HORIZONTAL_ALIGNMENT_LEFT, 30)
		box.add_child(tot)
		side_totals.append(tot)
		var k := HBoxContainer.new()
		k.custom_minimum_size = Vector2(COL_W, 22)
		box.add_child(k)
		side_kinds.append(k)
	dice = DiceTray.new()
	dice.name = "Dice"
	col.add_child(dice)
	col.add_child(HSeparator.new())
	# Rounds: a header row, then a fixed-height table.
	var hdr := HBoxContainer.new()
	hdr.alignment = BoxContainer.ALIGNMENT_CENTER
	col.add_child(hdr)
	for spec in [["Round", 110.0], ["", 220.0], ["", 220.0]]:
		var l := _label(15, DIM, HORIZONTAL_ALIGNMENT_CENTER, 22)
		l.text = spec[0]
		l.custom_minimum_size.x = spec[1]
		hdr.add_child(l)
		round_head.append(l)
	rounds_scroll = ScrollContainer.new()
	rounds_scroll.custom_minimum_size = Vector2(0, ROW_H * ROUND_ROWS)
	rounds_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	col.add_child(rounds_scroll)
	var center := CenterContainer.new()
	center.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	rounds_scroll.add_child(center)
	rounds_grid = GridContainer.new()
	rounds_grid.columns = 3
	rounds_grid.add_theme_constant_override("h_separation", 0)
	rounds_grid.add_theme_constant_override("v_separation", 0)
	center.add_child(rounds_grid)
	rounds_total = _label(18, TEXT, HORIZONTAL_ALIGNMENT_CENTER, 28)
	col.add_child(rounds_total)
	note = _label(15, NEUTRAL, HORIZONTAL_ALIGNMENT_CENTER, 44)
	note.autowrap_mode = TextServer.AUTOWRAP_WORD
	note.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	col.add_child(note)
	buttons = HBoxContainer.new()
	buttons.alignment = BoxContainer.ALIGNMENT_CENTER
	buttons.custom_minimum_size = Vector2(0, 40)
	buttons.add_theme_constant_override("separation", 10)
	col.add_child(buttons)
	extra = HBoxContainer.new()
	extra.alignment = BoxContainer.ALIGNMENT_CENTER
	extra.add_theme_constant_override("separation", 10)
	col.add_child(extra)


static func _label(size: int, colour: Color, align: HorizontalAlignment, h: float) -> Label:
	var l := Label.new()
	l.add_theme_font_size_override("font_size", size)
	l.add_theme_color_override("font_color", colour)
	l.horizontal_alignment = align
	l.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	l.custom_minimum_size = Vector2(0, h)
	l.clip_text = true
	l.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	return l


## Show a battle. `info`: {key, title, sub, odds (percent, or -1), sides: [{head, rows:
## [[name, units, note]], total, kinds ([inf, cav, art] shown with icons, or a text), walls}] × 2, rounds: [[attacker lost, defender lost, attacker kinds?, defender kinds?]],
## loss_colours: [Color, Color] (each side's losses), heads: [String, String], note,
## title_colour?}. Rounds beyond those shown before (same key) animate.
func show_battle(info: Dictionary) -> void:
	var key := str(info.get("key", ""))
	if key != _key:
		_key = key
		_rounds_shown = 0
		_totals = [-1, -1]
		for c in rounds_grid.get_children():
			rounds_grid.remove_child(c)
			c.queue_free()
	title.text = str(info.get("title", ""))
	title.add_theme_color_override("font_color", info.get("title_colour", TEXT))
	sub.text = str(info.get("sub", ""))
	var pw := int(info.get("odds", -1))
	if pw >= 0:
		odds.text = "Chance to win if fought to the end: %d%%" % pw
		odds.add_theme_color_override("font_color", Color(odds_colour(pw)))
	else:
		odds.text = ""
	var sides: Array = info.get("sides", [{}, {}])
	for i in 2:
		var sd: Dictionary = sides[i] if i < sides.size() else {}
		side_heads[i].text = str(sd.get("head", ""))
		_fill_rows(side_rows[i], sd.get("rows", []))
		_fill_kinds(side_kinds[i], sd.get("kinds"), int(sd.get("walls", 0)))
		_set_total(i, int(sd.get("total", 0)))
	var heads: Array = info.get("heads", ["Attacker lost", "Defender lost"])
	round_head[1].text = str(heads[0])
	round_head[2].text = str(heads[1])
	var lc: Array = info.get("loss_colours", [NEUTRAL, NEUTRAL])
	var rounds: Array = info.get("rounds", [])
	var start := _rounds_shown
	# Rebuild rows already shown (cheap) when the table was cleared; add the new ones.
	while rounds_grid.get_child_count() / 3 < rounds.size():
		var i := rounds_grid.get_child_count() / 3
		var r: Array = rounds[i]
		var lab := _cell("Round %d" % (i + 1), 110.0, DIM)
		rounds_grid.add_child(lab)
		var ta := loss_text(int(r[0]), r[2] if r.size() > 2 else null)
		var td := loss_text(int(r[1]), r[3] if r.size() > 3 else null)
		var a := _cell(ta, 220.0, lc[0])
		var d := _cell(td, 220.0, lc[1])
		rounds_grid.add_child(a)
		rounds_grid.add_child(d)
		if i >= start and pace > 0.0:
			var delay := pace * (i - start)
			_animate_cell(a, int(r[0]), delay, lc[0], ta)
			_animate_cell(d, int(r[1]), delay, lc[1], td)
			_animate_row_label(lab, delay)
	_show_dice(info, rounds.size() > start and start >= 0, heads)
	_rounds_shown = rounds.size()
	var la := 0
	var ld := 0
	for r in rounds:
		la += int(r[0])
		ld += int(r[1])
	if rounds.is_empty():
		rounds_total.text = "No rounds fought yet"
		rounds_total.add_theme_color_override("font_color", DIM)
	else:
		rounds_total.text = "Total   %s  %d      %s  %d" % [heads[0], la, heads[1], ld]
		rounds_total.add_theme_color_override("font_color", TEXT)
	note.text = str(info.get("note", ""))
	if rounds.size() > start:
		_scroll_to_end.call_deferred()


## The newest round's dice: animated when the round is new, settled otherwise; none before
## the first round. `info.dice`: the round's phases (battle event `phases`, or
## DiceTray.synth_round), `info.dice_note`.
func _show_dice(info: Dictionary, fresh: bool, heads: Array) -> void:
	var ph: Array = info.get("dice", [])
	var rounds: Array = info.get("rounds", [])
	if ph.is_empty():
		dice.clear()
		return
	var sides: Array = info.get("sides", [{}, {}])
	for i in 2:
		dice.side_names[i] = _short(str((sides[i] as Dictionary).get("head", "")) if i < sides.size() else "")
	dice.note = str(info.get("dice_note", ""))
	var seed_text := "%s:%d" % [_key, rounds.size()]
	if fresh and pace > 0.0:
		dice.play(ph, dice_seconds(pace), seed_text)
	else:
		dice.show_static(ph, seed_text)


## Seconds per combat phase for a round pace: quick (well under a second).
static func dice_seconds(round_pace: float) -> float:
	return clampf(round_pace * 1.2, 0.3, 0.7)


static func _short(head: String) -> String:
	var h := head.replace(" (defending)", "").replace(" (minor)", "")
	return h if h.length() <= 14 else h.substr(0, 13) + "…"


func _scroll_to_end() -> void:
	rounds_scroll.scroll_vertical = int(rounds_grid.size.y)


static func odds_colour(pct: int) -> String:
	return "#7fdc7a" if pct >= 65 else ("#f2c46b" if pct >= 40 else "#ff7b6b")


## A side's units by type with icons (`kinds`: [inf, cav, art], or a text), and its walls.
func _fill_kinds(box: HBoxContainer, kinds, walls: int) -> void:
	for c in box.get_children():
		box.remove_child(c)
		c.queue_free()
	if kinds is String:
		var l := _label(14, DIM, HORIZONTAL_ALIGNMENT_LEFT, 20)
		l.text = kinds
		box.add_child(l)
	elif kinds != null:
		box.add_child(UnitIcons.row(kinds, 18.0, 14, DIM, walls))


func _fill_rows(box: VBoxContainer, rows: Array) -> void:
	for c in box.get_children():
		box.remove_child(c)
		c.queue_free()
	var n := rows.size()
	var shown := n if n <= MAX_ROWS else MAX_ROWS - 1
	for i in shown:
		var r: Array = rows[i]
		var row := HBoxContainer.new()
		row.custom_minimum_size = Vector2(COL_W, ROW_H)
		if str(r[0]).begins_with("Walls"):
			row.add_child(UnitIcons.icon_rect("fortress", 18.0))
		var name := _label(15, TEXT, HORIZONTAL_ALIGNMENT_LEFT, ROW_H)
		name.text = str(r[0]) + ("  " + str(r[2]) if r.size() > 2 and str(r[2]) != "" else "")
		name.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		if r.size() > 2 and str(r[2]).begins_with("("):
			name.add_theme_color_override("font_color", TEXT)
		row.add_child(name)
		var u := _label(16, TEXT, HORIZONTAL_ALIGNMENT_RIGHT, ROW_H)
		u.custom_minimum_size.x = NUM_W
		u.text = str(r[1])
		row.add_child(u)
		box.add_child(row)
	if n > shown:
		var more := _label(14, DIM, HORIZONTAL_ALIGNMENT_LEFT, ROW_H)
		var rest := 0
		for i in range(shown, n):
			rest += int(rows[i][1])
		more.text = "+%d more armies (%d)" % [n - shown, rest]
		box.add_child(more)


func _cell(text: String, w: float, colour: Color) -> Label:
	var l := _label(17, colour, HORIZONTAL_ALIGNMENT_CENTER, ROW_H)
	l.custom_minimum_size.x = w
	l.text = text
	return l


## A side's total: counts down (or up) to the new value, flashing on a drop.
func _set_total(i: int, v: int) -> void:
	var old: int = _totals[i]
	_totals[i] = v
	var l := side_totals[i]
	if old < 0 or old == v or pace <= 0.0:
		l.text = "Total %d" % v
		return
	var tw := l.create_tween()
	_tweens.append(tw)
	tw.tween_method(func(x: float): l.text = "Total %d" % roundi(x), float(old), float(v), maxf(0.3, pace * 1.5))
	if v < old:
		l.modulate = Color(1.6, 0.6, 0.5)
		var tw2 := l.create_tween()
		tw2.tween_property(l, "modulate", Color.WHITE, 0.6)


## A round's losses: "3" without unit types; with them "2 infantry, 1 cavalry" (short names
## when all three types are hit; playtest 3).
static func loss_text(n: int, kinds) -> String:
	if kinds == null or not (kinds is Array) or n == 0:
		return str(n)
	var full := ["infantry", "cavalry", "artillery"]
	var short := ["inf", "cav", "art"]
	var parts := PackedStringArray()
	var types := 0
	for k in 3:
		types += int(int(kinds[k]) > 0)
	for k in 3:
		if int(kinds[k]) > 0:
			parts.append("%d %s" % [int(kinds[k]), full[k] if types < 3 else short[k]])
	return ", ".join(parts)


## A new round's number: hidden, then counts up from 0 with a pop and a flash; ends on
## `final` (the losses by type) when given.
func _animate_cell(l: Label, v: int, delay: float, colour: Color, final := "") -> void:
	l.text = "0"
	l.modulate = Color(1, 1, 1, 0)
	l.pivot_offset = Vector2(l.custom_minimum_size.x * 0.5, ROW_H * 0.5)
	var tw := l.create_tween()
	_tweens.append(tw)
	tw.tween_interval(delay)
	tw.tween_property(l, "modulate", Color(1.8, 1.8, 1.8, 1), 0.05)
	tw.parallel().tween_property(l, "scale", Vector2(1.7, 1.7), 0.08)
	tw.tween_method(func(x: float): l.text = str(roundi(x)), 0.0, float(v), maxf(0.15, pace * 0.6))
	tw.parallel().tween_property(l, "scale", Vector2.ONE, maxf(0.2, pace * 0.7)).set_trans(Tween.TRANS_BACK).set_ease(Tween.EASE_OUT)
	if final != "" and final != str(v):
		tw.tween_callback(func(): l.text = final)
	tw.tween_property(l, "modulate", Color.WHITE, 0.3)
	if v > 0:
		l.add_theme_color_override("font_color", colour)


func _animate_row_label(l: Label, delay: float) -> void:
	l.modulate = Color(1, 1, 1, 0)
	var tw := l.create_tween()
	_tweens.append(tw)
	tw.tween_interval(delay)
	tw.tween_property(l, "modulate", Color.WHITE, 0.1)


## Finish every running animation at once (skip).
func finish_animations() -> void:
	dice.skip()
	for tw in _tweens:
		if tw.is_valid() and tw.is_running():
			tw.custom_step(100.0)
	_tweens.clear()


## Start the next battle fresh.
func reset() -> void:
	finish_animations()
	dice.clear()
	_key = ""
