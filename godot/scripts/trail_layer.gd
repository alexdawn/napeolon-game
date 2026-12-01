## The turn trail (M3), as the web viewer's trail.js draws it: arrows for attacks, marches,
## moves, fortifies, sailing, loading and landings, "+N" for placements and ship builds, a
## cross for sea battles. Marks come from ReplayLog.marks(pos) (Rust); this only draws them at
## a constant screen width. Colours: the acting seat's; conquests solid, repelled attacks
## dashed, moves thinner; older marks fade (emphasis).
extends Node2D

const WIDTH_PX := 3.0
const HEAD_PX := 11.0
const FONT_PX := 12
const OUTLINE := Color(1, 1, 1, 0.9)

var data: MapData
var zoom := 1.0
var marks: Array = []
var colours: Array[Color] = []  # per seat
var visible_trail := true


func set_marks(m: Array, seat_colours: Array[Color]) -> void:
	marks = m
	colours = seat_colours
	queue_redraw()


func set_zoom(z: float) -> void:
	zoom = z
	queue_redraw()


func point(id: int, sea: bool) -> Vector2:
	return data.sea_position(id) if sea else data.territory_label_point(id)


func _colour(seat: int) -> Color:
	if seat >= 0 and seat < colours.size():
		return colours[seat]
	return MapView.seat_colour(seat)


func _draw() -> void:
	if data == null or not visible_trail:
		return
	var font := ThemeDB.fallback_font
	var px := 1.0 / zoom
	# Past marks first, the current one on top.
	var order := marks.duplicate()
	order.sort_custom(func(a, b): return int(a.current) < int(b.current))
	# Ship moves of one seat that continue each other (a group sailing A→B→C) are one trail.
	var chained := {}
	for chain in _sail_chains(order):
		if chain.size() < 2:
			continue
		var pts := PackedVector2Array([point(int(chain[0].from), true)])
		var emph := 0.0
		var cur := false
		for m in chain:
			chained[m] = true
			pts.append(point(int(m.to), true))
			emph = maxf(emph, float(m.emphasis))
			cur = cur or bool(m.current)
		var col := _colour(int(chain[0].player))
		col.a = emph
		_path(pts, WIDTH_PX * 0.7 * (1.4 if cur else 1.0) * px, col, px)
	for m in order:
		if chained.has(m):
			continue
		var col := _colour(int(m.player))
		col.a = float(m.emphasis)
		var a := point(int(m.from), bool(m.from_sea))
		var b := point(int(m.to), bool(m.to_sea))
		var kind: String = m.kind
		if a.distance_to(b) < 0.001:
			_point_mark(a, kind, m, col, font, px)
			continue
		var w := WIDTH_PX * (1.4 if m.current else 1.0)
		if kind in ["move", "fortify", "sail", "load", "unload"]:
			w *= 0.7
		var dashed: bool = m.outcome == "repelled" or kind in ["sail", "load", "unload", "join"]
		var mid := _arrow(a, b, int(m.slot), w * px, col, dashed, px)
		if str(m.label) != "":
			_label(mid, m.label, col, font, px)


## Sail marks linked into chains: same seat, each starting where the previous ended (in line
## order). Each chain is an Array of marks.
static func _sail_chains(marks: Array) -> Array:
	var sails := marks.filter(func(m): return str(m.kind) == "sail")
	sails.sort_custom(func(a, b): return int((a.lines as Array)[0]) < int((b.lines as Array)[0]) if not (a.lines as Array).is_empty() and not (b.lines as Array).is_empty() else false)
	var used := {}
	var out := []
	for m in sails:
		if used.has(m):
			continue
		used[m] = true
		var chain := [m]
		var grew := true
		while grew:
			grew = false
			var last: Dictionary = chain[chain.size() - 1]
			for n in sails:
				if not used.has(n) and int(n.player) == int(last.player) and int(n.from) == int(last.to) and int(n.to) != int(last.from):
					used[n] = true
					chain.append(n)
					grew = true
					break
		out.append(chain)
	return out


## A dashed path through `pts` with one arrowhead at the end (a chained ship trail).
func _path(pts: PackedVector2Array, w: float, col: Color, px: float) -> void:
	var dense := PackedVector2Array()
	for i in pts.size() - 1:
		for j in 8:
			dense.append(pts[i].lerp(pts[i + 1], j / 8.0))
	dense.append(pts[pts.size() - 1])
	var cut := 13.0 * px
	while dense.size() > 2 and dense[dense.size() - 1].distance_to(pts[pts.size() - 1]) < cut:
		dense.remove_at(dense.size() - 1)
	for i in range(0, dense.size() - 1, 2):
		draw_line(dense[i], dense[i + 1], col, w, true)
	var tip := dense[dense.size() - 1]
	var dir := (tip - dense[dense.size() - 2]).normalized()
	var hl := HEAD_PX * px
	draw_colored_polygon(PackedVector2Array([tip + dir * hl * 0.5, tip - dir * hl * 0.6 + dir.orthogonal() * hl * 0.5,
		tip - dir * hl * 0.6 - dir.orthogonal() * hl * 0.5]), col)


## Curved arrow a -> b (bent by slot so parallel arrows separate). Returns the midpoint.
func _arrow(a: Vector2, b: Vector2, slot: int, w: float, col: Color, dashed: bool, px: float) -> Vector2:
	var d := b - a
	var n := Vector2(-d.y, d.x).normalized()
	var bend := d.length() * (0.12 + 0.1 * slot)
	var ctrl := (a + b) * 0.5 + n * bend
	# Stop short of the target's badge.
	var pts := PackedVector2Array()
	var steps := 18
	for i in steps + 1:
		var t := float(i) / steps
		pts.append(a.lerp(ctrl, t).lerp(ctrl.lerp(b, t), t))
	var cut := 13.0 * px
	while pts.size() > 2 and pts[pts.size() - 1].distance_to(b) < cut:
		pts.remove_at(pts.size() - 1)
	while pts.size() > 2 and pts[0].distance_to(a) < cut * 0.6:
		pts.remove_at(0)
	var outline := OUTLINE
	outline.a = col.a * 0.8
	if dashed:
		for i in range(0, pts.size() - 1, 2):
			draw_line(pts[i], pts[i + 1], col, w, true)
	else:
		draw_polyline(pts, outline, w + 2.0 * px, true)
		draw_polyline(pts, col, w, true)
	var tip := pts[pts.size() - 1]
	var dir := (tip - pts[pts.size() - 2]).normalized()
	var hl := HEAD_PX * px
	var head := PackedVector2Array([tip + dir * hl * 0.5, tip - dir * hl * 0.6 + dir.orthogonal() * hl * 0.5,
		tip - dir * hl * 0.6 - dir.orthogonal() * hl * 0.5])
	draw_colored_polygon(head, col)
	return pts[pts.size() / 2]


func _point_mark(p: Vector2, kind: String, m: Dictionary, col: Color, font: Font, px: float) -> void:
	var off := Vector2(0, -24.0 * px)
	if kind == "sea_battle":
		var r := 8.0 * px
		draw_line(p + Vector2(-r, -r), p + Vector2(r, r), col, 3.0 * px, true)
		draw_line(p + Vector2(-r, r), p + Vector2(r, -r), col, 3.0 * px, true)
		off = Vector2(0, -16.0 * px)
	_label(p + off, m.label, col, font, px)


func _label(p: Vector2, text: String, col: Color, font: Font, px: float) -> void:
	if text == "":
		return
	var size := font.get_string_size(text, HORIZONTAL_ALIGNMENT_CENTER, -1, FONT_PX)
	draw_set_transform(p, 0.0, Vector2(px, px))
	var bg := Color(1, 1, 1, 0.85 * col.a)
	draw_rect(Rect2(-size.x * 0.5 - 3, -size.y * 0.5 - 1, size.x + 6, size.y + 2), bg)
	var fg := col.darkened(0.35)
	fg.a = maxf(col.a, 0.6)
	draw_string(font, Vector2(-size.x * 0.5, (font.get_ascent(FONT_PX) - font.get_descent(FONT_PX)) * 0.5), text,
		HORIZONTAL_ALIGNMENT_LEFT, -1, FONT_PX, fg)
	draw_set_transform(Vector2.ZERO, 0.0, Vector2.ONE)
