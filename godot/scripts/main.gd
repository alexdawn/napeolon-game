## Map browser (M1): pick a map, pan and zoom, hover for a tooltip, click to select.
## Command line (after `--`): --maps DIR, --map NAME (substring of the file name),
## --screenshot FILE.png (save one frame and quit), --screenshot-all DIR (every map),
## --focus NAME (centre on a territory and show its tooltip), --zoom FACTOR (times the fit).
extends Node2D

const RecentLogsScript := preload("res://scripts/recent_logs.gd")
const PlayScript := preload("res://scripts/play.gd")
const ReplayScript := preload("res://scripts/replay.gd")

var maps_dir := ""
var map_paths: PackedStringArray
var data: MapData
var view: MapView
var camera: MapCamera

var picker: OptionButton
var status: Label
var tooltip: PanelContainer
var tooltip_text: Label


func _ready() -> void:
	var args := _args()
	if args.has("smoke"):
		set_process_unhandled_input(false)
		_smoke.call_deferred()
		return
	if args.has("log"):
		# Replay mode: the replay scene reads the same command line.
		# No camera exists in this mode: input that arrives before the switch is ignored.
		set_process_unhandled_input(false)
		get_tree().change_scene_to_file.call_deferred("res://scenes/replay.tscn")
		return
	if args.has("play"):
		# Quick start: -- --play maps/twin-seas.json [--ai greedy,mcts] [--humans N] [--seed S]
		var seats := []
		for i in maxi(1, int(args.get("humans", "1"))):
			seats.append({"type": "human", "name": "Player %d" % (i + 1)})
		for spec in str(args.get("ai", "greedy,greedy")).split(",", false):
			seats.append({"type": "ai", "spec": spec})
		var req := {"map": args["play"], "seats": seats}
		if args.has("rules"):
			req["rules"] = JSON.parse_string(args["rules"])
		if str(args.get("seed", "")).is_valid_int():
			req["seed"] = int(args["seed"])
		PlayScript.pending_request = req
		set_process_unhandled_input(false)
		get_tree().change_scene_to_file.call_deferred("res://scenes/play.tscn")
		return
	if args.has("new-game"):
		set_process_unhandled_input(false)
		get_tree().change_scene_to_file.call_deferred("res://scenes/new_game.tscn")
		return
	maps_dir = args.get("maps", Paths.repo_root().path_join("maps"))
	map_paths = MapData.list_maps(maps_dir)

	camera = MapCamera.new()
	add_child(camera)
	view = MapView.new()
	add_child(view)
	camera.view = view
	camera.margins = Rect2(0, 40, 0, 0)
	camera.clicked.connect(_click)
	camera.hovered.connect(_hover)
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
		camera.set_zoom_level(camera.zoom.x * float(args["zoom"]))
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
	camera.fit()


func _screen_to_map(p: Vector2) -> Vector2:
	return camera.screen_to_map(p)


func _unhandled_input(event: InputEvent) -> void:
	# Input can arrive before _ready built the camera (replay mode switches scenes first) or
	# while the scene is being freed (closing the window, changing scenes).
	if not is_instance_valid(camera) or not camera.is_inside_tree() or is_queued_for_deletion():
		return
	if camera.handle(event):
		return
	if event is InputEventKey and event.pressed and event.keycode == KEY_F:
		fit()
	elif event is InputEventKey and event.pressed and event.keycode == KEY_R:
		get_tree().change_scene_to_file("res://scenes/replay.tscn")
	elif event is InputEventKey and event.pressed and event.keycode == KEY_N:
		get_tree().change_scene_to_file("res://scenes/new_game.tscn")


## Switch to the replay viewer on a log file.
func open_replay(log_file: String) -> void:
	ReplayScript.pending_log = log_file
	get_tree().change_scene_to_file("res://scenes/replay.tscn")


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
	var play_btn := Button.new()
	play_btn.text = "New game (N)"
	play_btn.pressed.connect(func(): get_tree().change_scene_to_file("res://scenes/new_game.tscn"))
	row.add_child(play_btn)
	var replay_btn := Button.new()
	replay_btn.text = "Replays (R)"
	replay_btn.pressed.connect(func(): get_tree().change_scene_to_file("res://scenes/replay.tscn"))
	row.add_child(replay_btn)
	var recent := MenuButton.new()
	recent.name = "Recent"
	recent.text = "Recent logs"
	recent.flat = false
	recent.tooltip_text = "Recently opened game logs"
	recent.about_to_popup.connect(func(): RecentLogsScript.fill_menu(recent.get_popup()))
	recent.get_popup().index_pressed.connect(func(i: int):
		var p = recent.get_popup().get_item_metadata(i)
		if p is String:
			open_replay(p))
	row.add_child(recent)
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


## `-- --smoke`: a self-test for exported builds (tools/godot_export.sh). Loads every map,
## replays a sample log, plays an AI-only game for a few seconds through GameSession, and quits
## with exit code 0 on success. Logs of the test game go to a temp directory.
func _smoke() -> void:
	var root := Paths.repo_root()
	var ok := true
	var maps := MapData.list_maps(root.path_join("maps"))
	for p in maps:
		var md := MapData.load(p, "")
		if not md.is_ok():
			printerr("smoke: map ", p, ": ", md.get_error())
			ok = false
	print("smoke: %d maps load" % maps.size())
	var r := ReplayLog.open(root.path_join("viewer/samples/sample-game.jsonl"), root)
	if not r.is_ok() or r.turn_ends_mismatched() != 0:
		printerr("smoke: sample replay: ", r.get_error())
		ok = false
	else:
		print("smoke: sample replay %d actions" % r.step_count())
	var tmp := OS.get_cache_dir().path_join("strategy-smoke")
	DirAccess.make_dir_recursive_absolute(tmp)
	var s := GameSession.start({"map": "maps/twin-seas.json", "seed": 1, "rules": {"max_rounds": 8},
		"seats": [{"type": "ai", "spec": "greedy"}, {"type": "ai", "spec": "mcts:time_ms=20"}]}, root, tmp)
	if not s.is_ok():
		printerr("smoke: game: ", s.get_error())
		ok = false
	else:
		var t0 := Time.get_ticks_msec()
		var res := {}
		while Time.get_ticks_msec() - t0 < 60000:
			res = s.poll()
			if res.get("finished", false):
				break
			OS.delay_msec(5)
		print("smoke: AI game %d actions, finished %s %s" % [s.step_count(), res.get("finished"), res.get("error")])
		ok = ok and res.get("finished", false) and str(res.get("error", "")) == "" and s.step_count() > 10
	print("smoke: ", "ok" if ok else "FAILED")
	get_tree().quit(0 if ok else 1)
