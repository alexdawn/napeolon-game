## Ships on sea zones (M3), as the web viewer's seamap.js badges them: one pill per (zone,
## owner), "⚓2 ⛵1 (+5)" for fleets, transports and the armies aboard. The anchor and sail are
## drawn in the owner's colour on a parchment pill edged in that colour (playtest 2: emoji
## sails were red for everyone, unreadable on Britain's red).
## Several owners in one zone stack upwards. Constant screen size; data from the replay state's
## `ships` (or a live session's view).
extends Node2D

const FONT_PX := 11
const H_PX := 17.0
const FLEET_COLOUR := Color("#b9cde0")
const TRANSPORT_COLOUR := Color("#d9b77a")
const ARMY_RING := Color("#e8c14a")
const ICON_PX := 11.0
const PILL := Color("#f4ecd8")
const TEXT := Color("#1d1d1b")

var data: MapData
var zoom := 1.0
## zone -> Array of {owner, fleets, transports, cargo, colour}
var groups := {}
## Play: rings around sea markers, zone -> Color (selected group, move targets, build seas).
var rings := {}
## Armies at sea (phase 4): zone -> [{name, units, owner, colour}], drawn as army tags next
## to their owner's pill, like the army tags on land.
var armies := {}


## Pills and army tags drawn last frame: [Rect2 (map units), zone].
var hits: Array = []


## The sea whose pill (or army tag at sea) is under a map position, or -1.
func zone_at(mp: Vector2) -> int:
	for h in hits:
		if (h[0] as Rect2).has_point(mp):
			return int(h[1])
	return -1


func set_armies(a: Dictionary) -> void:
	armies = a
	queue_redraw()


func set_rings(r: Dictionary) -> void:
	rings = r
	queue_redraw()


## ships: [{id, owner, kind, zone, cargo}]; colours per seat.
func set_ships(ships: Array, colours: Array[Color]) -> void:
	groups.clear()
	var by_key := {}
	for s in ships:
		var z := int(s.zone)
		var o := int(s.owner)
		var key := z * 1000 + o
		if not by_key.has(key):
			var g := {"owner": o, "fleets": 0, "transports": 0, "cargo": 0,
				"colour": colours[o] if o >= 0 and o < colours.size() else MapView.seat_colour(o)}
			by_key[key] = g
			if not groups.has(z):
				groups[z] = []
			groups[z].append(g)
		var g: Dictionary = by_key[key]
		if str(s.kind) == "fleet":
			g.fleets += 1
		else:
			g.transports += 1
		g.cargo += int(s.cargo)
	queue_redraw()


func set_zoom(z: float) -> void:
	zoom = z
	queue_redraw()


## Tooltip text: "2 fleets, 1 transport (+5 aboard)".
static func group_words(g: Dictionary) -> String:
	var parts := PackedStringArray()
	if g.fleets > 0:
		parts.append("%d fleet%s" % [g.fleets, "" if g.fleets == 1 else "s"])
	if g.transports > 0:
		parts.append("%d transport%s" % [g.transports, "" if g.transports == 1 else "s"])
	var t := ", ".join(parts)
	if g.cargo > 0:
		t += " (+%d aboard)" % g.cargo
	return t


static func group_text(g: Dictionary) -> String:
	var parts := PackedStringArray()
	if g.fleets > 0:
		parts.append("⚓%d" % g.fleets)
	if g.transports > 0:
		parts.append("⛵%d" % g.transports)
	var t := " ".join(parts)
	if g.cargo > 0:
		t += " (+%d)" % g.cargo
	return t


## A strip along the pill's bottom edge: fleets (steel) and transports (sand), its length
## growing with the number of ships (the navy's strength at a glance).
func _composition_bar(rect: Rect2, g: Dictionary) -> void:
	var n: int = int(g.fleets) + int(g.transports)
	if n <= 0:
		return
	var w := rect.size.x * clampf(0.35 + 0.13 * n, 0.35, 1.0)
	var y := rect.end.y - 3.0
	var fw := w * float(g.fleets) / n
	draw_rect(Rect2(rect.position.x, y, fw, 3.0), FLEET_COLOUR)
	draw_rect(Rect2(rect.position.x + fw, y, w - fw, 3.0), TRANSPORT_COLOUR)


## The ship groups in zone z as text lines (for the tooltip).
func zone_lines(z: int, names: PackedStringArray) -> PackedStringArray:
	var out := PackedStringArray()
	for g in groups.get(z, []):
		var o: int = g.owner
		out.append("%s: %s" % [names[o] if o < names.size() else "?", group_words(g)])
		for a in armies.get(z, []):
			if int(a.owner) == o:
				out.append("    %s's army aboard: %d" % [a.name, int(a.units)])
	return out


func _draw() -> void:
	if data == null:
		return
	var font := ThemeDB.fallback_font
	var inv := Vector2.ONE / zoom
	hits.clear()
	for z in rings:
		draw_set_transform(data.sea_position(z), 0.0, inv)
		draw_arc(Vector2.ZERO, 17.0, 0, TAU, 32, rings[z], 3.0, true)
	for z in groups:
		var list: Array = groups[z]
		var base := data.sea_position(z)
		for i in list.size():
			var g: Dictionary = list[i]
			var col: Color = g.colour
			var ink := col if col.get_luminance() < 0.55 else col.darkened(0.35)
			# Icon, count; icon, count; cargo.
			var parts := []
			if g.fleets > 0:
				parts.append(["anchor", str(g.fleets)])
			if g.transports > 0:
				parts.append(["sail", str(g.transports)])
			var cargo_t := " (+%d)" % g.cargo if g.cargo > 0 else ""
			var w := 6.0
			for pt in parts:
				w += ICON_PX + 1.0 + font.get_string_size(pt[1], HORIZONTAL_ALIGNMENT_LEFT, -1, FONT_PX).x + 4.0
			w += font.get_string_size(cargo_t, HORIZONTAL_ALIGNMENT_LEFT, -1, FONT_PX).x + 2.0
			draw_set_transform(base, 0.0, inv)
			# To the right of the sea marker, several owners stacked downwards.
			var y := -H_PX * 0.5 + i * (H_PX + 2.0)
			var x0 := 18.0
			var rect := Rect2(x0, y, w, H_PX)
			draw_rect(rect, PILL)
			hits.append([Rect2(base + rect.position / zoom, rect.size / zoom), z])
			_composition_bar(rect, g)
			draw_rect(rect, ink, false, 2.0)
			var ty := y + H_PX * 0.5 - 1.0 + (font.get_ascent(FONT_PX) - font.get_descent(FONT_PX)) * 0.5
			var x := x0 + 5.0
			for pt in parts:
				var c := Vector2(x + ICON_PX * 0.5, y + H_PX * 0.5 - 1.0)
				if pt[0] == "anchor":
					_anchor(c, ink)
				else:
					_sail(c, ink)
				x += ICON_PX + 1.0
				draw_string(font, Vector2(x, ty), pt[1], HORIZONTAL_ALIGNMENT_LEFT, -1, FONT_PX, TEXT)
				x += font.get_string_size(pt[1], HORIZONTAL_ALIGNMENT_LEFT, -1, FONT_PX).x + 4.0
			if cargo_t != "":
				draw_string(font, Vector2(x - 3.0, ty), cargo_t, HORIZONTAL_ALIGNMENT_LEFT, -1, FONT_PX, TEXT)
			# The owner's armies aboard: their normal army tags, right of the pill.
			var ax := x0 + w + 4.0
			for a in armies.get(z, []):
				if int(a.owner) != int(g.owner):
					continue
				var at := "%s ⚔%d" % [a.name, int(a.units)]
				var aw := font.get_string_size(at, HORIZONTAL_ALIGNMENT_CENTER, -1, 11).x + 10.0
				var ar := Rect2(ax, y, aw, H_PX)
				draw_rect(ar, (a.colour as Color).darkened(0.35))
				hits.append([Rect2(base + ar.position / zoom, ar.size / zoom), z])
				draw_rect(ar, ARMY_RING, false, 1.5)
				draw_string(font, Vector2(ax + 5.0, y + H_PX * 0.5 - 1.0 + (font.get_ascent(11) - font.get_descent(11)) * 0.5),
					at, HORIZONTAL_ALIGNMENT_LEFT, -1, 11, Color.WHITE)
				ax += aw + 3.0
	draw_set_transform(Vector2.ZERO, 0.0, Vector2.ONE)


## An anchor centred on c (about ICON_PX tall) in colour col.
func _anchor(c: Vector2, col: Color) -> void:
	var h := ICON_PX * 0.5
	draw_arc(c + Vector2(0, -h + 1.6), 1.6, 0, TAU, 12, col, 1.4, true)
	draw_line(c + Vector2(0, -h + 3.2), c + Vector2(0, h - 0.5), col, 1.6, true)
	draw_line(c + Vector2(-2.6, -h + 4.6), c + Vector2(2.6, -h + 4.6), col, 1.4, true)
	draw_arc(c + Vector2(0, h - 4.5), 4.0, 0.15 * PI, 0.85 * PI, 10, col, 1.6, true)
	draw_line(c + Vector2(-4.4, h - 3.6), c + Vector2(-3.2, h - 1.5), col, 1.4, true)
	draw_line(c + Vector2(4.4, h - 3.6), c + Vector2(3.2, h - 1.5), col, 1.4, true)


## A sailing ship centred on c: hull, mast and sail in colour col.
func _sail(c: Vector2, col: Color) -> void:
	var h := ICON_PX * 0.5
	draw_colored_polygon(PackedVector2Array([c + Vector2(-5, h - 3), c + Vector2(5, h - 3), c + Vector2(3.2, h), c + Vector2(-3.2, h)]), col)
	draw_line(c + Vector2(0, -h), c + Vector2(0, h - 3), col, 1.2, true)
	draw_colored_polygon(PackedVector2Array([c + Vector2(0.8, -h + 0.5), c + Vector2(4.6, h - 4), c + Vector2(0.8, h - 4)]), col)
	draw_colored_polygon(PackedVector2Array([c + Vector2(-0.8, -h + 2.5), c + Vector2(-0.8, h - 4), c + Vector2(-4, h - 4)]), col.lightened(0.25))
