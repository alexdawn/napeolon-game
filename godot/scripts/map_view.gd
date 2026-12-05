## Draws a map procedurally from a MapData (Rust): territory polygons, borders, labels, sea
## zones and links, or nodes and edges for maps without shapes. Drawing only: every number
## here (shapes, borders, which adjacencies are sea lanes, hit tests) comes from MapData.
class_name MapView
extends Node2D

const LinkLayer := preload("res://scripts/link_layer.gd")
const BadgeLayer := preload("res://scripts/badge_layer.gd")
const TrailLayer := preload("res://scripts/trail_layer.gd")
const ShipLayer := preload("res://scripts/ship_layer.gd")

## Seat colours (the web viewer's --seat-N, light theme); more seats get generated hues.
const SEAT_COLOURS := [
	Color("#2a78d6"), Color("#eb6834"), Color("#1baf7a"), Color("#eda100"),
	Color("#e87ba4"), Color("#008300"), Color("#6250d6"), Color("#e34948"),
]

## Flat region colours (the web viewer's --region-N palette), lightened for fills.
const REGION_COLOURS := [
	Color("#6b8fb3"), Color("#b3876b"), Color("#7aa37a"), Color("#a37aa3"),
	Color("#b3a36b"), Color("#6ba3a3"), Color("#a36b6b"), Color("#8a8a8a"),
]
const OUTLINE := Color(1, 1, 1, 0.85)
const COAST := Color("#77766f")
const REGION_BORDER := Color("#45443f")
const HIGHLIGHT := Color("#0b0b0b")
const LABEL_FONT_SIZE := 16

## Screen widths in pixels; Line2D widths are divided by the zoom to keep them constant.
const OUTLINE_PX := 0.8
const COAST_PX := 1.1
const REGION_BORDER_PX := 2.2
const HIGHLIGHT_PX := 2.5

var data: MapData
var node_radius := 10.0
var name_size := 11.0  # territory name size in map units (as the viewer sizes it)
var zoom := 1.0

var territory_nodes: Array[Node2D] = []  # per territory: parent of its Polygon2D pieces
var territory_labels: Array[Node2D] = []
var region_labels: Array[Node2D] = []
var sea_labels: Array[Node2D] = []
var lines: Array[Line2D] = []  # every Line2D, with its screen width in meta "px"
var links: LinkLayer
var badges: BadgeLayer
var trail: TrailLayer
var ships: ShipLayer
## Owner colours per territory (replays), or empty for region colours.
var territory_colours := PackedColorArray()
var hovered := -1
var selected := -1
var _highlight: Node2D
## Sea zone shapes (playtest 2): a Polygon2D per sea cell under the land, its outline, and
## ring outlines for highlighted seas (all drawn under the land, so only water shows).
var sea_polys: Array[Polygon2D] = []
var _sea_rings: Node2D
var _parchment: Sprite2D


static func region_colour(r: int) -> Color:
	return REGION_COLOURS[posmod(r, REGION_COLOURS.size())]


static func fill_colour(r: int) -> Color:
	return region_colour(r).lerp(Color.WHITE, 0.35)


static func seat_colour(seat: int) -> Color:
	if seat < 0:
		return Color("#9a9a96")
	if seat < SEAT_COLOURS.size():
		return SEAT_COLOURS[seat]
	return Color.from_hsv(fmod(seat * 137.5, 360.0) / 360.0, 0.55, 0.75)


## A territory fill for an owner colour: lighter, so borders, names and badges stay readable.
static func owner_fill(c: Color) -> Color:
	return c.lerp(Color.WHITE, 0.42)


## Remove everything and draw `md`.
func build(md: MapData) -> void:
	for c in get_children():
		remove_child(c)
		c.queue_free()
	territory_nodes.clear()
	_sea_rings = null
	_parchment = null
	territory_colours = PackedColorArray()
	territory_labels.clear()
	region_labels.clear()
	sea_labels.clear()
	lines.clear()
	hovered = -1
	selected = -1
	data = md
	node_radius = md.node_radius()
	var spacing := node_radius / 0.32
	name_size = clampf(spacing * 0.2, 7.0, 13.0) if md.has_shapes() else 11.5

	sea_polys.clear()
	if md.has_sea_cells():
		_build_seas(md)
	var shapes := _layer("Shapes")
	if md.has_shapes():
		_parchment = _parchment_overlay(md)
		add_child(_parchment)
	var outlines := _layer("Outlines")
	var borders := _layer("Borders")
	links = LinkLayer.new()
	links.name = "Links"
	add_child(links)
	_highlight = _layer("Highlight")
	var labels := _layer("Labels")
	trail = TrailLayer.new()
	trail.name = "Trail"
	trail.data = md
	add_child(trail)
	badges = BadgeLayer.new()
	badges.name = "Badges"
	badges.data = self
	add_child(badges)
	ships = ShipLayer.new()
	ships.name = "Ships"
	ships.data = md
	add_child(ships)

	var n := md.territory_count()
	for t in n:
		var tn := Node2D.new()
		tn.name = "T%d" % t
		shapes.add_child(tn)
		territory_nodes.append(tn)
		var col := fill_colour(md.territory_region(t))
		for k in md.territory_piece_count(t):
			tn.add_child(_polygon(md.territory_piece_points(t, k), md.territory_piece_triangles(t, k), col))
		for ring in md.territory_rings(t):
			outlines.add_child(_line(ring, OUTLINE, OUTLINE_PX, true))
	for l in md.coast_lines():
		borders.add_child(_line(l, COAST, COAST_PX, false))
	for l in md.region_border_lines():
		borders.add_child(_line(l, REGION_BORDER, REGION_BORDER_PX, false))
	links.setup(md, node_radius)

	# Labels: territories at their label point (below the node on node maps), seas under
	# their marker, regions at the centre of their label points (above them on node maps).
	for t in n:
		var lab := _label(md.territory_name(t), md.territory_label_point(t), Color("#1d1d1b"))
		lab.name = "L%d" % t
		labels.add_child(lab)
		territory_labels.append(lab)
	for z in md.sea_count():
		var lab := _label(md.sea_name(z), md.sea_position(z), Color("#1f5f96"))
		labels.add_child(lab)
		sea_labels.append(lab)
	for r in md.region_count():
		var mem := md.region_members(r)
		var c := Vector2.ZERO
		var top := INF
		for t in mem:
			var p := md.territory_label_point(t)
			c += p
			top = minf(top, p.y)
		c /= maxf(1.0, mem.size())
		if not md.has_shapes():
			c.y = top - node_radius * 1.6 - 10.0
		var lab := _label(md.region_name(r).to_upper(), c, region_colour(r).darkened(0.45))
		labels.add_child(lab)
		region_labels.append(lab)
	set_zoom(zoom)


## Water first: a background over the whole map (the open sea), then each sea's cell in a
## slightly different blue with a faint dashed edge. The land drawn over it clips them.
func _build_seas(md: MapData) -> void:
	var seas := _layer("Seas")
	var sz := md.get_size()
	var pad := maxf(sz.x, sz.y) * 1.5
	var bg := PackedVector2Array([Vector2(-pad, -pad), Vector2(sz.x + pad, -pad), Vector2(sz.x + pad, sz.y + pad), Vector2(-pad, sz.y + pad)])
	seas.add_child(_polygon(bg, PackedInt32Array([0, 1, 2, 0, 2, 3]), OPEN_SEA))
	for z in md.sea_count():
		var cell := md.sea_cell(z)
		var p := Polygon2D.new()
		p.polygon = cell
		p.color = sea_fill(z)
		seas.add_child(p)
		sea_polys.append(p)
	for z in md.sea_count():
		var cell := md.sea_cell(z)
		if cell.size() >= 3:
			seas.add_child(_line(cell, SEA_EDGE, 1.6, true))
	_sea_rings = Node2D.new()
	_sea_rings.name = "SeaRings"
	seas.add_child(_sea_rings)


const OPEN_SEA := Color("#a9c6dd")
const SEA_EDGE := Color(1, 1, 1, 0.8)


## A sea cell's water colour: alternating light blues so neighbouring seas read apart.
static func sea_fill(z: int) -> Color:
	var base := Color("#b4d2ea")
	return base.darkened(0.06) if z % 3 == 1 else (base.lightened(0.16) if z % 3 == 2 else base)


## Highlight seas (play: the selected group's sea, sail targets, build seas): the cell is
## tinted and outlined in the ring colour. zone -> Color.
func set_sea_rings(r: Dictionary) -> void:
	if _sea_rings == null:
		return
	for c in _sea_rings.get_children():
		lines.erase(c)
		c.queue_free()
	for z in sea_polys.size():
		var col: Color = r.get(z, Color.TRANSPARENT)
		# A dark ring colour (the selection) lightens the water instead of darkening it.
		var tint := Color.WHITE if col.get_luminance() < 0.25 else col
		sea_polys[z].color = sea_fill(z).lerp(tint, 0.3 if tint == Color.WHITE else 0.22) if r.has(z) else sea_fill(z)
		if r.has(z):
			var cell := data.sea_cell(z)
			if cell.size() >= 3:
				_sea_rings.add_child(_line(cell, col, 2.0, true))


## The sea under a map position: a sea marker within `radius` (map units), else the water
## cell (no territory there), else -1.
func sea_at(mp: Vector2, radius: float) -> int:
	if data == null or data.sea_count() == 0:
		return -1
	var pill := ships.zone_at(mp) if ships != null else -1
	if pill >= 0:
		return pill
	var z := data.sea_at(mp, radius)
	if z >= 0 or not data.has_sea_cells():
		return z
	return data.sea_cell_at(mp)


## A paper texture over the fills (multiplied, so colours stay and get a grain and warm
## mottling), under the borders and labels. Generated once from noise.
static var _paper_tex: Texture2D


static func paper_texture() -> Texture2D:
	if _paper_tex != null:
		return _paper_tex
	var n := 256
	var fine := FastNoiseLite.new()
	fine.seed = 7
	fine.frequency = 0.09
	fine.fractal_octaves = 3
	var broad := FastNoiseLite.new()
	broad.seed = 11
	broad.frequency = 0.012
	broad.fractal_octaves = 4
	var img := Image.create(n, n, false, Image.FORMAT_RGB8)
	var warm := Color("#efe2c2")
	for y in n:
		for x in n:
			# Tileable: sample a torus.
			var ax := TAU * x / n
			var ay := TAU * y / n
			var r := n / TAU
			var f := fine.get_noise_3d(cos(ax) * r, sin(ax) * r, cos(ay) * r + sin(ay) * 3.0)
			var b := broad.get_noise_3d(cos(ax) * r, sin(ax) * r, sin(ay) * r)
			var v := clampf(0.955 + 0.03 * f + 0.04 * b, 0.86, 1.0)
			img.set_pixel(x, y, Color(1, 1, 1).lerp(warm, 0.3 + 0.3 * (1.0 - v)) * Color(v, v, v))
	_paper_tex = ImageTexture.create_from_image(img)
	return _paper_tex


func _parchment_overlay(md: MapData) -> Sprite2D:
	var sp := Sprite2D.new()
	sp.name = "Parchment"
	sp.texture = paper_texture()
	sp.centered = false
	sp.region_enabled = true
	sp.texture_repeat = CanvasItem.TEXTURE_REPEAT_ENABLED
	var sz := md.get_size()
	var pad := maxf(sz.x, sz.y) * 1.5
	# The texture repeats every ~180 map units at one texel per 0.7 units.
	var k := 0.7
	sp.scale = Vector2(k, k)
	sp.position = Vector2(-pad, -pad)
	sp.region_rect = Rect2(0, 0, (sz.x + 2 * pad) / k, (sz.y + 2 * pad) / k)
	var mat := CanvasItemMaterial.new()
	mat.blend_mode = CanvasItemMaterial.BLEND_MODE_MUL
	sp.material = mat
	return sp


## Keep line widths and label sizes constant on screen, and thin out labels when zoomed out.
func set_zoom(z: float) -> void:
	zoom = z
	for l in lines:
		l.width = l.get_meta("px") / z
	if links == null or data == null:
		return
	links.set_zoom(z)
	badges.set_zoom(z)
	trail.set_zoom(z)
	ships.set_zoom(z)
	var name_px := minf(14.0, name_size * z)
	var show_names := name_px >= 7.0 or not data.has_shapes()
	var label_scale := Vector2.ONE * (maxf(name_px, 9.0) / LABEL_FONT_SIZE / z)
	# Names sit on the label point (shape maps) or under the marker (nodes and seas).
	var below := 0.0 if data.has_shapes() else links.node_r() + 9.0 / z
	# With army badges on a shape map, the name sits above the label point, the badge below.
	if data.has_shapes() and not badges.counts.is_empty():
		below = -9.0 / z
	for t in territory_labels.size():
		var lab := territory_labels[t]
		lab.visible = show_names
		lab.scale = label_scale
		lab.position = data.territory_label_point(t) + Vector2(0, below)
	for zi in sea_labels.size():
		var lab := sea_labels[zi]
		lab.visible = show_names
		lab.scale = label_scale
		lab.position = data.sea_position(zi) + Vector2(0, links.sea_r() + 9.0 / z)
	for lab in region_labels:
		# Region names stand in for territory names when those are hidden (shape maps).
		lab.visible = not show_names or not data.has_shapes()
		lab.scale = Vector2.ONE * (12.0 / LABEL_FONT_SIZE / z)


## Hover feedback: lighten the territory under the mouse.
func set_hovered(t: int) -> void:
	if t == hovered:
		return
	if hovered >= 0 and hovered < territory_nodes.size():
		territory_nodes[hovered].modulate = Color.WHITE
	hovered = t
	if t >= 0 and t < territory_nodes.size():
		territory_nodes[t].modulate = Color(1.12, 1.12, 1.12)
	links.hovered = t
	links.queue_redraw()


## Selection outline (the territory's rings, or its node on node maps).
func set_selected(t: int) -> void:
	selected = t
	for c in _highlight.get_children():
		lines.erase(c)
		c.queue_free()
	links.selected = t
	links.queue_redraw()
	if t < 0 or data == null:
		return
	for ring in data.territory_rings(t):
		_highlight.add_child(_line(ring, HIGHLIGHT, HIGHLIGHT_PX, true))
	set_zoom(zoom)


## Value layer (playtest 2: income and forage): per territory values drawn as a gradient over
## the fills, low to high; empty: off. `value_range` is [low, high] of the scale.
var value_layer := PackedInt32Array()
var value_gradient: Gradient
var value_range := Vector2i.ZERO


## Colour provinces by value (income, forage) on a gradient (`grad`, low to high); an empty
## array turns it off. Returns [min, max] of the values.
func set_value_layer(values: PackedInt32Array, grad: Gradient, fixed := Vector2i.ZERO) -> Vector2i:
	value_layer = values
	value_gradient = grad
	var lo := 1 << 30
	var hi := -(1 << 30)
	for v in values:
		lo = mini(lo, v)
		hi = maxi(hi, v)
	value_range = Vector2i(lo, hi) if not values.is_empty() else Vector2i.ZERO
	if fixed != Vector2i.ZERO:
		value_range = fixed  # a fixed scale (supply: centred on 0)
	set_territory_colours(territory_colours)
	return value_range


func _value_colour(t: int, base: Color) -> Color:
	if value_layer.is_empty() or t >= value_layer.size() or value_gradient == null:
		return base
	var span := maxf(1.0, float(value_range.y - value_range.x))
	var c := value_gradient.sample((value_layer[t] - value_range.x) / span)
	# Keep a hint of the owner's colour.
	return c.lerp(base, 0.18)


## Owner colours per territory (replays). Shape maps recolour their polygons; node maps
## their nodes. An empty array goes back to region colours.
func set_territory_colours(cols: PackedColorArray) -> void:
	territory_colours = cols
	for t in territory_nodes.size():
		var c := owner_fill(cols[t]) if t < cols.size() else fill_colour(data.territory_region(t))
		c = _value_colour(t, c)
		for p in territory_nodes[t].get_children():
			(p as Polygon2D).color = c
	links.node_colours = cols
	links.queue_redraw()


## Army counts per territory, badge colours, and the territories to ring (changed by the
## last action). Empty counts hide the badges.
func set_badges(counts: PackedInt32Array, cols: PackedColorArray, changed: PackedInt32Array) -> void:
	var was_empty := badges.counts.is_empty()
	badges.offset_px = Vector2(0, 9) if data.has_shapes() else Vector2.ZERO
	badges.set_badges(counts, cols, changed)
	if was_empty != counts.is_empty():
		set_zoom(zoom)


## The fill colour territory t is drawn with (its first polygon, or its node colour).
func territory_fill(t: int) -> Color:
	if data.has_shapes() and territory_nodes[t].get_child_count() > 0:
		return (territory_nodes[t].get_child(0) as Polygon2D).color
	return links.node_fill(t)


func map_rect() -> Rect2:
	return Rect2(Vector2.ZERO, data.get_size()) if data else Rect2(0, 0, 1000, 700)


func count_polygons() -> int:
	var k := 0
	for tn in territory_nodes:
		k += tn.get_child_count()
	return k


func _layer(n: String) -> Node2D:
	var l := Node2D.new()
	l.name = n
	add_child(l)
	return l


func _polygon(points: PackedVector2Array, tris: PackedInt32Array, col: Color) -> Polygon2D:
	var p := Polygon2D.new()
	p.polygon = points
	var polys := []
	for i in range(0, tris.size(), 3):
		polys.append(PackedInt32Array([tris[i], tris[i + 1], tris[i + 2]]))
	p.polygons = polys
	p.color = col
	return p


func _line(points: PackedVector2Array, col: Color, px: float, closed: bool) -> Line2D:
	var l := Line2D.new()
	l.points = points
	l.closed = closed
	l.default_color = col
	l.joint_mode = Line2D.LINE_JOINT_ROUND
	l.set_meta("px", px)
	l.width = px / zoom
	lines.append(l)
	return l


## A label centred on `at`, drawn at a fixed font size and scaled by set_zoom().
func _label(text: String, at: Vector2, col: Color) -> Node2D:
	var holder := Node2D.new()
	holder.position = at
	var l := Label.new()
	l.text = text
	l.add_theme_font_size_override("font_size", LABEL_FONT_SIZE)
	l.add_theme_color_override("font_color", col)
	l.add_theme_color_override("font_outline_color", Color(1, 1, 1, 0.9))
	l.add_theme_constant_override("outline_size", 5)
	l.mouse_filter = Control.MOUSE_FILTER_IGNORE
	holder.add_child(l)
	l.reset_size()
	l.position = -l.size * 0.5
	return holder
