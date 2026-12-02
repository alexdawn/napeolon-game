## Unit type icons (playtest 2): infantry, cavalry, artillery and fortress walls, from
## res://icons/*.svg, for army sheets, purchase buttons and the battle modal.
extends RefCounted

const KINDS := ["infantry", "cavalry", "artillery"]
const NAMES := ["inf", "cav", "art"]
static var _cache := {}


## The icon texture for "infantry", "cavalry", "artillery" or "fortress" (null if missing).
static func texture(kind: String) -> Texture2D:
	if not _cache.has(kind):
		var path := "res://icons/%s.svg" % kind
		_cache[kind] = load(path) if ResourceLoader.exists(path) else null
	return _cache[kind]


static func icon_rect(kind: String, px: float) -> TextureRect:
	var r := TextureRect.new()
	r.texture = texture(kind)
	r.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	r.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	r.custom_minimum_size = Vector2(px, px)
	r.tooltip_text = kind.capitalize()
	r.mouse_filter = Control.MOUSE_FILTER_PASS
	return r


## "[icon] 8  [icon] 2  [icon] 1" for [infantry, cavalry, artillery] (kinds with 0 left out
## unless all are 0); `walls` adds a fortress icon with the walls.
static func row(k, px := 18.0, font_px := 15, colour := Color("#f3ead2"), walls := 0) -> HBoxContainer:
	var box := HBoxContainer.new()
	box.add_theme_constant_override("separation", 3)
	if k == null:
		return box
	for i in 3:
		if int(k[i]) <= 0:
			continue
		box.add_child(icon_rect(KINDS[i], px))
		var l := Label.new()
		l.text = "%d %s  " % [int(k[i]), NAMES[i]]
		l.add_theme_font_size_override("font_size", font_px)
		l.add_theme_color_override("font_color", colour)
		box.add_child(l)
	if walls > 0:
		box.add_child(icon_rect("fortress", px))
		var l := Label.new()
		l.text = "%d walls" % walls
		l.add_theme_font_size_override("font_size", font_px)
		l.add_theme_color_override("font_color", colour)
		box.add_child(l)
	return box
