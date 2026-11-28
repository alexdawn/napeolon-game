## Army count badges, one per territory, drawn with _draw() at a constant screen size: a disc
## in the owner's colour with the count, ringed in black when the last action changed it.
## With unit types, a small bar under the badge splits the count into infantry, cavalry and
## artillery (only where there is cavalry or artillery). A marshal marker (a gold-ringed disc
## with the marshal's initial, or the count when several stand there) sits at the badge's
## upper right.
extends Node2D

const BAR_H_PX := 4.0
const UNIT_COLOURS := [Color("#f1ede2"), Color("#e0a526"), Color("#8a2f2f")]  # inf, cav, art
const MARSHAL_R_PX := 7.0
const MARSHAL_RING := Color("#e8c14a")

const RADIUS_PX := 10.0
const FONT_PX := 12
const RING := Color(1, 1, 1, 0.95)
const CHANGED := Color("#0b0b0b")

var data: MapView
var counts := PackedInt32Array()
var colours := PackedColorArray()
var changed := {}  # territory -> true
var cavalry := PackedInt32Array()  # empty without unit types
var artillery := PackedInt32Array()
var marshals := {}  # territory -> {"names": PackedStringArray, "colour": Color}
## Play (M6): forage limits per territory for the overlay (empty: off).
var forage := PackedInt32Array()
## Play: rings around badges, territory -> Color (sources, targets, the selection).
var rings := {}
var offset_px := Vector2.ZERO  # from the label point, in screen pixels
var zoom := 1.0


func set_badges(c: PackedInt32Array, col: PackedColorArray, ch: PackedInt32Array) -> void:
	counts = c
	colours = col
	changed.clear()
	for t in ch:
		changed[t] = true
	queue_redraw()


func clear() -> void:
	counts = PackedInt32Array()
	cavalry = PackedInt32Array()
	artillery = PackedInt32Array()
	marshals = {}
	queue_redraw()


## Cavalry and artillery per territory (infantry is the rest of the count); empty arrays hide
## the unit bars.
func set_forage(f: PackedInt32Array) -> void:
	forage = f
	queue_redraw()


func set_rings(r: Dictionary) -> void:
	rings = r
	queue_redraw()


func set_units(cav: PackedInt32Array, art: PackedInt32Array) -> void:
	cavalry = cav
	artillery = art
	queue_redraw()


## Marshal markers: territory -> {"names": PackedStringArray, "colour": Color}.
func set_marshals(m: Dictionary) -> void:
	marshals = m
	queue_redraw()


## [infantry, cavalry, artillery] on t as drawn (all infantry without unit types).
func unit_mix(t: int) -> PackedInt32Array:
	if t < 0 or t >= counts.size():
		return PackedInt32Array()
	var c := cavalry[t] if t < cavalry.size() else 0
	var a := artillery[t] if t < artillery.size() else 0
	return PackedInt32Array([counts[t] - c - a, c, a])


## Names of the marshals with a marker on t.
func marshal_names(t: int) -> PackedStringArray:
	return marshals[t].names if marshals.has(t) else PackedStringArray()


func set_zoom(z: float) -> void:
	zoom = z
	queue_redraw()


## Map position of territory t's badge centre.
func badge_position(t: int) -> Vector2:
	return data.data.territory_label_point(t) + offset_px / zoom


func _draw() -> void:
	if data == null or data.data == null or counts.is_empty():
		return
	var font := ThemeDB.fallback_font
	var inv := Vector2.ONE / zoom
	for t in mini(counts.size(), data.data.territory_count()):
		var text := str(counts[t])
		var r := RADIUS_PX + maxf(0.0, text.length() - 2) * 3.5
		draw_set_transform(badge_position(t), 0.0, inv)
		var col: Color = colours[t] if t < colours.size() else Color.GRAY
		draw_circle(Vector2.ZERO, r, col)
		if rings.has(t):
			draw_arc(Vector2.ZERO, r + 4.0, 0, TAU, 32, rings[t], 3.0, true)
		if changed.has(t):
			draw_arc(Vector2.ZERO, r + 1.5, 0, TAU, 32, CHANGED, 3.0, true)
		else:
			draw_arc(Vector2.ZERO, r, 0, TAU, 32, RING, 1.5, true)
		var size := font.get_string_size(text, HORIZONTAL_ALIGNMENT_CENTER, -1, FONT_PX)
		var fg := Color.WHITE if col.get_luminance() < 0.62 else Color("#1d1d1b")
		draw_string(font, Vector2(-size.x * 0.5, (font.get_ascent(FONT_PX) - font.get_descent(FONT_PX)) * 0.5), text,
			HORIZONTAL_ALIGNMENT_LEFT, -1, FONT_PX, fg)
		if t < cavalry.size() and counts[t] > 0 and cavalry[t] + artillery[t] > 0:
			_unit_bar(r, unit_mix(t))
		if t < forage.size():
			var ft := "≤%d" % forage[t]
			var fcol := Color("#e34948") if counts[t] > forage[t] else Color("#2a6d3c")
			var fs := font.get_string_size(ft, HORIZONTAL_ALIGNMENT_CENTER, -1, 10)
			draw_rect(Rect2(-r - fs.x - 6, -6, fs.x + 4, 12), Color(1, 1, 1, 0.85))
			draw_string(font, Vector2(-r - fs.x - 4, 4), ft, HORIZONTAL_ALIGNMENT_LEFT, -1, 10, fcol)
		if marshals.has(t):
			_marshal_marker(r, marshals[t], font)
			_army_pill(r, marshals[t], font, t < cavalry.size() and cavalry[t] + artillery[t] > 0)
	draw_set_transform(Vector2.ZERO, 0.0, Vector2.ONE)


## Segmented bar under a badge of radius r: widths proportional to [inf, cav, art].
func _unit_bar(r: float, mix: PackedInt32Array) -> void:
	var total := maxi(1, mix[0] + mix[1] + mix[2])
	var w := maxf(2.0 * r, 18.0)
	var x := -w * 0.5
	var y := r + 2.0
	draw_rect(Rect2(x - 1, y - 1, w + 2, BAR_H_PX + 2), Color("#1d1d1b"))
	for k in 3:
		var seg := w * mix[k] / total
		if seg > 0.0:
			draw_rect(Rect2(x, y, seg, BAR_H_PX), UNIT_COLOURS[k])
			x += seg


## Army pill under the badge (the web viewer's armylayer.js): each army's size, "⚔12+5".
func _army_pill(r: float, m: Dictionary, font: Font, has_bar: bool) -> void:
	var sizes: PackedInt32Array = m.get("units", PackedInt32Array())
	if sizes.is_empty():
		return
	var parts := PackedStringArray()
	for n in sizes:
		parts.append(str(n))
	var text := "⚔" + "+".join(parts)
	var px := 10
	var size := font.get_string_size(text, HORIZONTAL_ALIGNMENT_CENTER, -1, px)
	var y := r + 3.0 + (BAR_H_PX + 2.0 if has_bar else 0.0)
	var rect := Rect2(-size.x * 0.5 - 4.0, y, size.x + 8.0, 13.0)
	draw_rect(rect, (m.colour as Color).darkened(0.35))
	draw_rect(rect, MARSHAL_RING, false, 1.0)
	draw_string(font, Vector2(-size.x * 0.5, y + 6.5 + (font.get_ascent(px) - font.get_descent(px)) * 0.5), text,
		HORIZONTAL_ALIGNMENT_LEFT, -1, px, Color.WHITE)


func _marshal_marker(r: float, m: Dictionary, font: Font) -> void:
	var c := Vector2(r + MARSHAL_R_PX - 3.0, -r + 2.0)
	var names: PackedStringArray = m.names
	draw_circle(c, MARSHAL_R_PX, (m.colour as Color).darkened(0.35))
	draw_arc(c, MARSHAL_R_PX, 0, TAU, 24, MARSHAL_RING, 2.0, true)
	var text := "?"
	if names.size() > 1:
		text = str(names.size())
	elif not names.is_empty():
		# Unnamed armies ("Army 3", as the log text calls them) show their number.
		text = names[0].trim_prefix("Army ") if names[0].begins_with("Army ") else names[0].left(1)
	var px := 10
	var size := font.get_string_size(text, HORIZONTAL_ALIGNMENT_CENTER, -1, px)
	draw_string(font, c + Vector2(-size.x * 0.5, (font.get_ascent(px) - font.get_descent(px)) * 0.5), text,
		HORIZONTAL_ALIGNMENT_LEFT, -1, px, Color.WHITE)
