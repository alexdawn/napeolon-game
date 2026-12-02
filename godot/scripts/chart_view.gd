## Per-seat line chart over turns (M3, the web viewer's chart.js): one metric at a time from
## ReplayLog.chart() (`turn_end` series), a marker at the position shown, click to jump to that
## turn's end. Drawn with _draw().
class_name ChartView
extends Control

signal seek_requested(position: int)

const PAD := Vector2(36, 14)
const AXIS := Color("#8a8984")
const MARKER := Color("#1d1d1b")

var chart := {}
var metric := "territories"
var colours: Array[Color] = []
var current_pos := 0
var _hover_i := -1


func set_chart(c: Dictionary, seat_colours: Array[Color]) -> void:
	chart = c
	colours = seat_colours
	var ms: PackedStringArray = c.get("metrics", PackedStringArray())
	if not ms.has(metric) and not ms.is_empty():
		metric = ms[0]
	queue_redraw()


func set_metric(m: String) -> void:
	metric = m
	queue_redraw()


func set_position_marker(p: int) -> void:
	current_pos = p
	queue_redraw()


func point_count() -> int:
	return (chart.get("turns", PackedInt32Array()) as PackedInt32Array).size()


func _series() -> Array:
	return chart.get("series", {}).get(metric, [])


func _max_value() -> int:
	var mx := 1
	for s in _series():
		for v in s:
			mx = maxi(mx, v)
	return mx


func _plot_rect() -> Rect2:
	return Rect2(PAD, size - PAD - Vector2(8, 12))


func _x_of(i: int, n: int, r: Rect2) -> float:
	return r.position.x + (r.size.x * i / maxf(1.0, n - 1))


## Index of the turn_end point nearest to a local x.
func index_at(x: float) -> int:
	var n := point_count()
	if n == 0:
		return -1
	var r := _plot_rect()
	return clampi(roundi((x - r.position.x) / r.size.x * (n - 1)), 0, n - 1)


func _gui_input(event: InputEvent) -> void:
	if event is InputEventMouseButton and event.pressed and event.button_index == MOUSE_BUTTON_LEFT:
		var i := index_at(event.position.x)
		if i >= 0:
			seek_requested.emit(int((chart.positions as PackedInt32Array)[i]))
		accept_event()
	elif event is InputEventMouseMotion:
		var i := index_at(event.position.x)
		if i != _hover_i:
			_hover_i = i
			_update_tooltip()
			queue_redraw()


func _update_tooltip() -> void:
	if _hover_i < 0:
		tooltip_text = ""
		return
	var lines := PackedStringArray(["Turn %d · %s" % [(chart.turns as PackedInt32Array)[_hover_i], metric]])
	var s := _series()
	for seat in s.size():
		lines.append("  seat %d: %d" % [seat + 1, (s[seat] as PackedInt32Array)[_hover_i]])
	tooltip_text = "\n".join(lines)


func _draw() -> void:
	var font := ThemeDB.fallback_font
	draw_rect(Rect2(Vector2.ZERO, size), Color(1, 1, 1, 0.04))
	var n := point_count()
	if n == 0:
		draw_string(font, Vector2(8, 20), "No turn_end lines in this log.", HORIZONTAL_ALIGNMENT_LEFT, -1, 13, AXIS)
		return
	var r := _plot_rect()
	var mx := _max_value()
	draw_line(r.position + Vector2(0, r.size.y), r.end, AXIS, 1.0)
	draw_line(r.position, r.position + Vector2(0, r.size.y), AXIS, 1.0)
	draw_string(font, Vector2(2, r.position.y + 10), str(mx), HORIZONTAL_ALIGNMENT_LEFT, -1, 11, AXIS)
	draw_string(font, Vector2(2, r.end.y), "0", HORIZONTAL_ALIGNMENT_LEFT, -1, 11, AXIS)
	var turns: PackedInt32Array = chart.turns
	draw_string(font, Vector2(r.position.x, r.end.y + 12), "turn %d" % turns[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 11, AXIS)
	draw_string(font, Vector2(r.end.x - 50, r.end.y + 12), "turn %d" % turns[n - 1], HORIZONTAL_ALIGNMENT_LEFT, -1, 11, AXIS)
	var s := _series()
	for seat in s.size():
		var vals: PackedInt32Array = s[seat]
		var pts := PackedVector2Array()
		for i in n:
			pts.append(Vector2(_x_of(i, n, r), r.end.y - r.size.y * vals[i] / mx))
		if pts.size() >= 2:
			var col: Color = colours[seat] if seat < colours.size() else MapView.seat_colour(seat)
			draw_polyline(pts, col, 2.0, true)
	# Marker: the last turn_end at or before the position shown.
	var positions: PackedInt32Array = chart.positions
	var k := -1
	for i in n:
		if positions[i] <= current_pos:
			k = i
	if k >= 0:
		var x := _x_of(k, n, r)
		draw_line(Vector2(x, r.position.y), Vector2(x, r.end.y), MARKER, 1.0)
	if _hover_i >= 0:
		var x := _x_of(_hover_i, n, r)
		draw_line(Vector2(x, r.position.y), Vector2(x, r.end.y), Color(AXIS, 0.6), 1.0)
