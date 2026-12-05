## Replay viewer (M2): open a game log (.jsonl or .jsonl.gz), show owners and army counts per
## territory, a timeline (slider, step, turn jumps, play/pause with speeds) and the action log.
## All game state comes from ReplayLog (Rust); this script only draws and handles input.
## Command line (after `--`): --log FILE, --pos N (position to show), --root DIR (repository
## root for the log's map_file), --screenshot FILE.png (save one frame and quit).
## Keys: Left/Right step, Shift+Left/Right previous/next turn, Space play/pause, Home/End, F fit,
## T trail on/off. M3 adds the turn trail, ships on seas, army pills, and the Decision, Chart and
## Attitudes tabs beside the action log, plus a result banner.
extends Node2D

## Emitted by request_retry() (the "Retry as … from here" button, disabled until live play
## exists, M4): play on from this log position as `seat`. See docs/godot-plan.md, "Retry from
## a replay position", for what the engine needs to support it.
signal retry_requested(log_path: String, action_index: int, seat: int)

const BadgeLayerScript := preload("res://scripts/badge_layer.gd")
const RecentLogsScript := preload("res://scripts/recent_logs.gd")
const SI := preload("res://scripts/scenario_info.gd")
## Base seconds per action at each speed; PACE scales it by the kind of action.
const SPEEDS := [["Slow", 1.0], ["Normal", 0.4], ["Fast", 0.12], ["Very fast", 0.03]]
## Playback hold per action class (ReplayLog.line_paces()), times the speed's base delay:
## marshal battles and conquests hold longer, failed battles and plain moves are quicker.
const PACE := {"marshal_battle": 2.5, "conquest": 1.8, "battle": 0.7, "move": 0.5, "other": 1.0}
const ATTITUDE_COLOURS := {"friendly": Color("#6fcf6f"), "warm": Color("#b5d98a"), "neutral": Color(0.8, 0.8, 0.78),
	"wary": Color("#e8b04a"), "hostile": Color("#e86a5a")}
const RETRY_TIP := "Take over the selected player from this position and play on: a new game (same dice up to here), logged to runs/human/."
const RETRY_OFF_TIP := "This log can't be retried (no seed, or it doesn't replay cleanly)."

## A log to open on the next _ready (set by the map browser's recent list).
static var pending_log := ""
## request_retry() opens the play scene on the fork (tests turn this off).
var retry_opens_play := true
const PANEL_W := 420.0
const TAB_LOG := 0
const TAB_DECISION := 1
const TAB_CHART := 2
const TAB_ATTITUDES := 3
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
var _paces := PackedStringArray()
var _marshal_names := PackedStringArray()
var _has_vp := false
var _cities := {}  # territory -> victory city name

# UI
var file_label: Label
var status: Label
var slider: HSlider
var pos_label: Label
var play_btn: Button
var speed_pick: OptionButton
var legend: GridContainer
var news: NewsStack
var legend_scroll: ScrollContainer  ## the players table, scrolling past LEGEND_MAX_H
var side_panel: PanelContainer
var bottom_panel: PanelContainer
const LEGEND_MAX_H := 300.0
var treaty_label: Label  ## treaties in force at the shown position (balance round)
var _hd := {}
var _legend_rows: Array = []  # per seat: [swatch, name, terr, armies, cards]
var log_list: ItemList
var line_label: Label
var summary_label: Label
var tooltip: PanelContainer
var tooltip_text: Label
var file_dialog: FileDialog
var players_head: Label
var recent_btn: MenuButton
var retry_seat: OptionButton
var retry_btn: Button
var tabs: TabContainer
var decision_panel: DecisionPanel
var chart_view: ChartView
var metric_pick: OptionButton
var attitude_tree: Tree
var result_label: Label
var trail_check: CheckBox
var _has_attitudes := false


func _ready() -> void:
	var args := _args()
	root_dir = args.get("root", Paths.repo_root())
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
	if pending_log != "":
		path = pending_log
		pending_log = ""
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
	_paces = replay.line_paces()
	_names = PackedStringArray()
	var hd := replay.header()
	for p in hd.players:
		_names.append(p.label)
	_marshal_names = hd.marshal_names
	_has_vp = not (hd.victory_cities as Array).is_empty()
	_cities.clear()
	for vc in hd.victory_cities:
		_cities[int(vc.territory)] = vc.city
	view.badges.set_vp(_cities)
	_hd = hd
	RecentLogsScript.add(path)

	file_label.text = path.get_file()
	slider.max_value = replay.step_count()
	_fill_log()
	chart_view.set_chart(replay.chart(), seat_colours)
	metric_pick.clear()
	for m in chart_view.chart.get("metrics", PackedStringArray()):
		metric_pick.add_item(m)
	if metric_pick.item_count > 0:
		metric_pick.select(maxi(0, (chart_view.chart.metrics as PackedStringArray).find(chart_view.metric)))
	_has_attitudes = replay.has_attitudes()
	tabs.set_tab_hidden(TAB_ATTITUDES, not _has_attitudes)
	if not _has_attitudes and tabs.current_tab == TAB_ATTITUDES:
		tabs.current_tab = TAB_LOG
	_build_legend()
	_fill_news(hd)
	_fill_retry_seats()
	retry_btn.disabled = not replay.can_retry()
	retry_btn.tooltip_text = RETRY_TIP if replay.can_retry() else RETRY_OFF_TIP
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


## Playtest 3: the news of the whole log, shown up to the position (`news.set_upto`).
func _fill_news(hd: Dictionary) -> void:
	news.cities = _cities
	news.minors = {}
	for i in (hd.players as Array).size():
		if bool(hd.players[i].get("minor", false)):
			news.minors[i] = true
	news.upto = 0
	news.reset(replay.state(0).alive)
	for k in range(1, replay.step_count() + 1):
		news.feed(replay.line(k), k, false)


## The nation's short name for the news ("France").
func nation_name(s: int) -> String:
	var ps: Array = _hd.get("players", [])
	var short := str(ps[s].get("short", "")) if s >= 0 and s < ps.size() else ""
	if short == "":
		short = _names[s] if s >= 0 and s < _names.size() else "?"
	if short.ends_with(")") and short.contains(" ("):
		short = short.substr(0, short.rfind(" ("))
	return short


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
	view.badges.set_units(state.cavalry, state.artillery)
	view.badges.set_marshals(_marshal_markers())
	view.ships.set_armies(BadgeLayerScript.armies_at_sea(state, marshal_name, seat_colour))
	view.trail.set_marks(replay.marks(p), seat_colours)
	view.ships.set_ships(state.ships, seat_colours)
	view.badges.set_fortresses(SI.fortress_marks(_hd, owner))
	var tl := SI.treaty_lines(SI.tsrc(_hd, state), int(state.get("round", 0)), _names)
	treaty_label.visible = not tl.is_empty()
	treaty_label.text = "⚖ At peace (no attacks between them):\n  " + "\n  ".join(tl) if not tl.is_empty() else ""
	chart_view.set_position_marker(p)
	news.set_upto(p)
	_update_tab()
	_update_result()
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


## territory -> {"names", "colour"} for every marshal on the board at this position.
func _marshal_markers() -> Dictionary:
	return BadgeLayerScript.markers_from(state.marshals, marshal_name, seat_colour, state.get("owner", PackedInt32Array()))


## Fill the visible side tab for the current position (the others update when shown).
func _update_tab() -> void:
	if replay == null:
		return
	match tabs.current_tab:
		TAB_DECISION:
			decision_panel.show_decision(replay.decision(pos))
		TAB_ATTITUDES:
			_fill_attitudes()


func _fill_attitudes() -> void:
	attitude_tree.clear()
	var root := attitude_tree.create_item()
	var a := replay.attitudes(pos)
	if a.is_empty():
		var it := attitude_tree.create_item(root)
		it.set_text(0, "No attitudes yet (they are logged at the end of each turn).")
		return
	var head := attitude_tree.create_item(root)
	head.set_text(0, "After turn %d" % a.turn)
	head.set_custom_color(0, Color(0.7, 0.7, 0.68))
	for row in a.rows:
		var it := attitude_tree.create_item(root)
		var f := int(row.from)
		var t := int(row.to)
		it.set_text(0, "%s → %s" % [_short(f), _short(t)])
		it.set_custom_color(0, seat_colour(f).lightened(0.3))
		it.set_text(1, "%s (%+.2f)" % [row.label, float(row.beta)])
		it.set_custom_color(1, ATTITUDE_COLOURS.get(str(row.label), Color.WHITE))
		it.set_text(2, str(row.reason))
		it.set_tooltip_text(2, str(row.reason))


func _short(seat: int) -> String:
	var ps: Array = replay.header().players
	return str(ps[seat].short) if seat >= 0 and seat < ps.size() else "?"


## Result banner at the last position of a finished log.
func _update_result() -> void:
	var res = replay.header().result
	if res == null or pos < replay.step_count():
		result_label.visible = false
		return
	var w = res.get("winner")
	var text := "Game over"
	if w != null and int(w) >= 0 and int(w) < _names.size():
		text = "Winner: %s" % _names[int(w)]
	elif res.get("reason") != null:
		text = "Game over (%s)" % res.reason
	if res.get("turns") != null:
		text += " after %d turns" % int(res.turns)
	result_label.text = text
	result_label.visible = true


func marshal_name(id: int) -> String:
	if id >= 0 and id < _marshal_names.size() and _marshal_names[id] != "":
		return _marshal_names[id]
	return "Army %d" % id


func _turn_text(p: int) -> String:
	var t := replay.turn_at(p)
	if p == replay.step_count() and replay.header().result != null:
		return "game over"
	return "setup" if t == 0 else "turn %d" % t


func set_trail(on: bool) -> void:
	view.trail.visible_trail = on
	view.trail.queue_redraw()
	if trail_check:
		trail_check.set_pressed_no_signal(on)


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


## Seconds playback holds line k (1..step_count): the speed's base delay times PACE of the
## line's class.
func step_delay(k: int) -> float:
	var base: float = SPEEDS[speed][1]
	var cls := _paces[k - 1] if k >= 1 and k <= _paces.size() else "other"
	return base * float(PACE.get(cls, 1.0))


func _process(delta: float) -> void:
	if not playing or replay == null:
		return
	_acc += delta
	while playing:
		if pos >= replay.step_count():
			stop()
			break
		var wait := step_delay(pos + 1)
		if _acc < wait:
			break
		_acc -= wait
		step(1)


func _unhandled_input(event: InputEvent) -> void:
	if not is_instance_valid(camera) or not camera.is_inside_tree() or is_queued_for_deletion():
		return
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
		KEY_T:
			set_trail(not view.trail.visible_trail)
		KEY_O:
			file_dialog.popup_centered_ratio(0.6)
		_:
			return
	get_viewport().set_input_as_handled()


func _hover(screen_pos: Vector2) -> void:
	if data == null or state.is_empty():
		return
	var mp := camera.screen_to_map(screen_pos)
	var t := data.territory_at(mp)
	view.set_hovered(t)
	if screen_pos.x > get_viewport_rect().size.x - PANEL_W:
		tooltip.visible = false
		return
	var z := view.sea_at(mp, 18.0 / camera.zoom.x) if data.sea_count() > 0 else -1
	if z >= 0:
		var sl := PackedStringArray([data.sea_name(z)])
		sl.append_array(view.ships.zone_lines(z, _names))
		_show_tooltip(sl, screen_pos)
		return
	if t < 0:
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
	var mn := view.badges.marshal_names(t)
	if not mn.is_empty():
		lines.append(("Marshal: " if mn.size() == 1 else "Marshals: ") + ", ".join(mn))
	if _cities.has(t):
		lines.append("Victory city: %s (1 VP)" % _cities[t])
	if SI.scaled(_hd):
		lines.append("Province income: %d pts (%d make 1)" % [SI.points_at(_hd, t, o), int(_hd.income_scale)])
	lines.append_array(SI.fortress_lines(_hd, t, o, _names))
	_show_tooltip(lines, screen_pos)


func _show_tooltip(lines: PackedStringArray, screen_pos: Vector2) -> void:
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
	var heads := ["", "Player", "Terr", "Armies", "Cards"]
	if _has_vp:
		heads.append("VP")
	legend.columns = heads.size()
	for head in heads:
		legend.add_child(_cell(head, head != "Player" and head != "", Color(0.7, 0.7, 0.68)))
	var h := replay.header()
	var vp_to_win := int(h.victory_vp)
	players_head.text = "Players" + (" · %d VP wins" % vp_to_win if _has_vp and vp_to_win > 0 else "")
	for s in replay.player_count():
		var sw := ColorRect.new()
		sw.color = seat_colour(s)
		sw.custom_minimum_size = Vector2(14, 14)
		sw.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		legend.add_child(sw)
		var name_l := _cell(h.players[s].label, false)
		name_l.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		name_l.clip_text = true
		name_l.tooltip_text = h.players[s].spec
		name_l.mouse_filter = Control.MOUSE_FILTER_STOP
		legend.add_child(name_l)
		var row: Array[Control] = [sw, name_l]
		for k in (4 if _has_vp else 3):
			var l := _cell("", true)
			legend.add_child(l)
			row.append(l)
		_legend_rows.append(row)


func _fit_side_panel() -> void:
	if side_panel == null or bottom_panel == null:
		return
	var h := maxf(BOTTOM_H, bottom_panel.size.y)
	side_panel.offset_bottom = -h
	if camera != null:
		camera.margins = Rect2(0, TOP_H, PANEL_W, h)


func _fit_legend() -> void:
	if legend_scroll != null:
		legend_scroll.custom_minimum_size.y = minf(legend.get_combined_minimum_size().y, LEGEND_MAX_H)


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
		if row.size() > 5:
			(row[5] as Label).text = str(state.vp[s])
		# Playtest 3: eliminated factions (and rebel seats not risen yet) leave the table.
		for c in row:
			c.modulate = Color.WHITE
			c.visible = alive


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
	trail_check = CheckBox.new()
	trail_check.text = "Trail (T)"
	trail_check.button_pressed = true
	trail_check.focus_mode = Control.FOCUS_NONE
	trail_check.tooltip_text = "Arrows and placements of the turn being shown"
	trail_check.toggled.connect(set_trail)
	var fit_btn := Button.new()
	fit_btn.text = "Fit (F)"
	fit_btn.pressed.connect(func(): camera.fit())
	row.add_child(fit_btn)
	row.add_child(trail_check)
	recent_btn = MenuButton.new()
	recent_btn.text = "Recent"
	recent_btn.flat = false
	recent_btn.tooltip_text = "Recently opened game logs"
	recent_btn.about_to_popup.connect(func(): RecentLogsScript.fill_menu(recent_btn.get_popup()))
	recent_btn.get_popup().index_pressed.connect(func(i: int):
		var p = recent_btn.get_popup().get_item_metadata(i)
		if p is String:
			open_log(p))
	row.add_child(recent_btn)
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
	panel.clip_contents = true
	ui.add_child(panel)
	side_panel = panel
	var pad := MarginContainer.new()
	for side in ["left", "right", "top", "bottom"]:
		pad.add_theme_constant_override("margin_" + side, 8)
	panel.add_child(pad)
	var col := VBoxContainer.new()
	pad.add_child(col)
	players_head = Label.new()
	players_head.text = "Players"
	col.add_child(players_head)
	# Playtest 3: the table scrolls past LEGEND_MAX_H (20 seats in Europe) so the tabs below,
	# the chart included, keep their room.
	legend_scroll = ScrollContainer.new()
	legend_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	col.add_child(legend_scroll)
	legend = GridContainer.new()
	legend.columns = 5
	legend.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	legend.minimum_size_changed.connect(_fit_legend)
	legend_scroll.add_child(legend)
	treaty_label = Label.new()
	treaty_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	treaty_label.add_theme_font_size_override("font_size", 12)
	treaty_label.add_theme_color_override("font_color", Color("#a9c4de"))
	treaty_label.visible = false
	col.add_child(treaty_label)
	# Retry from here (M4): visible, disabled until live play exists.
	var retry_row := HBoxContainer.new()
	col.add_child(retry_row)
	retry_seat = OptionButton.new()
	retry_seat.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	retry_seat.clip_text = true
	retry_seat.focus_mode = Control.FOCUS_NONE
	retry_seat.tooltip_text = "The player to take over"
	retry_row.add_child(retry_seat)
	retry_btn = Button.new()
	retry_btn.text = "Retry from here"
	retry_btn.disabled = true
	retry_btn.tooltip_text = RETRY_OFF_TIP
	retry_btn.focus_mode = Control.FOCUS_NONE
	retry_btn.pressed.connect(request_retry)
	retry_row.add_child(retry_btn)
	result_label = Label.new()
	result_label.visible = false
	result_label.add_theme_color_override("font_color", Color("#f2d16b"))
	result_label.add_theme_font_size_override("font_size", 16)
	col.add_child(result_label)
	col.add_child(HSeparator.new())
	tabs = TabContainer.new()
	tabs.size_flags_vertical = Control.SIZE_EXPAND_FILL
	tabs.custom_minimum_size = Vector2(0, 240)
	tabs.focus_mode = Control.FOCUS_NONE
	col.add_child(tabs)
	log_list = ItemList.new()
	log_list.name = "Log"
	log_list.add_theme_font_size_override("font_size", 13)
	log_list.item_selected.connect(func(i: int): seek(i + 1))
	tabs.add_child(log_list)
	decision_panel = DecisionPanel.new()
	decision_panel.name = "Decision"
	tabs.add_child(decision_panel)
	var chart_box := VBoxContainer.new()
	chart_box.name = "Chart"
	tabs.add_child(chart_box)
	metric_pick = OptionButton.new()
	metric_pick.focus_mode = Control.FOCUS_NONE
	metric_pick.item_selected.connect(func(i: int): chart_view.set_metric(metric_pick.get_item_text(i)))
	chart_box.add_child(metric_pick)
	chart_view = ChartView.new()
	chart_view.size_flags_vertical = Control.SIZE_EXPAND_FILL
	chart_view.custom_minimum_size = Vector2(0, 150)
	chart_view.seek_requested.connect(func(p: int): seek(p))
	chart_box.add_child(chart_view)
	attitude_tree = Tree.new()
	attitude_tree.name = "Attitudes"
	attitude_tree.columns = 3
	attitude_tree.hide_root = true
	attitude_tree.add_theme_font_size_override("font_size", 13)
	attitude_tree.set_column_expand(0, false)
	attitude_tree.set_column_custom_minimum_width(0, 150)
	attitude_tree.set_column_expand(1, false)
	attitude_tree.set_column_custom_minimum_width(1, 110)
	tabs.add_child(attitude_tree)
	tabs.tab_changed.connect(func(_i: int): _update_tab())

	# Bottom: the current line, then the timeline controls.
	var bottom := PanelContainer.new()
	bottom.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_WIDE)
	bottom.offset_top = -BOTTOM_H
	bottom.grow_vertical = Control.GROW_DIRECTION_BEGIN
	ui.add_child(bottom)
	bottom_panel = bottom
	# Playtest 3: the side panel ends where the bottom bar really starts (its rows can be
	# taller than BOTTOM_H with the theme's fonts), so the chart isn't hidden behind it.
	bottom.resized.connect(_fit_side_panel)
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

	# Playtest 3: the news stack at the map's left edge.
	news = NewsStack.new()
	news.name = "News"
	news.offset_right = -PANEL_W
	news.offset_bottom = -BOTTOM_H
	news.nation = nation_name
	news.terr = func(t: int) -> String: return data.territory_name(t) if data != null else str(t)
	news.colour = seat_colour
	ui.add_child(news)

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


func _fill_retry_seats() -> void:
	var keep := retry_seat.selected
	retry_seat.clear()
	for s in replay.player_count():
		retry_seat.add_item(_names[s], s)
	retry_seat.select(clampi(keep, 0, replay.player_count() - 1) if keep >= 0 else 0)


## What "retry as this player from here" will need: the log, the position (the number of
## actions applied, 0 = setup) and the seat to take over, plus context for the UI.
func retry_request() -> Dictionary:
	var seat := retry_seat.get_selected_id() if retry_seat.selected >= 0 else -1
	return {
		"log_path": log_path,
		"action_index": pos,
		"seat": seat,
		"turn": replay.turn_at(pos) if replay else 0,
		"label": _names[seat] if seat >= 0 and seat < _names.size() else "",
	}


## Retry from here: emits retry_requested, then opens the play scene, which replays the log up
## to this position (same seed, so the same dice) and hands the selected seat to you.
func request_retry() -> void:
	var r := retry_request()
	retry_requested.emit(r.log_path, r.action_index, r.seat)
	if retry_opens_play and replay != null and replay.can_retry():
		# Loaded here, not preloaded: play.gd preloads this script.
		load("res://scripts/play.gd").pending_fork = {"log_path": r.log_path, "action_index": r.action_index, "seat": r.seat, "name": "You"}
		get_tree().change_scene_to_file("res://scenes/play.tscn")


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
