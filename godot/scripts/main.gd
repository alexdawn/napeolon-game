## Map browser (M1): pick a map, pan and zoom, hover for a tooltip, click to select.
## Command line (after `--`): --maps DIR, --map NAME (substring of the file name),
## --screenshot FILE.png (save one frame and quit), --screenshot-all DIR (every map),
## --focus NAME (centre on a territory and show its tooltip), --zoom FACTOR (times the fit).
extends Node2D

var maps_dir := ""
var map_paths: PackedStringArray
var data: MapData
var view: MapView
var camera: Camera2D

var picker: OptionButton
var status: Label
var tooltip: PanelContainer
var tooltip_text: Label

var _drag_from := Vector2.ZERO
var _dragging := false
var _pressed := false
var _min_zoom := 0.1
var _max_zoom := 10.0


func _ready() -> void:
	var args := _args()
	maps_dir = args.get("maps", ProjectSettings.globalize_path("res://").path_join("../maps").simplify_path())
	map_paths = MapData.list_maps(maps_dir)

	camera = Camera2D.new()
	add_child(camera)
	view = MapView.new()
	add_child(view)
	_build_ui()

	if map_paths.is_empty():
		status.text = "No maps found in %s" % maps_dir
		return
	if args.has("screenshot-all"):
		_screenshot_all(args["screenshot-all"])
		return
	var want: String = args.get("map", "europe-napoleonic")
	var idx := 0
	for i in map_paths.size():
		if map_paths[i].get_file().contains(want):
			idx = i
			break
	picker.select(idx)
	load_map(idx)
	if args.has("zoom"):
		_set_zoom(camera.zoom.x * float(args["zoom"]))
	if args.has("focus"):
		for t in data.territory_count():
			if data.territory_name(t).contains(args["focus"]):
				camera.position = data.territory_label_point(t)
				break
		_hover(get_viewport_rect().size * 0.5)
	if args.has("screenshot"):
		await _save_frame(args["screenshot"])
		get_tree().quit()


func load_map(i: int) -> void:
	data = MapData.load(map_paths[i], "")
	if not data.is_ok():
		status.text = "Could not load: %s" % data.get_error()
		return
	view.build(data)
	fit()
	var w := data.get_warnings()
	status.text = "%s: %d territories, %d regions, %d seas%s%s" % [
		data.get_name(), data.territory_count(), data.region_count(), data.sea_count(),
		"" if data.has_shapes() else " (no shapes)",
		"" if w.is_empty() else "  warnings: " + "; ".join(w)]


func fit() -> void:
	var rect := view.map_rect()
	var vs := get_viewport_rect().size - Vector2(0, 40)
	var z := minf(vs.x / rect.size.x, vs.y / rect.size.y) * 0.96
	_min_zoom = z * 0.6
	_max_zoom = z * 16.0
	camera.position = rect.get_center() - Vector2(0, 20) / z
	_set_zoom(z)


func _set_zoom(z: float) -> void:
	z = clampf(z, _min_zoom, _max_zoom)
	camera.zoom = Vector2(z, z)
	view.set_zoom(z)


func _screen_to_map(p: Vector2) -> Vector2:
	return camera.position + (p - get_viewport_rect().size * 0.5) / camera.zoom.x


func _zoom_at(screen_pos: Vector2, factor: float) -> void:
	var before := _screen_to_map(screen_pos)
	_set_zoom(camera.zoom.x * factor)
	camera.position += before - _screen_to_map(screen_pos)
	_clamp_camera()


func _clamp_camera() -> void:
	var rect := view.map_rect()
	camera.position = camera.position.clamp(rect.position, rect.end)


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_WHEEL_UP and mb.pressed:
			_zoom_at(mb.position, 1.15)
		elif mb.button_index == MOUSE_BUTTON_WHEEL_DOWN and mb.pressed:
			_zoom_at(mb.position, 1.0 / 1.15)
		elif mb.button_index in [MOUSE_BUTTON_LEFT, MOUSE_BUTTON_MIDDLE, MOUSE_BUTTON_RIGHT]:
			if mb.pressed:
				_pressed = true
				_dragging = mb.button_index != MOUSE_BUTTON_LEFT
				_drag_from = mb.position
			else:
				if mb.button_index == MOUSE_BUTTON_LEFT and not _dragging:
					_click(mb.position)
				_pressed = false
				_dragging = false
	elif event is InputEventMouseMotion:
		var mm := event as InputEventMouseMotion
		if _pressed:
			if not _dragging and mm.position.distance_to(_drag_from) > 4.0:
				_dragging = true
			if _dragging:
				camera.position -= mm.relative / camera.zoom.x
				_clamp_camera()
		_hover(mm.position)
	elif event is InputEventMagnifyGesture:
		_zoom_at(event.position, event.factor)
	elif event is InputEventPanGesture:
		camera.position += event.delta * 8.0 / camera.zoom.x
		_clamp_camera()
	elif event is InputEventKey and event.pressed and event.keycode == KEY_F:
		fit()


## What is under a screen position: {"kind": "territory"|"sea"|"", "id": int}.
func pick(screen_pos: Vector2) -> Dictionary:
	if data == null:
		return {"kind": "", "id": -1}
	var p := _screen_to_map(screen_pos)
	var z := data.sea_at(p, view.links.sea_r() * 1.15)
	if z >= 0:
		return {"kind": "sea", "id": z}
	var t := data.territory_at(p)
	return {"kind": "territory" if t >= 0 else "", "id": t}


func _hover(screen_pos: Vector2) -> void:
	var hit := pick(screen_pos)
	view.set_hovered(hit.id if hit.kind == "territory" else -1)
	if hit.kind == "":
		tooltip.visible = false
		return
	tooltip_text.text = _describe(hit)
	tooltip.reset_size()
	var pos := screen_pos + Vector2(14, 14)
	var vs := get_viewport_rect().size
	pos.x = minf(pos.x, vs.x - tooltip.size.x - 4)
	pos.y = minf(pos.y, vs.y - tooltip.size.y - 4)
	tooltip.position = pos
	tooltip.visible = true


func _click(screen_pos: Vector2) -> void:
	var hit := pick(screen_pos)
	view.set_selected(hit.id if hit.kind == "territory" else -1)
	if hit.kind == "territory":
		status.text = "Clicked territory %d: %s" % [hit.id, data.territory_name(hit.id)]
	elif hit.kind == "sea":
		status.text = "Clicked sea %d: %s" % [hit.id, data.sea_name(hit.id)]
	else:
		status.text = "Clicked nothing"
	print("click ", hit)


func _describe(hit: Dictionary) -> String:
	var lines := PackedStringArray()
	if hit.kind == "territory":
		var t: int = hit.id
		var r := data.territory_region(t)
		lines.append("%s  (#%d)" % [data.territory_name(t), t])
		lines.append("%s (+%d)" % [data.region_name(r), data.region_bonus(r)])
		lines.append("Borders: " + _names(data.territory_neighbours(t), false))
		var seas := data.territory_seas(t)
		if not seas.is_empty():
			lines.append("Coast: " + _names(seas, true))
	else:
		var z: int = hit.id
		lines.append("%s  (sea #%d)" % [data.sea_name(z), z])
		lines.append("Seas: " + _names(data.sea_neighbours(z), true))
		lines.append("Coasts: " + _names(data.sea_coasts(z), false))
	return "\n".join(lines)


func _names(ids: PackedInt32Array, seas: bool) -> String:
	var out := PackedStringArray()
	for i in ids:
		out.append(data.sea_name(i) if seas else data.territory_name(i))
	return ", ".join(out) if not out.is_empty() else "none"


func _build_ui() -> void:
	var ui := CanvasLayer.new()
	add_child(ui)
	var bar := PanelContainer.new()
	bar.set_anchors_and_offsets_preset(Control.PRESET_TOP_WIDE)
	ui.add_child(bar)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 10)
	bar.add_child(row)
	picker = OptionButton.new()
	for p in map_paths:
		picker.add_item(p.get_file().get_basename())
	picker.item_selected.connect(load_map)
	row.add_child(picker)
	var fit_btn := Button.new()
	fit_btn.text = "Fit (F)"
	fit_btn.pressed.connect(fit)
	row.add_child(fit_btn)
	status = Label.new()
	row.add_child(status)

	tooltip = PanelContainer.new()
	tooltip.visible = false
	tooltip.mouse_filter = Control.MOUSE_FILTER_IGNORE
	ui.add_child(tooltip)
	tooltip_text = Label.new()
	tooltip_text.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	tooltip_text.custom_minimum_size = Vector2(260, 0)
	tooltip.add_child(tooltip_text)


func _save_frame(path: String) -> void:
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var img := get_viewport().get_texture().get_image()
	DirAccess.make_dir_recursive_absolute(path.get_base_dir())
	img.save_png(path)
	print("saved ", path)


func _screenshot_all(dir: String) -> void:
	for i in map_paths.size():
		picker.select(i)
		load_map(i)
		await _save_frame(dir.path_join(map_paths[i].get_file().get_basename() + ".png"))
	get_tree().quit()


static func _args() -> Dictionary:
	var out := {}
	var a := OS.get_cmdline_user_args()
	var i := 0
	while i < a.size():
		if a[i].begins_with("--"):
			var k := a[i].substr(2)
			if i + 1 < a.size() and not a[i + 1].begins_with("--"):
				out[k] = a[i + 1]
				i += 1
			else:
				out[k] = ""
		i += 1
	return out
