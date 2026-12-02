## Lines and markers drawn with _draw(): adjacency edges and territory nodes on maps without
## shapes, crossings over water on maps with shapes, and sea zones with their links (as the
## web viewer's map.js and seamap.js draw them). Widths are in screen pixels via set_zoom().
extends Node2D

const EDGE := Color("#b9b8b2")
const EDGE_CROSS := Color("#8e8d88")
const SEA := Color("#2f73b0")
const NODE_STROKE := Color("#fcfcfb")
const HIGHLIGHT := Color("#0b0b0b")

var data: MapData
var r := 10.0
var zoom := 1.0
var hovered := -1
var selected := -1
## Owner colours per territory (replays); empty: region colours.
var node_colours := PackedColorArray()


func setup(md: MapData, node_radius: float) -> void:
	data = md
	r = node_radius
	queue_redraw()


func set_zoom(z: float) -> void:
	zoom = z
	queue_redraw()


## Marker radii in map units: the map's node size, capped on screen when zoomed in.
func node_r() -> float:
	return minf(r, 30.0 / zoom)


func sea_r() -> float:
	return minf(r * 0.78, 22.0 / zoom)


func _draw() -> void:
	if data == null:
		return
	var px := 1.0 / zoom
	var nr := node_r()
	var sr := sea_r()
	var shaped := data.has_shapes()

	if not shaped:
		# Region halos, then edges (dashed between regions), as map.js does.
		for t in data.territory_count():
			var c: Color = MapView.region_colour(data.territory_region(t))
			c.a = 0.16
			draw_circle(data.territory_label_point(t), nr * 2.4, c)
		for e in data.adjacency():
			var a := data.territory_label_point(e.x)
			var b := data.territory_label_point(e.y)
			if data.territory_region(e.x) == data.territory_region(e.y):
				draw_line(a, b, EDGE, 2.0 * px, true)
			else:
				draw_dashed_line(a, b, EDGE_CROSS, 2.0 * px, 6.0 * px)
	else:
		for e in data.sea_lanes():
			draw_dashed_line(data.territory_label_point(e.x), data.territory_label_point(e.y), SEA, 1.6 * px, 5.0 * px)

	if data.has_sea_cells():
		# Seas with shapes: no graph, only hints for links the shapes don't show (cells that
		# don't touch, coasts that don't reach their sea's cell), and a small anchor dot.
		var hint := SEA
		hint.a = 0.45
		for e in data.sea_hint_links():
			draw_dashed_line(data.sea_position(e.x), data.sea_position(e.y), hint, 1.4 * px, 6.0 * px)
		for e in data.coast_hint_links():
			draw_dashed_line(data.territory_label_point(e.x), data.sea_position(e.y), hint, 1.2 * px, 4.0 * px)
		for z in data.sea_count():
			var p := data.sea_position(z)
			draw_circle(p, 3.0 * px, SEA)
	else:
		# Seas: sea-to-sea lanes (broad, faint), coast links (dashed), then the markers.
		var lane := SEA
		lane.a = 0.35
		for e in data.sea_adjacency():
			draw_line(data.sea_position(e.x), data.sea_position(e.y), lane, 3.0 * px, true)
		var coast := SEA
		coast.a = 0.7
		for e in data.coasts():
			draw_dashed_line(data.territory_label_point(e.x), data.sea_position(e.y), coast, 1.3 * px, 3.5 * px)
		for z in data.sea_count():
			var p := data.sea_position(z)
			draw_circle(p, sr, Color("#dbe9f5"))
			draw_arc(p, sr, 0, TAU, 32, SEA, 1.5 * px, true)
			_wave(p, sr * 0.54, 1.5 * px)

	if not shaped:
		for t in data.territory_count():
			var p := data.territory_label_point(t)
			draw_circle(p, nr, node_fill(t))
			var ring_col := HIGHLIGHT if t == selected else NODE_STROKE
			var w := (3.0 if t == selected or t == hovered else 1.5) * px
			draw_arc(p, nr, 0, TAU, 40, ring_col, w, true)


func node_fill(t: int) -> Color:
	if t < node_colours.size():
		return MapView.owner_fill(node_colours[t])
	return MapView.fill_colour(data.territory_region(t)).darkened(0.1)


func _wave(c: Vector2, w: float, width: float) -> void:
	var pts := PackedVector2Array()
	for i in 13:
		var x := -w + 2.0 * w * i / 12.0
		pts.append(c + Vector2(x, sin(i / 12.0 * TAU) * w * 0.3))
	draw_polyline(pts, SEA, width, true)
