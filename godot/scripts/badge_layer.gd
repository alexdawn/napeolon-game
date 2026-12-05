## Army count badges, one per territory, drawn with _draw() at a constant screen size: a disc
## in the owner's colour with the count, ringed in black when the last action changed it.
## With unit types, a small bar under the badge splits the count into infantry, cavalry and
## artillery (only where there is cavalry or artillery). Each army (marshal) on the territory
## gets a tag under the badge with the marshal's name and its size, "Masséna ⚔12"; several
## armies sit side by side (playtest 2). Spent armies are darkened.
extends Node2D

const BAR_H_PX := 4.0
const UNIT_COLOURS := [Color("#f1ede2"), Color("#e0a526"), Color("#8a2f2f")]  # inf, cav, art
const MARSHAL_R_PX := 9.0
## Counters with an army (marshal) are drawn larger than plain garrisons.
const ARMY_SCALE := 1.3
const WARN := Color("#ff3b30")
const STAR := Color("#f5c542")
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
var marshals := {}  # territory -> {"names", "units", "ids", "colour", "colours", "guests"} (markers_from)
## Hover targets drawn last frame: [Rect2 (map units), territory, army index (-1: the badge)].
var hits: Array = []
## Play (M6): forage limits per territory for the overlay (empty: off).
var forage := PackedInt32Array()
## Play: rings around badges, territory -> Color (sources, targets, the selection).
var rings := {}
## Play (playtest round): over-forage warnings (territory -> true), dimmed counters (nothing
## can move or attack from there) and spent marshals (territory -> true), victory cities
## (territory -> name, a star), province income for the overlay (empty: off).
var warnings := {}
var dimmed := {}
var spent := {}
var vp := {}
var income := PackedInt32Array()
## Balance round: fortresses, territory -> {walls, active}: a tower right of the badge with
## the wall count (greyed out while home-only walls are held by another nation).
var fortresses := {}
## Diplomacy: land of powers that granted military access (territory -> true), shown with a
## dashed pale-blue ring while an army is selected.
var access := {}
const ACCESS := Color("#8fc3ea")
## Playtest 3: a value layer's number per territory, drawn large over the province while the
## counters shrink (income: province points; supply: forage available minus units, signed,
## shortfalls in red). Empty: off.
var layer_values := PackedInt32Array()
var layer_signed := false
const LAYER_SHRINK := 0.62
## Playtest 3: territories whose units take attrition (over the forage limit): a skull and
## crossbones beside the counter, with the red glow.
var skulls := {}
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


func set_warnings(w: Dictionary) -> void:
	warnings = w
	queue_redraw()


func set_dimmed(d: Dictionary, s: Dictionary) -> void:
	dimmed = d
	spent = s
	queue_redraw()


func set_vp(cities: Dictionary) -> void:
	vp = cities
	queue_redraw()


func set_fortresses(f: Dictionary) -> void:
	fortresses = f
	queue_redraw()


func set_income(inc: PackedInt32Array) -> void:
	income = inc
	queue_redraw()


## The badge radius drawn for t (armies larger than garrisons).
func radius(t: int) -> float:
	var text := str(counts[t]) if t >= 0 and t < counts.size() else ""
	var r := RADIUS_PX + maxf(0.0, text.length() - 2) * 3.5
	r = r * ARMY_SCALE if marshals.has(t) else r
	return r * LAYER_SHRINK if not layer_values.is_empty() else r


func set_layer(values: PackedInt32Array, signed := false) -> void:
	layer_values = values
	layer_signed = signed
	queue_redraw()


func set_skulls(sk: Dictionary) -> void:
	skulls = sk
	queue_redraw()


## The text a value layer shows on t ("" for none): "7", or "+3" / "−2" when signed.
func layer_text(t: int) -> String:
	if t < 0 or t >= layer_values.size():
		return ""
	var v := layer_values[t]
	if not layer_signed:
		return str(v) if v > 0 else ""
	return "+%d" % v if v > 0 else ("−%d" % -v if v < 0 else "0")


func set_rings(r: Dictionary) -> void:
	rings = r
	queue_redraw()


func set_access(a: Dictionary) -> void:
	if a == access:
		return
	access = a
	queue_redraw()


func set_units(cav: PackedInt32Array, art: PackedInt32Array) -> void:
	cavalry = cav
	artillery = art
	queue_redraw()


## Marker data from a board's marshals: territory -> {names, units, ids, colour, colours,
## guests} (parallel arrays, one entry per army on the territory). With `owners` (the board's
## territory owners), an army standing in another power's land is a guest (standing access):
## its tag keeps its own colour and gets a "guest" mark.
static func markers_from(list: Array, name_of: Callable, colour_of: Callable, owners := PackedInt32Array()) -> Dictionary:
	var out := {}
	for m in list:
		if m.get("territory") == null:
			continue
		var t := int(m.territory)
		var owner := int(m.get("owner", -1))
		if not out.has(t):
			out[t] = {"names": PackedStringArray(), "units": PackedInt32Array(), "ids": PackedInt32Array(),
				"colour": colour_of.call(owner), "colours": PackedColorArray(), "guests": []}
		out[t].names.append(name_of.call(int(m.id)))
		out[t].units.append(int(m.get("units", 0)) if m.get("units") != null else 0)
		out[t].ids.append(int(m.id))
		out[t].colours.append(colour_of.call(owner))
		out[t].guests.append(t < owners.size() and owner >= 0 and owners[t] != owner)
	return out


## Armies at sea from a board: zone -> [{name, units, owner, colour}] (each marshal aboard, at
## the sea of his army's transports).
static func armies_at_sea(board: Dictionary, name_of: Callable, colour_of: Callable) -> Dictionary:
	var zone_of := {}
	for sh in board.get("ships", []):
		if int(sh.get("marshal", -1)) >= 0:
			zone_of[int(sh.marshal)] = int(sh.zone)
	var out := {}
	for m in board.get("marshals", []):
		var id := int(m.id)
		if not zone_of.has(id) or not bool(m.get("aboard", false)):
			continue
		var z: int = zone_of[id]
		if not out.has(z):
			out[z] = []
		out[z].append({"name": name_of.call(id), "units": int(m.get("units", 0)), "owner": int(m.get("owner", -1)),
			"colour": colour_of.call(int(m.get("owner", -1)))})
	return out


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
	var p := data.data.territory_label_point(t) + offset_px / zoom
	return p + _layer_offset() / zoom if not layer_values.is_empty() else p


func _draw() -> void:
	if data == null or data.data == null or counts.is_empty():
		return
	var font := ThemeDB.fallback_font
	var inv := Vector2.ONE / zoom
	hits.clear()
	for t in mini(counts.size(), data.data.territory_count()):
		var text := str(counts[t])
		var r := radius(t)
		var army := marshals.has(t)
		var layer_on := not layer_values.is_empty()
		if layer_on:
			# The layer's number large at the province's centre; the counter small below it.
			draw_set_transform(data.data.territory_label_point(t) + offset_px / zoom, 0.0, inv)
			_layer_number(t, font)
		draw_set_transform(badge_position(t), 0.0, inv)
		var col: Color = colours[t] if t < colours.size() else Color.GRAY
		if dimmed.has(t):
			col = col.lerp(Color(0.35, 0.35, 0.35), 0.45)
		if warnings.has(t):
			# Over the forage limit: a red glow.
			for k in 3:
				draw_circle(Vector2.ZERO, r + 9.0 - k * 2.5, Color(WARN, 0.18 + 0.12 * k))
			draw_arc(Vector2.ZERO, r + 2.5, 0, TAU, 32, WARN, 2.5, true)
		draw_circle(Vector2.ZERO, r, col)
		if access.has(t) and not rings.has(t):
			for k in 8:
				var a0 := TAU * k / 8.0
				draw_arc(Vector2.ZERO, r + 4.0, a0, a0 + TAU / 16.0, 6, ACCESS, 2.0, true)
		if rings.has(t):
			draw_arc(Vector2.ZERO, r + 4.0, 0, TAU, 32, rings[t], 3.0, true)
		if changed.has(t):
			draw_arc(Vector2.ZERO, r + 1.5, 0, TAU, 32, CHANGED, 3.0, true)
		else:
			draw_arc(Vector2.ZERO, r, 0, TAU, 32, RING, 1.5, true)
		var size := font.get_string_size(text, HORIZONTAL_ALIGNMENT_CENTER, -1, FONT_PX)
		var fg := Color.WHITE if col.get_luminance() < 0.62 else Color("#1d1d1b")
		var fpx := int(round(FONT_PX * (1.25 if army else 1.0) * (LAYER_SHRINK + 0.1 if layer_on else 1.0)))
		size = font.get_string_size(text, HORIZONTAL_ALIGNMENT_CENTER, -1, fpx)
		draw_string(font, Vector2(-size.x * 0.5, (font.get_ascent(fpx) - font.get_descent(fpx)) * 0.5), text,
			HORIZONTAL_ALIGNMENT_LEFT, -1, fpx, fg)
		var has_bar := t < cavalry.size() and counts[t] > 0 and (cavalry[t] + artillery[t] > 0 or army)
		if has_bar:
			_unit_bar(r, unit_mix(t))
		if vp.has(t):
			_star(Vector2(-r - 5.0, -r + 3.0), 6.5)
		if fortresses.has(t):
			_tower(Vector2(r + 7.0, -r + 4.0), fortresses[t], font)
		if skulls.has(t):
			_skull(Vector2(-r - 9.0, r - 4.0))
		if not layer_on and t < income.size() and income[t] > 0:
			var it := "+%d" % income[t]
			var isz := font.get_string_size(it, HORIZONTAL_ALIGNMENT_CENTER, -1, 11)
			var ir := Rect2(-isz.x * 0.5 - 4, -r - 18, isz.x + 8, 14)
			draw_rect(ir, Color("#f6eed6"))
			draw_rect(ir, Color("#8a6d1f"), false, 1.0)
			draw_string(font, Vector2(-isz.x * 0.5, -r - 7), it, HORIZONTAL_ALIGNMENT_LEFT, -1, 11, Color("#5b4512"))
		if not layer_on and t < forage.size():
			var ft := "≤%d" % forage[t]
			var fcol := Color("#e34948") if counts[t] > forage[t] else Color("#2a6d3c")
			var fs := font.get_string_size(ft, HORIZONTAL_ALIGNMENT_CENTER, -1, 10)
			draw_rect(Rect2(-r - fs.x - 6, -6, fs.x + 4, 12), Color(1, 1, 1, 0.85))
			draw_string(font, Vector2(-r - fs.x - 4, 4), ft, HORIZONTAL_ALIGNMENT_LEFT, -1, 10, fcol)
		var bp := badge_position(t)
		hits.append([Rect2(bp - Vector2(r, r) / zoom, Vector2(2 * r, 2 * r) / zoom), t, -1])
		if marshals.has(t):
			_army_tags(t, r, marshals[t], font, has_bar)
	draw_set_transform(Vector2.ZERO, 0.0, Vector2.ONE)


## Map position of territory t's badge centre with a value layer on (moved below the number).
func _layer_offset() -> Vector2:
	return Vector2(0, 12)


## A value layer's number, large, outlined, at the transform's origin.
func _layer_number(t: int, font: Font) -> void:
	var txt := layer_text(t)
	if txt == "":
		return
	var px := 19
	var v := layer_values[t]
	var col := Color("#5b3a08")
	if layer_signed:
		col = Color("#c0392b") if v < 0 else (Color("#1e6b34") if v > 0 else Color("#5a5a56"))
	var sz := font.get_string_size(txt, HORIZONTAL_ALIGNMENT_LEFT, -1, px)
	# A parchment pill above the label point, so the province name stays readable.
	var rect := Rect2(-sz.x * 0.5 - 5.0, -26.0, sz.x + 10.0, 22.0)
	var bg := Color("#fff4f0") if layer_signed and v < 0 else Color(0.99, 0.96, 0.88)
	draw_rect(rect, Color(bg, 0.93))
	draw_rect(rect, col, false, 2.0 if layer_signed and v < 0 else 1.0)
	draw_string(font, Vector2(-sz.x * 0.5, -9.0), txt, HORIZONTAL_ALIGNMENT_LEFT, -1, px, col)


## A small skull and crossbones (units taking attrition).
func _skull(c: Vector2) -> void:
	var bone := Color("#f4efe1")
	var edge := Color("#1d1d1b")
	for d in [Vector2(1, 1), Vector2(1, -1)]:
		var a: Vector2 = c + Vector2(-5.5, -5.5 + 3.0) * d + Vector2(0, 2.5)
		var b: Vector2 = c + Vector2(5.5, 5.5 + 3.0) * d + Vector2(0, 2.5)
		draw_line(a, b, edge, 3.6, true)
		draw_line(a, b, bone, 2.0, true)
	draw_circle(c + Vector2(0, -1.5), 5.2, edge)
	draw_circle(c + Vector2(0, -1.5), 4.3, bone)
	draw_rect(Rect2(c + Vector2(-2.5, 1.5), Vector2(5, 3)), bone)
	draw_circle(c + Vector2(-1.7, -2.0), 1.2, edge)
	draw_circle(c + Vector2(1.7, -2.0), 1.2, edge)
	draw_line(c + Vector2(0, 0.5), c + Vector2(0, 2.0), edge, 1.0)


## The counter under the mouse: {territory, army} (army: index into marshals[t].names, or -1
## for the territory's badge), or {} when none.
func counter_at(map_pos: Vector2) -> Dictionary:
	for i in range(hits.size() - 1, -1, -1):
		var h: Array = hits[i]
		if (h[0] as Rect2).has_point(map_pos):
			return {"territory": h[1], "army": h[2]}
	return {}


## A small crenellated tower (fortress) centred at c, with its wall count beside it.
func _tower(c: Vector2, f: Dictionary, font: Font) -> void:
	var on: bool = f.get("active", true)
	var stone := Color("#d8d0bc") if on else Color("#8d8a84")
	var edge := Color("#2b2b28")
	var w := 10.0
	var h := 11.0
	var x := c.x - w * 0.5
	var y := c.y - h * 0.5
	var pts := PackedVector2Array([Vector2(x, y + h), Vector2(x, y), Vector2(x + 2.5, y), Vector2(x + 2.5, y + 2.5),
		Vector2(x + 3.75, y + 2.5), Vector2(x + 3.75, y), Vector2(x + 6.25, y), Vector2(x + 6.25, y + 2.5),
		Vector2(x + 7.5, y + 2.5), Vector2(x + 7.5, y), Vector2(x + w, y), Vector2(x + w, y + h)])
	draw_colored_polygon(pts, stone)
	pts.append(pts[0])
	draw_polyline(pts, edge, 1.0, true)
	draw_rect(Rect2(c.x - 1.5, y + h - 4.0, 3.0, 4.0), edge)
	var txt := str(int(f.get("walls", 0)))
	draw_string_outline(font, Vector2(x + w + 1.0, y + h - 1.0), txt, HORIZONTAL_ALIGNMENT_LEFT, -1, 10, 3, Color(1, 1, 1, 0.9))
	draw_string(font, Vector2(x + w + 1.0, y + h - 1.0), txt, HORIZONTAL_ALIGNMENT_LEFT, -1, 10, edge if on else Color("#5a5a56"))


## A five-pointed star (victory city).
func _star(c: Vector2, rr: float) -> void:
	var pts := PackedVector2Array()
	for i in 10:
		var a := -PI / 2 + i * PI / 5
		pts.append(c + Vector2(cos(a), sin(a)) * (rr if i % 2 == 0 else rr * 0.45))
	draw_colored_polygon(pts, STAR)
	pts.append(pts[0])
	draw_polyline(pts, Color("#5b4512"), 1.0, true)


## Segmented bar under a badge of radius r: widths proportional to [inf, cav, art]; its length
## grows with the number of units (strength at a glance).
func _unit_bar(r: float, mix: PackedInt32Array) -> void:
	var total := maxi(1, mix[0] + mix[1] + mix[2])
	var w := clampf(6.0 * sqrt(float(total)), 14.0, 52.0)
	var x := -w * 0.5
	var y := r + 2.0
	draw_rect(Rect2(x - 1, y - 1, w + 2, BAR_H_PX + 2), Color("#1d1d1b"))
	for k in 3:
		var seg := w * mix[k] / total
		if seg > 0.0:
			draw_rect(Rect2(x, y, seg, BAR_H_PX), UNIT_COLOURS[k])
			x += seg


## Army tags under the badge, side by side: "Masséna ⚔12" per army, in the owner's colour
## with a gold edge (darkened when spent).
func _army_tags(t: int, r: float, m: Dictionary, font: Font, has_bar: bool) -> void:
	var names: PackedStringArray = m.names
	var sizes: PackedInt32Array = m.get("units", PackedInt32Array())
	var sp = spent.get(t, [])
	var px := 10
	var texts := PackedStringArray()
	var widths := PackedFloat32Array()
	var total := 0.0
	for i in names.size():
		var tx := names[i]
		if i < sizes.size() and sizes[i] > 0:
			tx += " ⚔%d" % sizes[i]
		texts.append(tx)
		var w := font.get_string_size(tx, HORIZONTAL_ALIGNMENT_CENTER, -1, px).x + 8.0
		widths.append(w)
		total += w
	total += 3.0 * maxf(0, names.size() - 1)
	var x := -total * 0.5
	var y := r + 3.0 + (BAR_H_PX + 2.0 if has_bar else 0.0)
	var bp := badge_position(t)
	for i in names.size():
		var is_spent: bool = (sp is bool and sp) or (sp is Array and (sp as Array).has(names[i]))
		var rect := Rect2(x, y, widths[i], 14.0)
		var cols: PackedColorArray = m.get("colours", PackedColorArray())
		var c: Color = cols[i] if i < cols.size() else m.colour
		var guest: bool = i < (m.get("guests", []) as Array).size() and m.guests[i]
		draw_rect(rect, c.darkened(0.62 if is_spent else 0.35))
		if guest:
			# A guest (standing access): pale-blue edge and a small "guest" mark above the tag.
			draw_rect(rect, ACCESS, false, 1.5)
			var gw := font.get_string_size("guest", HORIZONTAL_ALIGNMENT_LEFT, -1, 8).x + 4.0
			var gr := Rect2(x + widths[i] - gw, y - 9.0, gw, 9.0)
			draw_rect(gr, ACCESS)
			draw_string(font, Vector2(gr.position.x + 2.0, y - 2.0), "guest", HORIZONTAL_ALIGNMENT_LEFT, -1, 8, Color("#14324a"))
		else:
			draw_rect(rect, MARSHAL_RING.darkened(0.5) if is_spent else MARSHAL_RING, false, 1.0)
		draw_string(font, Vector2(x + 4.0, y + 7.0 + (font.get_ascent(px) - font.get_descent(px)) * 0.5), texts[i],
			HORIZONTAL_ALIGNMENT_LEFT, -1, px, Color(0.62, 0.62, 0.62) if is_spent else Color.WHITE)
		hits.append([Rect2(bp + rect.position / zoom, rect.size / zoom), t, i])
		x += widths[i] + 3.0
