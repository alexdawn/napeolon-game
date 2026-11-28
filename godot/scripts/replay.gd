## Replay viewer (M2): open a game log (.jsonl or .jsonl.gz), show owners and army counts per
## territory, a timeline (slider, step, turn jumps, play/pause with speeds) and the action log.
## All game state comes from ReplayLog (Rust); this script only draws and handles input.
## Command line (after `--`): --log FILE, --pos N (position to show), --root DIR (repository
## root for the log's map_file), --screenshot FILE.png (save one frame and quit).
## Keys: Left/Right step, Shift+Left/Right previous/next turn, Space play/pause, Home/End, F fit.
extends Node2D

const SPEEDS := [["Slow", 1.0], ["Normal", 0.4], ["Fast", 0.12], ["Very fast", 0.03]]
const PANEL_W := 420.0
const TOP_H := 40.0
const BOTTOM_H := 92.0

var root_dir := ""
var replay: ReplayLog
var data: MapData
var view: MapView
var camera: MapCamera
var log_path := ""
var pos := 0
var playing := false
var speed := 1
var seat_colours: Array[Color] = []
var state := {}

var _acc := 0.0
var _turn_starts := PackedInt32Array()
var _names := PackedStringArray()

# UI
var file_label: Label
var status: Label
var slider: HSlider
var pos_label: Label
var play_btn: Button
var speed_pick: OptionButton
var legend: GridContainer
var _legend_rows: Array = []  # per seat: [swatch, name, terr, armies, cards]
var log_list: ItemList
var line_label: Label
var summary_label: Label
var tooltip: PanelContainer
var tooltip_text: Label
var file_dialog: FileDialog


func _ready() -> void:
	var args := _args()
	root_dir = args.get("root", ProjectSettings.globalize_path("res://").path_join("..").simplify_path())
	camera = MapCamera.new()
	add_child(camera)
	view = MapView.new()
	add_child(view)
	camera.view = view
	camera.margins = Rect2(0, TOP_H, PANEL_W, BOTTOM_H)
	camera.hovered.connect(_hover)
	_build_ui()
	get_window().files_dropped.connect(func(files: PackedStringArray): open_log(files[0]))

	var path: String = args.get("log", "")
	if path == "":
		path = root_dir.path_join("viewer/samples/sample-game.jsonl")
	elif path.is_relative_path():
		path = OS.get_environment("PWD").path_join(path) if OS.has_environment("PWD") else path
	open_log(path)
	if args.has("pos"):
		seek(int(args["pos"]))
	if args.has("screenshot"):
		await _save_frame(args["screenshot"])
		get_tree().quit()


## Open a log and its map. Returns an error message, or "" on success.
func open_log(path: String) -> String:
	stop()
	var r := ReplayLog.open(path, root_dir)
	if not r.is_ok():
		status.text = "Could not open: %s" % r.get_error()
		return r.get_error()
	var md := MapData.load(r.map_path(), "")
	if not md.is_ok():
		status.text = "Could not load the map: %s" % md.get_error()
		return md.get_error()
	replay = r
	data = md
	log_path = path
	view.build(md)
	camera.fit()
	_setup_colours()
	_turn_starts = replay.turn_starts()
	_names = PackedStringArray()
	for p in replay.header().players:
		_names.append(p.name)

	file_label.text = path.get_file()
	slider.max_value = replay.step_count()
	_fill_log()
	_build_legend()
	var w := replay.get_warnings()
	var h := replay.header()
	status.text = "%s · %s · %d players · %d actions · %d/%d turn ends check%s" % [
		md.get_name(), h.ruleset, replay.player_count(), replay.step_count(),
		replay.turn_ends_checked() - replay.turn_ends_mismatched(), replay.turn_ends_checked(),
		"" if w.is_empty() else "  ⚠ " + "; ".join(w)]
	for msg in w:
		push_warning("replay: " + msg)
	pos = -1
	seek(0)
	return ""


## Seat colours: the scenario's nation colours when the log has them, else the seat palette.
func _setup_colours() -> void:
	seat_colours.clear()
	var nations: Array = replay.header().nations
	for s in replay.player_count():
		var c := MapView.seat_colour(s)
		if s < nations.size() and Color.html_is_valid(str(nations[s].colour)):
			c = Color.html(str(nations[s].colour))
		seat_colours.append(c)


func seat_colour(s: int) -> Color:
	return seat_colours[s] if s >= 0 and s < seat_colours.size() else MapView.seat_colour(-1)


## Show position p (clamped to 0..step_count).
func seek(p: int) -> void:
	if replay == null:
		return
	p = clampi(p, 0, replay.step_count())
	if p == pos:
		return
	pos = p
	state = replay.state(p)
	var owner: PackedInt32Array = state.owner
	var cols := PackedColorArray()
	for t in owner.size():
		cols.append(seat_colour(owner[t]))
	view.set_territory_colours(cols)
	var badge_cols := PackedColorArray()
	for c in cols:
		badge_cols.append(c.darkened(0.12))
	view.set_badges(state.armies, badge_cols, replay.changed(p))
	slider.set_value_no_signal(p)
	pos_label.text = "%d / %d · %s" % [p, replay.step_count(), _turn_text(p)]
	if p > 0:
		var l := replay.line(p)
		line_label.text = l.text
		summary_label.text = l.summary
		log_list.select(p - 1)
		log_list.ensure_current_is_visible()
	else:
		line_label.text = "Setup: territories dealt"
		summary_label.text = ""
		log_list.deselect_all()
	_update_legend()


func _turn_text(p: int) -> String:
	var t := replay.turn_at(p)
	if p == replay.step_count() and replay.header().result != null:
		return "game over"
	return "setup" if t == 0 else "turn %d" % t


func step(d: int) -> void:
	seek(pos + d)


## Jump to the start of the previous or next turn.
func jump_turn(d: int) -> void:
	if d > 0:
		for s in _turn_starts:
			if s > pos:
				seek(s)
				return
		seek(replay.step_count())
	else:
		var target := 0
		for s in _turn_starts:
			if s < pos:
				target = s
		seek(target)


func play() -> void:
	if replay == null:
		return
	if pos >= replay.step_count():
		seek(0)
	playing = true
	_acc = 0.0
	play_btn.text = "❚❚"


func stop() -> void:
	playing = false
	if play_btn:
		play_btn.text = "▶"


func toggle_play() -> void:
	if playing:
		stop()
	else:
		play()


func set_speed(i: int) -> void:
	speed = clampi(i, 0, SPEEDS.size() - 1)
	speed_pick.select(speed)


func _process(delta: float) -> void:
	if not playing or replay == null:
		return
	_acc += delta
	var wait: float = SPEEDS[speed][1]
	while _acc >= wait and playing:
		_acc -= wait
		if pos >= replay.step_count():
			stop()
		else:
			step(1)


func _unhandled_input(event: InputEvent) -> void:
	if camera.handle(event):
		return
	if not (event is InputEventKey and event.pressed):
		return
	var k := event as InputEventKey
	match k.keycode:
		KEY_RIGHT:
			if k.shift_pressed:
				jump_turn(1)
			else:
				step(1)
		KEY_LEFT:
			if k.shift_pressed:
				jump_turn(-1)
			else:
				step(-1)
		KEY_SPACE:
			toggle_play()
		KEY_HOME:
			seek(0)
		KEY_END:
			seek(replay.step_count() if replay else 0)
		KEY_F:
			camera.fit()
		KEY_O:
			file_dialog.popup_centered_ratio(0.6)
		_:
			return
	get_viewport().set_input_as_handled()


func _hover(screen_pos: Vector2) -> void:
	if data == null or state.is_empty():
		return
	var t := data.territory_at(camera.screen_to_map(screen_pos))
	view.set_hovered(t)
	if t < 0 or screen_pos.x > get_viewport_rect().size.x - PANEL_W:
		tooltip.visible = false
		return
	var o: int = state.owner[t]
	var lines := PackedStringArray()
	lines.append("%s  (#%d)" % [data.territory_name(t), t])
	lines.append("%s (+%d)" % [data.region_name(data.territory_region(t)), data.region_bonus(data.territory_region(t))])
	var army := "%d armies" % state.armies[t]
	var cav: PackedInt32Array = state.cavalry
	if not cav.is_empty():
		var c: int = cav[t]
		var a: int = state.artillery[t]
		army += ": %di %dc %da" % [state.armies[t] - c - a, c, a]
	lines.append(army)
	lines.append("Owner: %s" % (_names[o] if o < _names.size() else "?"))
	tooltip_text.text = "\n".join(lines)
	tooltip.reset_size()
	var p := screen_pos + Vector2(14, 14)
	var vs := get_viewport_rect().size
	p.x = minf(p.x, vs.x - PANEL_W - tooltip.size.x - 4)
	p.y = minf(p.y, vs.y - tooltip.size.y - 4)
	tooltip.position = p
	tooltip.visible = true


# ------------------------------------------------------------------------------- UI


func _fill_log() -> void:
	log_list.clear()
	var icons: Array[Texture2D] = []
	for s in replay.player_count():
		var img := Image.create(10, 10, false, Image.FORMAT_RGBA8)
		img.fill(seat_colour(s))
		icons.append(ImageTexture.create_from_image(img))
	var seats := replay.line_players()
	var texts := replay.texts()
	for i in texts.size():
		var s: int = seats[i]
		log_list.add_item(texts[i], icons[s] if s < icons.size() else null)


func _build_legend() -> void:
	for c in legend.get_children():
		legend.remove_child(c)
		c.queue_free()
	_legend_rows.clear()
	for head in ["", "Player", "Terr", "Armies", "Cards"]:
		legend.add_child(_cell(head, head != "Player" and head != "", Color(0.7, 0.7, 0.68)))
	var h := replay.header()
	for s in replay.player_count():
		var sw := ColorRect.new()
		sw.color = seat_colour(s)
		sw.custom_minimum_size = Vector2(14, 14)
		sw.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		legend.add_child(sw)
		var nm: String = h.players[s].name
		if s < h.nations.size() and h.nations[s].name != "":
			nm = "%s (%s)" % [h.nations[s].name, nm]
		var name_l := _cell(nm, false)
		name_l.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		name_l.clip_text = true
		legend.add_child(name_l)
		var row: Array[Control] = [sw, name_l]
		for k in 3:
			var l := _cell("", true)
			legend.add_child(l)
			row.append(l)
		_legend_rows.append(row)


func _cell(text: String, right: bool, colour := Color.WHITE) -> Label:
	var l := Label.new()
	l.text = text
	l.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT if right else HORIZONTAL_ALIGNMENT_LEFT
	l.custom_minimum_size = Vector2(48 if right else 0, 0)
	l.add_theme_color_override("font_color", colour)
	return l


## Per-seat rows: territories, armies (including cargo at sea), cards; the seat to move is
## marked, eliminated seats are faded.
func _update_legend() -> void:
	for s in mini(_legend_rows.size(), replay.player_count()):
		var row: Array[Control] = _legend_rows[s]
		var alive: bool = state.alive[s]
		var cur: bool = s == state.current and not state.game_over
		(row[1] as Label).text = ("▶ " if cur else "") + (row[1] as Label).text.trim_prefix("▶ ")
		(row[2] as Label).text = str(state.territories[s])
		(row[3] as Label).text = str(state.army_totals[s])
		(row[4] as Label).text = str(state.cards[s])
		for c in row:
			c.modulate = Color(1, 1, 1, 1.0 if alive else 0.4)


func _build_ui() -> void:
	var ui := CanvasLayer.new()
	add_child(ui)

	var top := PanelContainer.new()
	top.set_anchors_and_offsets_preset(Control.PRESET_TOP_WIDE)
	top.custom_minimum_size = Vector2(0, TOP_H)
	ui.add_child(top)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 10)
	top.add_child(row)
	var open_btn := Button.new()
	open_btn.text = "Open… (O)"
	open_btn.pressed.connect(func(): file_dialog.popup_centered_ratio(0.6))
	row.add_child(open_btn)
	var maps_btn := Button.new()
	maps_btn.text = "Maps"
	maps_btn.pressed.connect(func(): get_tree().change_scene_to_file("res://scenes/main.tscn"))
	row.add_child(maps_btn)
	var fit_btn := Button.new()
	fit_btn.text = "Fit (F)"
	fit_btn.pressed.connect(func(): camera.fit())
	row.add_child(fit_btn)
	file_label = Label.new()
	row.add_child(file_label)
	status = Label.new()
	status.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	status.clip_text = true
	row.add_child(status)

	# Right panel: players, then the action log.
	var panel := PanelContainer.new()
	panel.anchor_left = 1.0
	panel.anchor_right = 1.0
	panel.anchor_bottom = 1.0
	panel.offset_left = -PANEL_W
	panel.offset_top = TOP_H
	panel.offset_bottom = -BOTTOM_H
	ui.add_child(panel)
	var pad := MarginContainer.new()
	for side in ["left", "right", "top", "bottom"]:
		pad.add_theme_constant_override("margin_" + side, 8)
	panel.add_child(pad)
	var col := VBoxContainer.new()
	pad.add_child(col)
	var ph := Label.new()
	ph.text = "Players"
	col.add_child(ph)
	legend = GridContainer.new()
	legend.columns = 5
	col.add_child(legend)
	col.add_child(HSeparator.new())
	log_list = ItemList.new()
	log_list.size_flags_vertical = Control.SIZE_EXPAND_FILL
	log_list.add_theme_font_size_override("font_size", 13)
	log_list.item_selected.connect(func(i: int): seek(i + 1))
	col.add_child(log_list)

	# Bottom: the current line, then the timeline controls.
	var bottom := PanelContainer.new()
	bottom.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_WIDE)
	bottom.offset_top = -BOTTOM_H
	ui.add_child(bottom)
	var bcol := VBoxContainer.new()
	bottom.add_child(bcol)
	line_label = Label.new()
	line_label.clip_text = true
	bcol.add_child(line_label)
	summary_label = Label.new()
	summary_label.clip_text = true
	summary_label.add_theme_color_override("font_color", Color(0.75, 0.75, 0.72))
	summary_label.add_theme_font_size_override("font_size", 13)
	bcol.add_child(summary_label)
	var ctl := HBoxContainer.new()
	ctl.add_theme_constant_override("separation", 6)
	bcol.add_child(ctl)
	for spec in [["|◀", func(): seek(0), "Start (Home)"],
			["◀◀", func(): jump_turn(-1), "Previous turn (Shift+Left)"],
			["◀", func(): step(-1), "Step back (Left)"]]:
		ctl.add_child(_button(spec[0], spec[1], spec[2]))
	play_btn = _button("▶", toggle_play, "Play / pause (Space)")
	play_btn.custom_minimum_size = Vector2(40, 0)
	ctl.add_child(play_btn)
	for spec in [["▶", func(): step(1), "Step forward (Right)"],
			["▶▶", func(): jump_turn(1), "Next turn (Shift+Right)"],
			["▶|", func(): seek(replay.step_count() if replay else 0), "End (End)"]]:
		ctl.add_child(_button(spec[0], spec[1], spec[2]))
	speed_pick = OptionButton.new()
	for sp in SPEEDS:
		speed_pick.add_item(sp[0])
	speed_pick.select(speed)
	speed_pick.item_selected.connect(set_speed)
	speed_pick.focus_mode = Control.FOCUS_NONE
	ctl.add_child(speed_pick)
	slider = HSlider.new()
	slider.min_value = 0
	slider.step = 1
	slider.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	slider.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	slider.focus_mode = Control.FOCUS_NONE
	slider.value_changed.connect(func(v: float): seek(int(v)))
	ctl.add_child(slider)
	pos_label = Label.new()
	pos_label.custom_minimum_size = Vector2(190, 0)
	ctl.add_child(pos_label)

	tooltip = PanelContainer.new()
	tooltip.visible = false
	tooltip.mouse_filter = Control.MOUSE_FILTER_IGNORE
	ui.add_child(tooltip)
	tooltip_text = Label.new()
	tooltip.add_child(tooltip_text)

	file_dialog = FileDialog.new()
	file_dialog.access = FileDialog.ACCESS_FILESYSTEM
	file_dialog.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	file_dialog.filters = PackedStringArray(["*.jsonl, *.jsonl.gz ; Game logs"])
	file_dialog.current_dir = root_dir.path_join("viewer/samples")
	file_dialog.file_selected.connect(func(p: String): open_log(p))
	ui.add_child(file_dialog)


func _button(text: String, cb: Callable, tip: String) -> Button:
	var b := Button.new()
	b.text = text
	b.tooltip_text = tip
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(cb)
	return b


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
