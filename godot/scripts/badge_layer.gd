## Army count badges, one per territory, drawn with _draw() at a constant screen size: a disc
## in the owner's colour with the count, ringed in black when the last action changed it.
extends Node2D

const RADIUS_PX := 10.0
const FONT_PX := 12
const RING := Color(1, 1, 1, 0.95)
const CHANGED := Color("#0b0b0b")

var data: MapView
var counts := PackedInt32Array()
var colours := PackedColorArray()
var changed := {}  # territory -> true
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
	queue_redraw()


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
		if changed.has(t):
			draw_arc(Vector2.ZERO, r + 1.5, 0, TAU, 32, CHANGED, 3.0, true)
		else:
			draw_arc(Vector2.ZERO, r, 0, TAU, 32, RING, 1.5, true)
		var size := font.get_string_size(text, HORIZONTAL_ALIGNMENT_CENTER, -1, FONT_PX)
		var fg := Color.WHITE if col.get_luminance() < 0.62 else Color("#1d1d1b")
		draw_string(font, Vector2(-size.x * 0.5, (font.get_ascent(FONT_PX) - font.get_descent(FONT_PX)) * 0.5), text,
			HORIZONTAL_ALIGNMENT_LEFT, -1, FONT_PX, fg)
	draw_set_transform(Vector2.ZERO, 0.0, Vector2.ONE)
