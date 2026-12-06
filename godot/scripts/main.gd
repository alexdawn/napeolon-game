## Main menu: Napoleonic Europe 1805 over the map. New game, load a save, replays, recent logs.
## Command line (after `--`):
##   --new-game                       the new-game screen
##   --play [--nation N] [--humans N] [--ai SPEC[,SPEC…]] [--length short|middle|total]
##          [--difficulty D] [--seed S]   quick start: humans take the first nations (or the
##                                    nation named by --nation), AIs the rest (one spec for all,
##                                    or one per AI seat; default greedy)
##   --log FILE [--pos N]             the replay viewer
##   --screenshot FILE.png            save one frame of the menu and quit
##   --smoke                          the exported build's self-test
extends Node2D

const RecentLogsScript := preload("res://scripts/recent_logs.gd")
const PlayScript := preload("res://scripts/play.gd")
const ReplayScript := preload("res://scripts/replay.gd")

var data: MapData
var view: MapView
var camera: MapCamera
var menu_box: VBoxContainer
var load_box: VBoxContainer
var status: Label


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
		PlayScript.pending_request = quick_request(args, GameSession.options(Paths.repo_root()))
		set_process_unhandled_input(false)
		get_tree().change_scene_to_file.call_deferred("res://scenes/play.tscn")
		return
	if args.has("new-game"):
		set_process_unhandled_input(false)
		get_tree().change_scene_to_file.call_deferred("res://scenes/new_game.tscn")
		return
	camera = MapCamera.new()
	add_child(camera)
	view = MapView.new()
	add_child(view)
	camera.view = view
	data = MapData.load(Paths.repo_root().path_join(Europe.MAP), "")
	if data.is_ok():
		view.build(data)
		camera.fit()
	_build_ui()
	if not data.is_ok():
		status.text = "Could not load the map: %s" % data.get_error()
	if args.has("screenshot"):
		await _save_frame(args["screenshot"])
		get_tree().quit()


## The quick-start request from the command line (see the header).
static func quick_request(args: Dictionary, options: Dictionary) -> Dictionary:
	var nations := Europe.nations(options)
	var n := maxi(nations.size(), 1)
	var human := {}
	if args.has("nation"):
		for i in nations.size():
			if str(nations[i].nation).to_lower().begins_with(str(args["nation"]).to_lower()):
				human[i] = true
	if human.is_empty():
		for i in clampi(int(args.get("humans", "1")), 0, n):
			human[i] = true
	var specs := str(args.get("ai", "greedy")).split(",", false)
	if specs.is_empty():
		specs = PackedStringArray(["greedy"])
	var seats := []
	var k := 0
	var h := 0
	for i in n:
		if human.has(i):
			h += 1
			seats.append({"type": "human", "name": "Player %d" % h})
		else:
			seats.append({"type": "ai", "spec": specs[mini(k, specs.size() - 1)]})
			k += 1
	var length := Europe.DEFAULT_LENGTH
	if args.has("length"):
		for i in Europe.LENGTHS.size():
			if str(Europe.LENGTHS[i][0]).to_lower().begins_with(str(args["length"]).to_lower()):
				length = i
	var seed = int(args["seed"]) if str(args.get("seed", "")).is_valid_int() else null
	return Europe.request(seats, length, str(args.get("difficulty", "")), seed)


func _unhandled_input(event: InputEvent) -> void:
	# Input can arrive before _ready built the camera (replay mode switches scenes first) or
	# while the scene is being freed (closing the window, changing scenes).
	if not is_instance_valid(camera) or not camera.is_inside_tree() or is_queued_for_deletion():
		return
	if not (event is InputEventKey and event.pressed):
		return
	match (event as InputEventKey).keycode:
		KEY_N:
			new_game()
		KEY_R:
			get_tree().change_scene_to_file("res://scenes/replay.tscn")
		KEY_L:
			show_saves(not load_box.visible)


func new_game() -> void:
	get_tree().change_scene_to_file("res://scenes/new_game.tscn")


## Switch to the replay viewer on a log file.
func open_replay(log_file: String) -> void:
	ReplayScript.pending_log = log_file
	get_tree().change_scene_to_file("res://scenes/replay.tscn")


## Load a save (play.gd's saves list): the play scene replays it and plays on.
func load_save(sv: Dictionary) -> void:
	PlayScript.pending_fork = {"log_path": str(sv.path), "action_index": int(sv.actions), "seat": int(sv.seat),
		"name": str(sv.get("name", "You")), "saved": true}
	get_tree().change_scene_to_file("res://scenes/play.tscn")


func show_saves(on: bool) -> void:
	load_box.visible = on
	menu_box.visible = not on
	if not on:
		return
	for c in load_box.get_children():
		c.queue_free()
	var t := Label.new()
	t.text = "Load game"
	t.add_theme_font_size_override("font_size", 22)
	load_box.add_child(t)
	var saves: Array = PlayScript.list_saves_in(PlayScript.saves_dir_for(Paths.repo_root()))
	if saves.is_empty():
		var l := Label.new()
		l.text = "No saved games yet."
		load_box.add_child(l)
	for s in saves.slice(0, 8):
		var sv: Dictionary = s
		load_box.add_child(_menu_button("%s\n%s" % [sv.label, sv.when], func(): load_save(sv)))
	load_box.add_child(_menu_button("Back", func(): show_saves(false)))


func _menu_button(text: String, cb: Callable, tip := "") -> Button:
	var b := Button.new()
	b.text = text
	b.tooltip_text = tip
	b.custom_minimum_size = Vector2(300, 44)
	b.add_theme_font_size_override("font_size", 18)
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(cb)
	return b


func _build_ui() -> void:
	var ui := CanvasLayer.new()
	add_child(ui)
	var dim := ColorRect.new()
	dim.color = Color(0.07, 0.1, 0.15, 0.45)
	dim.set_anchors_preset(Control.PRESET_FULL_RECT)
	dim.mouse_filter = Control.MOUSE_FILTER_IGNORE
	ui.add_child(dim)
	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	center.mouse_filter = Control.MOUSE_FILTER_IGNORE
	ui.add_child(center)
	var panel := PanelContainer.new()
	center.add_child(panel)
	var pad := MarginContainer.new()
	for side in ["left", "right", "top", "bottom"]:
		pad.add_theme_constant_override("margin_" + side, 28)
	panel.add_child(pad)
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 12)
	pad.add_child(col)
	var title := Label.new()
	title.text = "Napoleonic Europe 1805"
	title.add_theme_font_size_override("font_size", 34)
	title.add_theme_color_override("font_color", Color("#f2c46b"))
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	col.add_child(title)
	var sub := Label.new()
	sub.text = "Seven great powers, eight minors, one continent"
	sub.add_theme_color_override("font_color", Color(0.8, 0.78, 0.7))
	sub.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	col.add_child(sub)
	menu_box = VBoxContainer.new()
	menu_box.name = "Menu"
	menu_box.add_theme_constant_override("separation", 10)
	col.add_child(menu_box)
	menu_box.add_child(_menu_button("New game", new_game, "Choose a nation, the game length and your opponents (N)"))
	menu_box.add_child(_menu_button("Load game", func(): show_saves(true), "Continue a saved game (L)"))
	menu_box.add_child(_menu_button("Replays", func(): get_tree().change_scene_to_file("res://scenes/replay.tscn"), "Watch a game log (R)"))
	var recent := MenuButton.new()
	recent.name = "Recent"
	recent.text = "Recent logs"
	recent.flat = false
	recent.custom_minimum_size = Vector2(300, 44)
	recent.add_theme_font_size_override("font_size", 18)
	recent.tooltip_text = "Recently opened game logs"
	recent.about_to_popup.connect(func(): RecentLogsScript.fill_menu(recent.get_popup()))
	recent.get_popup().index_pressed.connect(func(i: int):
		var p = recent.get_popup().get_item_metadata(i)
		if p is String:
			open_replay(p))
	menu_box.add_child(recent)
	menu_box.add_child(_menu_button("Quit", func(): get_tree().quit()))
	load_box = VBoxContainer.new()
	load_box.name = "Saves"
	load_box.add_theme_constant_override("separation", 8)
	load_box.visible = false
	col.add_child(load_box)
	status = Label.new()
	status.add_theme_color_override("font_color", Color("#e86a5a"))
	col.add_child(status)


func _save_frame(path: String) -> void:
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var img := get_viewport().get_texture().get_image()
	DirAccess.make_dir_recursive_absolute(path.get_base_dir())
	img.save_png(path)
	print("saved ", path)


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


## `-- --smoke`: a self-test for exported builds (tools/godot_export.sh). Loads the Europe map,
## replays the Europe sample log, plays an AI-only Europe game for a few rounds through
## GameSession, and quits with exit code 0 on success. Logs of the test game go to a temp
## directory.
func _smoke() -> void:
	var root := Paths.repo_root()
	var ok := true
	var md := MapData.load(root.path_join(Europe.MAP), "")
	if not md.is_ok() or not md.has_shapes():
		printerr("smoke: map: ", md.get_error())
		ok = false
	else:
		print("smoke: Europe map loads (%d territories, %d seas)" % [md.territory_count(), md.sea_count()])
	var r := ReplayLog.open(root.path_join(Europe.SAMPLE_LOG), root)
	if not r.is_ok() or r.turn_ends_mismatched() != 0:
		printerr("smoke: sample replay: ", r.get_error())
		ok = false
	else:
		print("smoke: sample replay %d actions" % r.step_count())
	var tmp := OS.get_cache_dir().path_join("strategy-smoke")
	DirAccess.make_dir_recursive_absolute(tmp)
	var nations := Europe.nations(GameSession.options(root))
	var seats := []
	for i in nations.size():
		seats.append({"type": "ai", "spec": "greedy"})
	var req := Europe.request(seats, 0, "", 1)
	req.rules["max_rounds"] = 3
	var s := GameSession.start(req, root, tmp)
	if nations.size() < 2 or not s.is_ok():
		printerr("smoke: game: ", s.get_error(), " (", nations.size(), " nations)")
		ok = false
	else:
		var t0 := Time.get_ticks_msec()
		var res := {}
		while Time.get_ticks_msec() - t0 < 120000:
			res = s.poll()
			if res.get("finished", false):
				break
			OS.delay_msec(5)
		print("smoke: AI game %d actions, finished %s %s" % [s.step_count(), res.get("finished"), res.get("error")])
		ok = ok and res.get("finished", false) and str(res.get("error", "")) == "" and s.step_count() > 10
	print("smoke: ", "ok" if ok else "FAILED")
	get_tree().quit(0 if ok else 1)
