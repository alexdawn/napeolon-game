## Live play of Napoleonic Europe 1805 (the `napoleonic-europe` presets): a GameSession (Rust)
## with human and AI seats. The session runs the game on its own thread; this script polls it
## every frame, plays AI moves back at a readable pace (the replay viewer's pacing classes), and
## turns map clicks into actions from the prompt's ranges. All rules, odds, legal choices and the
## board come from Rust: the board is the event replay of the session's redacted lines, as in the
## replay viewer.
##
## Hot seat (two or more humans): after a human ends a turn, the AI moves that follow are held
## back; a cover ("Start Bea's turn") appears before the next human's prompt, and only after
## Start do those AI moves play, then the turn begins.
##
## Keys (also in the top bar's tooltips): E end the phase, Esc cancel the selection (or the
## menu), Enter confirm, S skip to my turn, T trail, F fit, G supply, I income, H rules,
## D diplomacy, L show or hide the log, M menu. Shift-click places one infantry.
##
## Armies: click a territory with your army (gold ring) to select it (or its card in the footer
## bar), then a green territory to march or a red one to attack (odds and both sides' units shown
## first). Battles and joining open the battle window (press on, retreat, join with an army).
## Garrison attacks are battles too. A placement click selects the territory and offers
## infantry, cavalry and artillery; occupy and fortify have a "By type" mix. Ships: click a sea
## to select one of your ship groups there, then a ringed sea to sail it, a coast to unload or
## land. The reinforce panel adds reform, appeasing unrest and subsidies.
extends Node2D

const BadgeLayerScript := preload("res://scripts/badge_layer.gd")
const RecentLogsScript := preload("res://scripts/recent_logs.gd")
const ReplayScript := preload("res://scripts/replay.gd")
const SI := preload("res://scripts/scenario_info.gd")
const UnitIcons := preload("res://scripts/unit_icons.gd")
const SPEEDS := [["Slow", 1.0], ["Normal", 0.5], ["Fast", 0.15], ["Instant", 0.0]]
const PACE := {"marshal_battle": 2.5, "conquest": 1.8, "battle": 0.7, "move": 0.5, "other": 1.0}
const PANEL_W := 400.0
const TOP_H := 40.0
const BOTTOM_H := 84.0
const RING_SOURCE := Color("#e8c14a")
const RING_TARGET := Color("#e34948")
const RING_FRIEND := Color("#2a9d5c")
const RING_SELECTED := Color("#111111")
const RING_STAY := Color("#4f9fd8")  ## standing access: stay in a partner's land as a guest
const PHASE_TITLES := {"reinforce": "Reinforce", "attack": "Attack", "occupy": "Move in", "fortify": "Fortify",
	"battle": "Battle", "join": "Join the battle", "respond": "Answer an offer", "access_end": "Access ended", "game_over": "Game over"}

## The new-game request for the next _ready (set by the new-game screen).
static var pending_request := {}
## A retry for the next _ready (set by the replay viewer): {log_path, action_index, seat, name}.
static var pending_fork := {}

var root_dir := ""
var session: GameSession
var data: MapData
var view: MapView
var camera: MapCamera
var seat_colours: Array[Color] = []
var humans := PackedInt32Array()
var names := PackedStringArray()
var shown := 0  ## positions drawn (lines played back)
var steps := 0  ## lines received
var prompt = null  ## Dictionary or null (as of the last poll)
var prompt_id := -1
var finished := false
var game_error := ""
var speed := 1
var skipping := false
var holding := false  ## hot seat: AI moves after a human's turn wait for the cover
var last_human := -1  ## the human whose turn was last started (hot seat)
var state := {}
var sel_from := -1
var sel_to := -1
## Naval (M5): the selected ship group (own ships in one sea; a group is one counter on the
## map, split by unticking ships) and the actions queued for it: a group move or unload is one
## action per ship underneath, submitted one prompt at a time.
var sel_zone := -1
var sel_group := -1  # the engine's group id (phase 4) of the selected ships
var sel_ships: Array = []  # ship ids
var sel_land := -1  # unload / landing target awaiting confirmation
var sel_load := -1  # territory to load from, awaiting a count
var pending: Array = []
## Napoleonic (M6): the selected army (marshal id), the forage overlay, typed counts.
var sel_army := -1
var sel_via := -1  ## march through: the access partner's territory crossed to sel_to (-1: a plain march)
var forage_on := false
var _forage := PackedInt32Array()
var _marshal_names := PackedStringArray()
var _cities := {}
var _has_vp := false
var by_type := false
var type_spins: Array = []
var rules_dialog: AcceptDialog
var _acc := 0.0
var _ui_prompt_id := -2
var _board := false
var _result_shown := false
## Playtest round (quick wins): the province income overlay (I), VP stars, saves, the battle
## modal, the menu, drag-to-move.
var income_on := false
var _income := PackedInt32Array()  # per territory, scenario province values (empty: none)
var _minors := {}  # seat -> true
var saved_steps := -1  ## `steps` at the last save (-1: never saved)
var watching := false  ## after a surrender: every seat is an AI
## The human's current army battle, from the lines: {to, from, rounds: [[att_loss, def_loss]],
## joined: [{marshal, from, count}], open}; empty when none.
var battle_track := {}
var _end_armed := false  ## "Finish attacking" pressed once with armies still able to move
var _drag_from := -1  ## territory a piece drag started on (-1: none)
var _drag_start := Vector2.ZERO
var _drag_moved := false

# UI
var status: Label
var log_btn: Button
var log_box: VBoxContainer
var log_visible := true
var treasury_box: HBoxContainer
var treasury_top: Label
var army_bar: HBoxContainer
var _army_bar_key := ""
var legend: GridContainer
var _legend_rows: Array = []
var prompt_title: Label
var prompt_hint: Label
var prompt_box: VBoxContainer
var log_list: ItemList
var line_label: Label
var speed_pick: OptionButton
var skip_btn: Button
var end_btn: Button
var error_label: Label
var cover: Control
var cover_label: Label
var cover_btn: Button
var result_box: PanelContainer
var result_label: Label
var result_log: Label
var tooltip: PanelContainer
var tooltip_text: Label
var place_count: SpinBox
var count_slider: HSlider
var count_label: Label
var pool_label: Label
var treasury_label: Label
var income_label: Label  ## scaled province income: points, carry (balance round)
var treaty_label: Label  ## treaties in force under the score table (balance round)
var _hd := {}  ## the log header (fortresses, treaties, province points)
var _drawn := {}  ## seat -> points drawn from the treasury at its last turn start
var end_panel: PanelContainer
var battle_layer: Control  ## the battle modal (dims and blocks the map)
var battle_view: BattleView
var value_legend: PanelContainer
var value_legend_title: Label
var value_legend_bar: TextureRect
var value_legend_lo: Label
var value_legend_hi: Label
var levelup_layer: Control  ## the level-up window (playtest 2)
var levelup_box: VBoxContainer
var show_ai_battles := true  ## other seats' battles play back in the modal
var _watch_hold := 0.0  ## seconds the playback waits for a watched battle
var _watch_close := false  ## close the watched battle when the wait is over
var battle_box: HBoxContainer  ## the battle's buttons (join, fight, press on, retreat, close)
var menu_layer: Control
var menu_box: VBoxContainer
var drag_ghost: Control
var _bold: FontVariation
var cover_sub: Label
var diplo_btn: Button
var diplo: DiplomacyView  ## the diplomacy screen (D)
var respond_layer: Control  ## the offer modal: the acting seat answers an offer
var respond_title: Label
var respond_label: Label
var respond_detail: Label
var respond_box: HBoxContainer
var respond_editor: VBoxContainer  ## counter offers: the terms editor
var _last_action := {}  ## the action of the last line shown (hot-seat cover texts)
## Playtest 3: the log filter. Every line shown is kept in `_entries` ({md, text, seat, colour,
## tooltip, cats}); the list shows those whose categories are on (or all with "All").
const LOG_CATS := [["battles", "Battles", "Battles between marshals"], ["territory", "Territory", "Provinces changing hands (conquests, revolts, uprisings, liberation)"],
	["marshals", "Marshals", "Marshals killed or captured"], ["defeats", "Defeats", "Factions defeated"],
	["diplomacy", "Diplomacy", "Offers, treaties signed and broken, guests overstaying or sent home (subsidies: All)"]]
var log_filter := {"all": false, "battles": true, "territory": true, "marshals": true, "defeats": true, "diplomacy": true}
var _entries: Array = []
var log_filter_box: HBoxContainer
var news: NewsStack


func _ready() -> void:
	root_dir = Paths.repo_root()
	camera = MapCamera.new()
	add_child(camera)
	view = MapView.new()
	add_child(view)
	camera.view = view
	camera.margins = Rect2(0, TOP_H, PANEL_W, BOTTOM_H)
	camera.hovered.connect(_hover)
	camera.clicked.connect(_click)
	_build_ui()
	if not pending_request.is_empty():
		var req := pending_request
		pending_request = {}
		var e := start(req)
		if e != "":
			status.text = "Could not start: " + e
	elif not pending_fork.is_empty():
		var f := pending_fork
		pending_fork = {}
		var e := start_fork(f.log_path, int(f.action_index), int(f.seat), str(f.get("name", "You")))
		if e != "":
			status.text = "Could not retry: " + e
		elif f.get("saved", false):
			saved_steps = int(f.action_index)
	var args := ReplayScript._args()
	if args.has("screenshot") and session:
		set_speed(SPEEDS.size() - 1)
		for i in 600:
			await get_tree().process_frame
			if can_act():
				break
		if args.has("click"):
			for t in str(args["click"]).split(",", false):
				click_territory(int(t))
				await get_tree().process_frame
		await RenderingServer.frame_post_draw
		await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(args["screenshot"])
		print("saved ", args["screenshot"])
		get_tree().quit()


## Start a game from a new-game request. Returns "" or the error.
func start(req: Dictionary, runs_dir := "") -> String:
	abandon()
	return _begin(GameSession.start(req, root_dir, runs_dir))


## Retry from a replay position: replay the log up to `action_index` actions (shown at once),
## then play on as `seat`. Returns "" or the error.
func start_fork(log_path: String, action_index: int, seat: int, player_name := "You", runs_dir := "") -> String:
	abandon()
	return _begin(GameSession.start_fork(log_path, action_index, seat, player_name, root_dir, runs_dir))


func _begin(s: GameSession) -> String:
	if not s.is_ok():
		return s.get_error()
	session = s
	humans = s.human_seats()
	names = s.seat_names()
	shown = 0
	steps = 0
	prompt = null
	finished = false
	game_error = ""
	holding = false
	last_human = -1
	_board = false
	_result_shown = false
	_ui_prompt_id = -2
	saved_steps = -1
	watching = humans.is_empty()
	if skip_btn != null:
		skip_btn.visible = not watching
	battle_track = {}
	_clear(battle_box)
	battle_layer.visible = false
	menu_layer.visible = false
	_end_armed = false
	_drag_from = -1
	log_list.clear()
	_entries.clear()
	news.reset([])
	result_box.visible = false
	cover.visible = false
	var md := MapData.load(s.map_path(), "")
	if not md.is_ok():
		return md.get_error()
	data = md
	view.build(md)
	camera.fit()
	status.text = "Starting…"
	return ""


## Stop the game thread (the log so far stays on disk).
func abandon() -> void:
	if session:
		session.abandon()


func _exit_tree() -> void:
	abandon()


func _notification(what: int) -> void:
	if what == NOTIFICATION_WM_CLOSE_REQUEST or what == NOTIFICATION_PREDELETE:
		abandon()


func seat_colour(s: int) -> Color:
	return seat_colours[s] if s >= 0 and s < seat_colours.size() else MapView.seat_colour(-1)


func is_human(seat: int) -> bool:
	return humans.has(seat)


## Humans still in the game (hot seat needs two).
func alive_humans() -> int:
	var n := 0
	for h in humans:
		if state.is_empty() or (state.alive as Array)[h]:
			n += 1
	return n


func _setup_board() -> void:
	_board = true
	seat_colours.clear()
	var hd := session.header()
	var nations: Array = hd.nations
	for s in session.player_count():
		var c := MapView.seat_colour(s)
		if s < nations.size() and Color.html_is_valid(str(nations[s].colour)):
			c = Color.html(str(nations[s].colour))
		seat_colours.append(c)
	names = PackedStringArray()
	for p in hd.players:
		names.append(p.label)
	_marshal_names = hd.marshal_names
	_cities.clear()
	for vc in hd.victory_cities:
		_cities[int(vc.territory)] = vc.city
	_has_vp = not _cities.is_empty()
	_minors.clear()
	var majors := 0
	for i in (hd.players as Array).size():
		if bool(hd.players[i].get("minor", false)):
			_minors[i] = true
		else:
			majors += 1
	view.badges.set_vp(_cities)
	_hd = hd
	_income = province_values(hd)
	set_income(income_on)
	_build_legend()
	_draw_position(0)
	news.cities = _cities
	news.minors = _minors
	news.reset(state.get("alive", []))
	# Minor powers don't count as players (playtest).
	status.text = "%s · %s · %d players%s · log %s" % [data.get_name(), hd.ruleset, majors,
		" + %d minors" % _minors.size() if not _minors.is_empty() else "", session.log_file()]
	if watching:
		status.text = "Watching (all AI) · " + status.text


## Per territory: the scenario's province value (the income layer), or empty without one.
func province_values(hd: Dictionary) -> PackedInt32Array:
	var out := PackedInt32Array()
	if SI.scaled(hd):
		# Scaled income (balance round): the points each province pays its holder now.
		return SI.point_values(hd, state.get("owner", hd.get("home_of", PackedInt32Array())))
	var sc_name := str(hd.get("scenario", ""))
	if sc_name == "" or sc_name == "<null>":
		return out
	var parsed = JSON.parse_string(FileAccess.get_file_as_string(session.map_path()))
	if not (parsed is Dictionary) or not (parsed.get("scenarios") is Dictionary):
		return out
	var sc = parsed.scenarios.get(sc_name)
	if sc == null:
		# The header may carry the scenario's display name; take the only one then.
		for k in parsed.scenarios:
			if str(parsed.scenarios[k].get("name", "")) == sc_name or parsed.scenarios.size() == 1:
				sc = parsed.scenarios[k]
	if not (sc is Dictionary) or not (sc.get("province_values") is Dictionary):
		return out
	var pv: Dictionary = sc.province_values
	for t in data.territory_count():
		out.append(int(pv.get(data.territory_name(t), 0)))
	return out


func set_income(on: bool) -> void:
	income_on = on and not _income.is_empty()
	if income_on and forage_on:
		forage_on = false
		view.badges.set_forage(PackedInt32Array())
	view.badges.set_income(_income if income_on else PackedInt32Array())
	_update_value_layer()


## Income and forage layers colour the provinces by value (playtest 2), with a legend.
const INCOME_GRADIENT := [Color("#f4ecd8"), Color("#e9c46a"), Color("#c47f17"), Color("#7a3f06")]
const FORAGE_GRADIENT := [Color("#c0392b"), Color("#ee9a3a"), Color("#f2e394"), Color("#7cc06a"), Color("#1e7b3a")]


func _gradient(stops: Array) -> Gradient:
	var g := Gradient.new()
	var offs := PackedFloat32Array()
	var cols := PackedColorArray()
	for i in stops.size():
		offs.append(float(i) / (stops.size() - 1))
		cols.append(stops[i])
	g.offsets = offs
	g.colors = cols
	return g


func _update_value_layer() -> void:
	if view == null or value_legend == null:
		return
	if income_on and not _income.is_empty():
		var g := _gradient(INCOME_GRADIENT)
		var r := view.set_value_layer(_income, g)
		_show_value_legend("Province points (%d make 1)" % int(_hd.income_scale) if SI.scaled(_hd) else "Province income", g, r)
		view.badges.set_layer(_income, false)
	elif forage_on and not _forage.is_empty():
		# Playtest 3: supply = forage available minus the units there; shortfalls in red.
		var g := _gradient(FORAGE_GRADIENT)
		var sup := supply_values()
		var f := PackedInt32Array()
		for v in sup:
			f.append(clampi(v, -6, 6))
		var r := view.set_value_layer(f, g, Vector2i(-6, 6))
		_show_value_legend("Supply: forage − units (red: short)", g, r)
		view.badges.set_layer(sup, true)
	else:
		view.set_value_layer(PackedInt32Array(), null)
		value_legend.visible = false
		view.badges.set_layer(PackedInt32Array())


## Supply per territory: the units its forage feeds (armies' trains included) minus the units
## on it; negative where units go hungry and take attrition.
func supply_values() -> PackedInt32Array:
	var out := PackedInt32Array()
	var armies: PackedInt32Array = state.get("armies", PackedInt32Array())
	for t in mini(armies.size(), _forage.size()):
		out.append(_forage[t] - armies[t])
	return out


func _show_value_legend(title: String, g: Gradient, r: Vector2i) -> void:
	value_legend.visible = true
	var tex := GradientTexture2D.new()
	tex.gradient = g
	tex.width = 200
	tex.height = 14
	value_legend_bar.texture = tex
	value_legend_title.text = title
	value_legend_lo.text = str(r.x)
	value_legend_hi.text = str(r.y)


func _build_value_legend(ui: CanvasLayer) -> void:
	value_legend = PanelContainer.new()
	value_legend.visible = false
	value_legend.mouse_filter = Control.MOUSE_FILTER_IGNORE
	value_legend.anchor_top = 1.0
	value_legend.anchor_bottom = 1.0
	value_legend.offset_left = 12
	value_legend.offset_top = -BOTTOM_H - 70
	value_legend.offset_bottom = -BOTTOM_H - 10
	ui.add_child(value_legend)
	var col := VBoxContainer.new()
	value_legend.add_child(col)
	value_legend_title = Label.new()
	col.add_child(value_legend_title)
	var row := HBoxContainer.new()
	col.add_child(row)
	value_legend_lo = Label.new()
	row.add_child(value_legend_lo)
	value_legend_bar = TextureRect.new()
	value_legend_bar.custom_minimum_size = Vector2(200, 14)
	value_legend_bar.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	value_legend_bar.stretch_mode = TextureRect.STRETCH_SCALE
	row.add_child(value_legend_bar)
	value_legend_hi = Label.new()
	row.add_child(value_legend_hi)


# ------------------------------------------------------------------------- polling and pacing


func _process(delta: float) -> void:
	if session == null:
		return
	poll_once()
	if not _board:
		return
	advance(delta)
	_update_prompt_ui()
	if tooltip.visible and (battle_layer.visible or levelup_layer.visible or menu_layer.visible):
		tooltip.visible = false


## One poll of the session (also called by tests).
func poll_once() -> void:
	var r := session.poll()
	steps = int(r.get("steps", steps))
	prompt = r.get("prompt")
	prompt_id = int(r.get("prompt_id", -1))
	finished = bool(r.get("finished", false))
	game_error = str(r.get("error", ""))
	if not _board and session.has_board():
		_setup_board()


func step_delay(k: int) -> float:
	var base: float = SPEEDS[speed][1]
	var l := session.line(k)
	return base * float(PACE.get(str(l.get("pace", "other")), 1.0))


## Play queued lines back: AI lines one per paced delay, human lines at once.
func advance(delta: float) -> void:
	if cover.visible:
		return
	if battle_layer.has_meta("watch"):
		_watch_hold -= delta
		if _watch_hold > 0.0 and not skipping and speed != SPEEDS.size() - 1:
			return
		_watch_hold = 0.0
		# Close when the battle is over, or when the human may move (an unfinished battle
		# stays open while an AI thinks between rounds).
		if _watch_close or skipping or speed == SPEEDS.size() - 1 or (shown >= steps and (prompt != null or finished)):
			_close_watch()
	if holding:
		if prompt != null and int(prompt.seat) != last_human and is_human(int(prompt.seat)) and alive_humans() >= 2:
			show_cover(int(prompt.seat))
			return
		if prompt != null or finished:
			holding = false
		else:
			return
	_acc += delta
	while shown < steps:
		var k := shown + 1
		var l := session.line(k)
		var p := int(l.player)
		var instant := skipping or speed == SPEEDS.size() - 1 or is_human(p) or k <= session.fork_prefix()
		# Playtest 2: a seat's run of ship moves plays as one step (only its first line waits).
		if not instant and k > 1 and _is_naval_move(l):
			var prev := session.line(k - 1)
			instant = int(prev.player) == p and _is_naval_move(prev)
		if not instant:
			var wait := step_delay(k)
			if _acc < wait:
				break
			_acc -= wait
		show_line(k)
		if humans.size() >= 2 and is_human(p) and str(l.action.get("kind", "")) == "end_turn" and alive_humans() >= 2:
			holding = true
			break
	if shown >= steps:
		_acc = 0.0
		if prompt != null:
			skipping = false
	# Hot seat: a cover before a human's (non-setup) turn when another human played last.
	if not holding and shown == steps and prompt != null and humans.size() >= 2 and alive_humans() >= 2:
		var seat := int(prompt.seat)
		if is_human(seat) and seat != last_human:
			show_cover(seat)
	if finished and shown == steps and not _result_shown:
		_show_result()


func show_line(k: int) -> void:
	var l := session.line(k)
	_last_action = l.get("action", {}) if l.get("action") is Dictionary else {}
	var entry := {"md": {"k": k}, "text": str(l.text), "seat": int(l.player), "cats": line_cats(l),
		"colour": Color("#f2c46b") if _is_battle_line(l) else null}
	_entries.append(entry)
	if _log_passes(entry.cats):
		_add_log_item(entry)
	line_label.text = str(l.text)
	news.feed(l, k)
	for e in l.get("events", []):
		# Rookie marshals: the new commander's name from now on.
		if str(e.get("kind", "")) == "marshal_rookie":
			var mid := int(e.get("marshal", -1))
			if mid >= 0:
				if _marshal_names.size() <= mid:
					_marshal_names.resize(mid + 1)
				_marshal_names[mid] = str(e.get("name", ""))
		if str(e.get("kind", "")) == "turn_started":
			_drawn[int(e.get("player", -1))] = int(e.get("treasury", 0)) if e.get("treasury") != null else 0
			# The whole treasury is drawn into the turn's points.
			treasury[int(e.get("player", -1))] = 0
		elif str(e.get("kind", "")) == "banked":
			treasury[int(e.get("player", -1))] = int(e.get("treasury", 0))
	var in_battle := _track_battle(l)
	if in_battle:
		if not battle_track.has("lines"):
			battle_track["lines"] = []
		(battle_track.lines as Array).append(k)
	_draw_position(k)
	if in_battle and not is_human(int(battle_track.get("attacker", -1))):
		_watch_battle(k)
	if in_battle and battle_track.get("ended", false):
		_collapse_battle_log()


var _icons := {}


func _seat_icon(seat: int) -> Texture2D:
	if not _icons.has(seat):
		var img := Image.create(10, 10, false, Image.FORMAT_RGBA8)
		img.fill(seat_colour(seat))
		_icons[seat] = ImageTexture.create_from_image(img)
	return _icons[seat]


## Playtest 2: once a battle is fought, its lines (the march, joins, each round) fold into one
## summary line; clicking it shows them again.
func _collapse_battle_log() -> void:
	var ks: Array = battle_track.get("lines", [])
	if ks.size() < 2:
		return
	# The entries: the battle's lines become one summary (their categories together).
	var at := -1
	var cats := []
	for j in range(_entries.size() - 1, -1, -1):
		var md: Dictionary = _entries[j].md
		if md.has("k") and ks.has(int(md.k)):
			for c in _entries[j].cats:
				if not cats.has(c):
					cats.append(c)
			_entries.remove_at(j)
			at = j
	var summary := {"md": {"summary": true, "ks": ks.duplicate(), "expanded": false}, "text": _battle_summary_text(),
		"seat": int(battle_track.get("attacker", -1)), "cats": cats, "colour": Color("#f2c46b"), "tooltip": "Click to show the battle's lines"}
	if at >= 0:
		_entries.insert(at, summary)
	if not log_filter.all:
		_rebuild_log()
		return
	var first := -1
	for i in range(log_list.item_count - 1, -1, -1):
		var md = log_list.get_item_metadata(i)
		if md is Dictionary and md.has("k") and ks.has(int(md.k)):
			log_list.remove_item(i)
			first = i
	if first < 0:
		return
	var text := _battle_summary_text()
	var i := log_list.add_item(text, _seat_icon(int(battle_track.get("attacker", -1))))
	log_list.set_item_metadata(i, {"summary": true, "ks": ks.duplicate(), "expanded": false})
	log_list.set_item_custom_fg_color(i, Color("#f2c46b"))
	log_list.set_item_tooltip(i, "Click to show the battle's lines")
	log_list.move_item(i, first)
	log_list.select(first)
	log_list.ensure_current_is_visible.call_deferred()


func _battle_summary_text() -> String:
	var rounds: Array = battle_track.get("rounds", [])
	var la := 0
	var ld := 0
	for r in rounds:
		la += int(r[0])
		ld += int(r[1])
	var head: String = _result_head()[0]
	return "▸ ⚔ %s · %d round%s, losses %d / %d" % [head, rounds.size(), "" if rounds.size() == 1 else "s", la, ld]


## Playtest 3: a line's log categories (for the filter): battles between marshals, territory
## changes, marshals killed or captured, factions defeated, diplomacy.
static func line_cats(l: Dictionary) -> Array:
	var out := []
	for e in l.get("events", []):
		var c := ""
		match str(e.get("kind", "")):
			"army_battle":
				if e.get("attacker") != null and e.get("defender") != null:
					c = "battles"
			"conquered", "revolt", "liberated":
				c = "territory"
			"uprising":
				c = "territory" if bool(e.get("taken", false)) else ""
			"landed":
				c = "territory" if bool(e.get("conquered", false)) else ""
			"marshal_lost":
				c = "marshals"
			"eliminated":
				c = "defeats"
			"offer_made", "offer_answered", "treaty_broken", "army_expelled", "overstay":
				c = "diplomacy"
		if c != "" and not out.has(c):
			out.append(c)
	var ak := str((l.get("action", {}) as Dictionary).get("kind", "")) if l.get("action") is Dictionary else ""
	if ak in ["offer", "respond", "break_treaty"] and not out.has("diplomacy"):
		out.append("diplomacy")
	return out


func _log_passes(cats: Array) -> bool:
	if log_filter.all:
		return true
	for c in cats:
		if log_filter.get(c, false):
			return true
	return false


func _add_log_item(entry: Dictionary, follow := true) -> void:
	var i := log_list.add_item(str(entry.text), _seat_icon(int(entry.seat)))
	log_list.set_item_metadata(i, (entry.md as Dictionary).duplicate())
	if entry.get("colour") != null:
		log_list.set_item_custom_fg_color(i, entry.colour)
	if entry.has("tooltip"):
		log_list.set_item_tooltip(i, str(entry.tooltip))
	if follow:
		log_list.select(i)
		# Follow the newest line (deferred: the list lays out the new item first).
		log_list.ensure_current_is_visible.call_deferred()


## The log list again from the entries, for the current filter.
func _rebuild_log() -> void:
	log_list.clear()
	for e in _entries:
		if _log_passes(e.cats):
			var md: Dictionary = e.md
			if md.get("summary", false):
				md.expanded = false
			_add_log_item(e, false)
	if log_list.item_count > 0:
		log_list.select(log_list.item_count - 1)
		log_list.ensure_current_is_visible.call_deferred()


## Turn a filter toggle on or off ("all": every line).
func set_log_filter(cat: String, on: bool) -> void:
	log_filter[cat] = on
	if cat != "all" and on:
		log_filter.all = false
	_sync_filter_buttons()
	_rebuild_log()


func _sync_filter_buttons() -> void:
	if log_filter_box == null:
		return
	for b in log_filter_box.get_children():
		if b is Button:
			(b as Button).set_pressed_no_signal(bool(log_filter.get(str(b.get_meta("cat", "")), false)))


## Lines the log would show with the filter (for tests).
func log_shown_count() -> int:
	return log_list.item_count


## Expand or fold a battle summary in the log.
func _on_log_clicked(index: int, _at: Vector2, _button: int) -> void:
	var md = log_list.get_item_metadata(index)
	if not (md is Dictionary and md.get("summary", false)):
		return
	var ks: Array = md.ks
	if md.expanded:
		for j in ks.size():
			log_list.remove_item(index + 1)
		md.expanded = false
		log_list.set_item_text(index, "▸" + log_list.get_item_text(index).substr(1))
	else:
		for j in ks.size():
			var k := int(ks[j])
			var l := session.line(k)
			var n := log_list.add_item("      " + str(l.text), _seat_icon(int(l.player)))
			log_list.set_item_metadata(n, {"k": k, "child": true})
			log_list.set_item_custom_fg_color(n, Color("#d8c9a0"))
			log_list.move_item(n, index + 1 + j)
		md.expanded = true
		log_list.set_item_text(index, "▾" + log_list.get_item_text(index).substr(1))
	log_list.set_item_metadata(index, md)


## Lines the log shows (a folded battle counts its lines).
func log_line_count() -> int:
	var n := 0
	for e in _entries:
		var md: Dictionary = e.md
		n += (md.ks as Array).size() if md.get("summary", false) else 1
	return n


const NAVAL_MOVES := ["move_ship", "move_group", "join_group", "split_ship", "load", "load_units", "build"]


static func _is_naval_move(l: Dictionary) -> bool:
	return str((l.get("action", {}) as Dictionary).get("kind", "")) in NAVAL_MOVES and not _is_battle_line(l)


static func _is_battle_line(l: Dictionary) -> bool:
	for e in l.get("events", []):
		if str(e.get("kind", "")) in ["battle", "army_battle", "army_joined", "conquered"]:
			return true
	return false


func _draw_position(p: int) -> void:
	shown = p
	state = session.state(p)
	var owner: PackedInt32Array = state.owner
	var cols := PackedColorArray()
	for t in owner.size():
		cols.append(seat_colour(owner[t]))
	view.set_territory_colours(cols)
	var badge_cols := PackedColorArray()
	for c in cols:
		badge_cols.append(c.darkened(0.12))
	view.set_badges(state.armies, badge_cols, session.changed(p))
	view.badges.set_units(state.cavalry, state.artillery)
	view.badges.set_marshals(_marshal_markers())
	view.ships.set_armies(BadgeLayerScript.armies_at_sea(state, marshal_name, seat_colour))
	view.trail.set_marks(session.marks(p), seat_colours)
	view.ships.set_ships(state.ships, seat_colours)
	view.badges.set_fortresses(SI.fortress_marks(_hd, owner))
	if SI.scaled(_hd):
		_income = SI.point_values(_hd, owner)
		if income_on:
			view.badges.set_income(_income)
			_update_value_layer()
	# Forage as of the lines received (the prompt's is only fresh on the human's turn).
	var fnow: PackedInt32Array = session.forage_now()
	if not fnow.is_empty() and fnow != _forage:
		_forage = fnow
		if forage_on:
			view.badges.set_forage(_forage)
	if forage_on:
		_update_value_layer()
	_update_treaties()
	_update_piece_marks()
	_update_legend()
	_update_treasury()
	_update_army_bar()


## Treaties in force at the shown position, under the score table.
func _update_treaties() -> void:
	if treaty_label == null:
		return
	var lines := SI.treaty_lines(SI.tsrc(_hd, state), int(state.get("round", 0)), names)
	treaty_label.visible = not lines.is_empty()
	treaty_label.text = "⚖ At peace (no attacks between them):\n  " + "\n  ".join(lines) if not lines.is_empty() else ""


## Warnings and hints on the counters: a red glow on the human's territories holding more than
## their forage feeds; in the human's attack phase, darker counters for what can't move or
## attack any more (spent armies, garrisons with no attack).
func _update_piece_marks() -> void:
	var warn := {}
	var owner: PackedInt32Array = state.get("owner", PackedInt32Array())
	var armies: PackedInt32Array = state.get("armies", PackedInt32Array())
	if not _forage.is_empty():
		for t in mini(owner.size(), _forage.size()):
			# The human's territories (every seat's when watching after a surrender).
			if (is_human(owner[t]) or humans.is_empty()) and armies[t] > _forage[t]:
				warn[t] = true
	view.badges.set_warnings(warn)
	# Playtest 3: a skull and crossbones where units take attrition, besides the glow.
	view.badges.set_skulls(warn)
	var dim := {}
	var spent := {}
	if can_act() and str(prompt.phase) == "attack" and prompt.get("marches") != null:
		var seat := int(prompt.seat)
		var live := {}
		for m in prompt.get("marches", []):
			if _live(m):
				live[int(m.marshal)] = true
		for m in state.marshals:
			if int(m.get("owner", -1)) == seat and m.get("territory") != null and not live.has(int(m.id)):
				var t := int(m.territory)
				if not spent.has(t):
					spent[t] = []
				spent[t].append(marshal_name(int(m.id)))
		for t in owner.size():
			if owner[t] == seat and armies[t] > 1 and _attack_from(t).is_empty() and not _has_march_from(t):
				dim[t] = true
	view.badges.set_dimmed(dim, spent)


func _has_march_from(t: int) -> bool:
	for m in prompt.get("marches", []):
		if int(m.from) == t and _live(m):
			return true
	return false


## A march entry that can still do something (march, attack or embark).
static func _live(m: Dictionary) -> bool:
	return not (m.get("to", []) as Array).is_empty() or not (m.get("embark", []) as Array).is_empty()


## territory -> {names, colour, units} for the marshal markers and army pills.
func _marshal_markers() -> Dictionary:
	return BadgeLayerScript.markers_from(state.marshals, marshal_name, seat_colour, state.get("owner", PackedInt32Array()))


func _marshal_owner(id: int) -> int:
	for m in state.get("marshals", []):
		if int(m.id) == id:
			return int(m.get("owner", -1))
	return -1


func marshal_name(id: int) -> String:
	if id >= 0 and id < _marshal_names.size() and _marshal_names[id] != "":
		return _marshal_names[id]
	return "Army %d" % id


func set_forage(on: bool) -> void:
	forage_on = on
	if on and income_on:
		income_on = false
		view.badges.set_income(PackedInt32Array())
	view.badges.set_forage(_forage if on else PackedInt32Array())
	_update_value_layer()


func show_cover(seat: int) -> void:
	cover_label.text = "%s's turn" % names[seat] if seat < names.size() else "Next player"
	cover_btn.text = "Start %s's turn" % (names[seat] if seat < names.size() else "")
	cover_sub.text = "Pass the screen. Moves since your last turn play back after Start."
	# Diplomacy: an offer goes to the responder at once, then back to the proposer.
	if prompt != null and str(prompt.phase) == "respond":
		var o = prompt.diplomacy.get("respond") if prompt.get("diplomacy") != null else null
		var from := nation_name(int(o.from)) if o != null else nation_name(int(prompt.current))
		cover_label.text = "Pass to %s" % nation_name(seat)
		cover_sub.text = "%s makes %s an offer. %s answers it now; then the screen goes back to %s." % [from, nation_name(seat), nation_name(seat), from]
		cover_btn.text = "I am %s: show the offer" % nation_name(seat)
		if o != null and bool(o.get("counter", false)):
			# Counter offers: the proposer answers the responder's terms.
			var by := nation_name(int(o.to))
			cover_label.text = "Back to %s" % nation_name(seat)
			cover_sub.text = "%s counters %s's offer with other terms. %s accepts or rejects them now." % [by, nation_name(seat), nation_name(seat)]
			cover_btn.text = "I am %s: show the counter" % nation_name(seat)
	elif prompt != null and str(prompt.phase) == "access_end":
		cover_label.text = "Pass to %s" % nation_name(seat)
		cover_sub.text = "%s's military access in %s's land has ended. %s decides now whether its army leaves or stays; then the screen goes back to %s." % [
			nation_name(seat), nation_name(_access_end_host()), nation_name(seat), nation_name(int(prompt.current))]
		cover_btn.text = "I am %s: decide" % nation_name(seat)
	elif prompt != null and str(_last_action.get("kind", "")) in ["respond", "counter"] and int(_last_action.get("from", -1)) == seat:
		cover_label.text = "Back to %s" % nation_name(seat)
		cover_sub.text = "The offer has been answered (see the log). %s's turn goes on." % nation_name(seat)
		cover_btn.text = "Continue %s's turn" % nation_name(seat)
	elif prompt != null and str(_last_action.get("kind", "")) == "access_end" and int(prompt.current) == seat:
		cover_label.text = "Back to %s" % nation_name(seat)
		cover_sub.text = "The guest army's decision is made (see the log). %s's turn goes on." % nation_name(seat)
		cover_btn.text = "Continue %s's turn" % nation_name(seat)
	cover_btn.set_meta("seat", seat)
	close_diplomacy()
	cover.visible = true


func start_turn() -> void:
	var seat := int(cover_btn.get_meta("seat", -1))
	cover.visible = false
	holding = false
	last_human = seat
	_ui_prompt_id = -2


func _show_result() -> void:
	_result_shown = true
	var hd := session.header()
	var res = hd.result
	var text := "Game over"
	if game_error != "" and game_error != "abandoned":
		text = "The game stopped: " + game_error
	elif res != null:
		var w = res.get("winner")
		text = ("Winner: %s" % names[int(w)]) if w != null and int(w) < names.size() else "Game over (%s)" % res.get("reason", "?")
		# Rounds (every seat moved once), not per-seat turns (playtest 2).
		var rounds := int(state.get("round", 0))
		if rounds > 0:
			text += " after %d round%s" % [rounds, "" if rounds == 1 else "s"]
		elif res.get("turns") != null:
			text += " after %d turns" % int(res.turns)
	result_label.text = text.replace(" after ", "\nafter ")
	result_log.text = "Log: " + session.log_file()
	result_box.visible = true
	RecentLogsScript.add(_log_path())


func _log_path() -> String:
	var f := session.log_file()
	return f if f.is_absolute_path() else root_dir.path_join(f)


func set_speed(i: int) -> void:
	speed = clampi(i, 0, SPEEDS.size() - 1)
	speed_pick.select(speed)


## True when the human to move can act now.
func can_act() -> bool:
	return prompt != null and shown == steps and not cover.visible and not holding and not finished and not battle_layer.has_meta("watch")


# ------------------------------------------------------------------------- the prompt


func _update_prompt_ui() -> void:
	var pid := prompt_id if can_act() else -1
	if pid == _ui_prompt_id:
		return
	_ui_prompt_id = pid
	if pid < 0:
		_rebuild_prompt()
		return
	if not pending.is_empty():
		_run_pending()
		return
	sel_from = -1
	sel_to = -1
	sel_via = -1
	by_type = false
	if sel_army >= 0 and _march(sel_army).is_empty():
		sel_army = -1
	sel_land = -1
	sel_load = -1
	if _group_ships(sel_zone).is_empty() and _build_zone(sel_zone).is_empty():
		sel_zone = -1
		sel_group = -1
		sel_ships = []
	elif not _group_ships(sel_zone).is_empty():
		# Follow the selected group (a merge may have renamed it: take a kept ship's group).
		var keep := sel_ships.duplicate()
		var gid := sel_group
		var found := false
		for sh in _group_ships(sel_zone):
			if int(sh.get("group", sh.ship)) == gid:
				found = true
		if not found:
			for sh in _group_ships(sel_zone):
				if keep.has(int(sh.ship)):
					gid = int(sh.get("group", sh.ship))
					found = true
					break
		if found:
			_select_group(gid)
		else:
			sel_zone = -1
			sel_group = -1
			sel_ships = []
	_rebuild_prompt()


## Submit the next queued per-ship action, if it is still offered; else drop the queue.
func _run_pending() -> void:
	var a: Dictionary = pending.pop_front()
	if not _offered(a):
		pending.clear()
		_ui_prompt_id = -2
		return
	var e := act(a, true)
	if e != "":
		pending.clear()


func _clear(box: Container) -> void:
	for c in box.get_children():
		box.remove_child(c)
		c.queue_free()


func _rebuild_prompt() -> void:
	_clear(prompt_box)
	place_count = null
	count_slider = null
	end_panel.visible = false
	_end_armed = false
	pool_label.visible = false
	treasury_label.visible = false
	income_label.visible = false
	error_label.text = ""
	if not battle_layer.has_meta("watch"):
		_clear(battle_box)
	var keep_result := battle_layer.visible and battle_layer.has_meta("result")
	if not keep_result and not battle_layer.has_meta("watch"):
		battle_layer.visible = false
	_update_piece_marks()
	_update_treasury()
	_update_army_bar()
	levelup_layer.visible = false
	respond_layer.visible = false
	if can_act():
		diplo.remember(prompt)
		if str(prompt.phase) in ["respond", "access_end"]:
			close_diplomacy()
	diplo_btn.visible = not diplo.last_dip.is_empty()
	diplo.refresh()
	if not can_act():
		view.badges.set_rings({})
		view.badges.set_access({})
		view.ships.set_rings({})
		view.set_sea_rings({})
		if keep_result:
			_battle_result_buttons()
		if watching and not finished:
			prompt_title.text = "Watching"
			prompt_hint.text = "You surrendered; the AIs play on. Menu → Main menu to leave."
			return
		if finished:
			prompt_title.text = "Game over"
			prompt_hint.text = ""
		elif prompt != null and shown < steps:
			prompt_title.text = "Playing back moves…"
			prompt_hint.text = "S skips to your turn."
		else:
			prompt_title.text = "Waiting…"
			prompt_hint.text = "The AIs are thinking." if not cover.visible else ""
		return
	if keep_result:
		_battle_result_buttons()
	var p: Dictionary = prompt
	var phase := str(p.phase)
	var who := names[int(p.seat)] if int(p.seat) < names.size() else "?"
	var rnd := int(state.get("round", 0))
	prompt_title.text = "%s · %s%s" % [who, PHASE_TITLES.get(phase, phase), " · round %d" % rnd if rnd > 0 else ""]
	if p.get("pool") != null and int(p.pool) > 0 and phase == "reinforce":
		pool_label.text = "%d points left" % int(p.pool)
		pool_label.visible = true
	if phase == "reinforce":
		income_label.text = SI.income_text(_hd, state, int(p.seat))
		income_label.visible = income_label.text != ""
	if p.get("treasury") != null and phase == "reinforce":
		var drawn := int(_drawn.get(int(p.seat), 0))
		treasury_label.text = ("Includes %d from the treasury. " % drawn if drawn > 0 else "") + "Points you bank are kept for later turns."
		treasury_label.visible = true
	if p.has("forage"):
		_forage = PackedInt32Array(p.forage)
		if forage_on:
			view.badges.set_forage(_forage)
			_update_value_layer()
	match phase:
		"reinforce":
			if sel_zone >= 0 and _build_zone(sel_zone).size() > 0:
				_prompt_build(p)
			elif sel_from >= 0 and p.get("raise") != null:
				_prompt_recruit(p)
			else:
				_prompt_place(p)
			_prompt_nation(p)
			_prompt_bank(p)
		"attack":
			if sel_zone >= 0:
				_prompt_group(p)
			elif sel_army >= 0:
				_prompt_army(p)
			else:
				_prompt_attack(p)
		"occupy":
			_prompt_occupy(p)
		"fortify":
			_prompt_fortify(p)
		"battle", "join":
			_prompt_battle(p)
		"respond":
			_prompt_respond(p)
		"access_end":
			_prompt_access_end(p)
		_:
			prompt_hint.text = "This phase (%s) is not playable here yet." % phase
	_prompt_level_ups(p)
	if not phase in ["battle", "join"] and battle_track.get("open", false) and int(battle_track.get("attacker", -1)) == int(p.seat):
		_show_battle_result()
	var ce = p.get("can_end")
	if ce != null and not phase in ["battle", "join"]:
		end_btn.text = end_label(str(ce), phase)
		end_btn.tooltip_text = END_TIPS.get(str(ce), "")
		end_panel.visible = true
	_update_rings()


const END_TIPS := {
	"end_attack": "Stop attacking and marching this turn and go on to the end-of-turn move (fortify).",
	"end_turn": "Finish your turn; the next player moves.",
}


## The end-phase button's label: what pressing it does, not "end attacks" (playtest: that read
## as "end the battle").
static func end_label(ce: String, phase: String) -> String:
	if ce == "end_attack":
		return "Finish attacking →  (E)"
	if phase == "reinforce":
		return "Done placing →  (E)"
	return "End turn →  (E)"


## Own armies that could still march or attack this turn (for the light end-phase confirm).
func idle_armies() -> int:
	var n := 0
	if prompt == null or str(prompt.phase) != "attack":
		return 0
	for m in prompt.get("marches", []):
		if _live(m):
			n += 1
	return n


func _prompt_place(p: Dictionary) -> void:
	if p.get("place") == null and p.get("raise") == null:
		prompt_hint.text = ""
		return
	prompt_hint.text = "%d points to spend. Click a ringed territory to place infantry or raise cavalry (%d) and artillery (%d); shift-click places 1 infantry." % [
		int(p.pool), int(p.raise.cavalry_cost), int(p.raise.artillery_cost)] if p.get("raise") != null else "%d points to spend." % int(p.pool)
	if p.get("build") != null and not (p.build.zones as Array).is_empty():
		prompt_hint.text += "\nShips: click a ringed sea to build (fleet %d, transport %d points)." % [int(p.build.fleet_cost), int(p.build.transport_cost)]


func _prompt_attack(p: Dictionary) -> void:
	if sel_from < 0:
		prompt_hint.text = "Pick a territory to attack from (gold rings), or end attacks."
		if not _own_ship_zones().is_empty():
			prompt_hint.text += "\nShips: click a sea with your ships to select them."
		if not (p.get("marches", []) as Array).is_empty():
			prompt_hint.text = "Pick an army or a garrison to attack from (gold rings), or end attacks."
		return
	var a := _attack_from(sel_from)
	if sel_to < 0:
		prompt_hint.text = "%s: pick a target (red rings). Esc cancels." % data.territory_name(sel_from)
		return
	# Europe 1805 (`battles.garrison`): every garrison attack is a battle.
	_prompt_garrison_battle(a)


## Garrison battles (`battles.garrison`): a garrison attack opens the battle window (rounds,
## press on or retreat, armies in reach joining), like an army's march; no dice count, no blitz.
func _prompt_garrison_battle(a: Dictionary) -> void:
	var o := garrison_odds(a, sel_to)
	prompt_hint.text = "Attack %s with the garrison of %s: a battle in rounds, as with an army. Armies in reach may join, and you press on or retreat after each round." % [
		data.territory_name(sel_to), data.territory_name(sel_from)]
	if not o.is_empty():
		prompt_hint.text += "\n%d%% to win if fought to the end (no joins). Yours %s vs theirs %s%s." % [roundi(float(o.p_win) * 100),
			kinds_text(o.attackers), kinds_text(o.defenders), ", incl. %d walls" % int(o.walls) if int(o.get("walls", 0)) > 0 else ""]
	var row := HBoxContainer.new()
	prompt_box.add_child(row)
	var b := Button.new()
	b.name = "Confirm"
	b.text = "Attack: open the battle (Enter)"
	var from := sel_from
	var to := sel_to
	b.pressed.connect(func(): act({"kind": "blitz", "from": from, "to": to}))
	row.add_child(b)
	row.add_child(_cancel_button())


## The typed odds of a garrison battle from the prompt's `attack` entry `a` on `t` ({} if none).
static func garrison_odds(a: Dictionary, t: int) -> Dictionary:
	var to: Array = a.get("to", [])
	var odds: Array = a.get("odds", [])
	var i := to.find(t)
	if i < 0:
		for k in to.size():
			if int(to[k]) == t:
				i = k
	return odds[i] if i >= 0 and i < odds.size() else {}


func _prompt_occupy(p: Dictionary) -> void:
	var o: Dictionary = p.occupy
	prompt_hint.text = "Move armies from %s into %s." % [data.territory_name(int(o.from)), data.territory_name(int(o.to))]
	if o.get("kinds") != null and by_type:
		_typed_row(o.kinds, int(o.min), int(o.max), "Move", func(k): act({"kind": "occupy_units", "units": k}))
	else:
		_count_row(int(o.min), int(o.max), int(o.max), "Move", func(n): act({"kind": "occupy", "count": n}))
	if o.get("kinds") != null:
		_by_type_toggle()


func _prompt_fortify(p: Dictionary) -> void:
	if sel_from < 0:
		prompt_hint.text = "Pick a territory to move armies from (gold rings), or end the turn."
		return
	var f := _fortify_from(sel_from)
	if sel_to < 0:
		prompt_hint.text = "%s: pick where to move (green rings). Esc cancels." % data.territory_name(sel_from)
		return
	prompt_hint.text = "Fortify %s from %s." % [data.territory_name(sel_to), data.territory_name(sel_from)]
	var mx := int(f.max)
	var maxes: Array = f.get("maxes", [])
	var i := (f.to as Array).find(sel_to)
	if i >= 0 and i < maxes.size():
		mx = int(maxes[i])
	if f.get("kinds") != null and by_type:
		_typed_row(f.kinds, 1, mx, "Fortify", func(k): act({"kind": "fortify_units", "from": sel_from, "to": sel_to, "units": k}))
	else:
		_count_row(1, mx, mx, "Fortify", func(n): act({"kind": "fortify", "from": sel_from, "to": sel_to, "count": n}))
	if f.get("kinds") != null:
		_by_type_toggle()
	prompt_box.add_child(_cancel_button())


func _count_row(lo: int, hi: int, initial: int, verb: String, cb: Callable) -> void:
	var row := HBoxContainer.new()
	prompt_box.add_child(row)
	count_slider = HSlider.new()
	count_slider.min_value = lo
	count_slider.max_value = hi
	count_slider.step = 1
	count_slider.value = initial
	count_slider.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	count_slider.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	count_slider.custom_minimum_size = Vector2(160, 0)
	row.add_child(count_slider)
	var b := Button.new()
	b.name = "Confirm"
	b.text = "%s %d (Enter)" % [verb, initial]
	count_slider.value_changed.connect(func(v): b.text = "%s %d (Enter)" % [verb, int(v)])
	b.pressed.connect(func(): cb.call(int(count_slider.value)))
	row.add_child(b)


func _cancel_button() -> Button:
	var c := Button.new()
	c.text = "Cancel (Esc)"
	c.pressed.connect(cancel)
	return c


func _attack_from(t: int) -> Dictionary:
	for a in prompt.get("attack", []):
		if int(a.from) == t:
			return a
	return {}


func _fortify_from(t: int) -> Dictionary:
	for f in prompt.get("fortify", []):
		if int(f.from) == t:
			return f
	return {}


func _update_rings() -> void:
	var r := {}
	if not can_act():
		view.badges.set_rings(r)
		view.badges.set_access({})
		return
	match str(prompt.phase):
		"reinforce":
			var pl = prompt.get("place")
			if pl != null:
				for t in pl.territories:
					r[int(t)] = RING_FRIEND
			if prompt.get("raise") != null:
				for site in prompt.raise.sites:
					r[int(site.territory)] = RING_FRIEND
			if sel_from >= 0:
				r[sel_from] = RING_SELECTED
		"battle", "join":
			var b = prompt.get("battle")
			if b != null:
				r[int(b.from)] = RING_SELECTED
				r[int(b.to)] = RING_TARGET
				for j in b.get("join", []):
					r[int(j.territory)] = RING_SOURCE
		"attack" when sel_army >= 0:
			var m := _march(sel_army)
			var own: PackedInt32Array = state.get("owner", PackedInt32Array())
			for a in _through(sel_army):
				var tt := int(a.to)
				r[tt] = RING_FRIEND if tt < own.size() and own[tt] == int(prompt.seat) else (RING_STAY if _access_land().has(tt) else RING_TARGET)
			for t in m.get("to", []):
				r[int(t.to)] = RING_TARGET if t.attack else (RING_STAY if t.get("stay", false) else RING_FRIEND)
			r[int(m.get("from", 0))] = RING_SELECTED
			if sel_to >= 0:
				r[sel_to] = RING_SELECTED
		"attack":
			if sel_from < 0:
				for a in prompt.get("attack", []):
					r[int(a.from)] = RING_SOURCE
				for m in prompt.get("marches", []):
					r[int(m.from)] = RING_SOURCE
			else:
				for t in _attack_from(sel_from).get("to", []):
					r[int(t)] = RING_TARGET
				r[sel_from] = RING_SELECTED
				if sel_to >= 0:
					r[sel_to] = RING_SELECTED
		"occupy":
			r[int(prompt.occupy.from)] = RING_SELECTED
			r[int(prompt.occupy.to)] = RING_SELECTED
		"fortify":
			if sel_from < 0:
				for f in prompt.get("fortify", []):
					r[int(f.from)] = RING_SOURCE
			else:
				for t in _fortify_from(sel_from).get("to", []):
					r[int(t)] = RING_FRIEND
				r[sel_from] = RING_SELECTED
				if sel_to >= 0:
					r[sel_to] = RING_SELECTED
	view.badges.set_rings(r)
	view.badges.set_access(_access_land() if can_act() and sel_army >= 0 else {})
	_update_sea_rings(r)


func _update_sea_rings(r: Dictionary) -> void:
	var sr := {}
	if can_act():
		var phase := str(prompt.phase)
		if phase == "reinforce" and prompt.get("build") != null:
			for z in prompt.build.zones:
				sr[int(z.zone)] = RING_FRIEND
		if phase == "attack":
			if sel_army >= 0:
				# Seas where the selected army may embark.
				for ship in _march(sel_army).get("embark", []):
					for sh in prompt.get("ships", []):
						if int(sh.ship) == int(ship):
							sr[int(sh.zone)] = RING_FRIEND
			elif sel_zone < 0:
				for z in _own_ship_zones():
					sr[z] = RING_SOURCE
			else:
				var targets := _sail_targets()
				for z in targets:
					var m: Dictionary = targets[z]
					sr[int(z)] = RING_TARGET if m.get("battle") != null or int(m.get("sinks", 0)) > 0 else RING_SOURCE
				for sh in _selected():
					for l in sh.get("load", []):
						r[int(l.from)] = RING_FRIEND
				var unl := _unload_targets()
				for t in unl:
					r[int(t)] = RING_TARGET if unl[t].get("landing") != null else RING_FRIEND
				if sel_land >= 0:
					r[sel_land] = RING_SELECTED
				if sel_load >= 0:
					r[sel_load] = RING_SELECTED
				view.badges.set_rings(r)
		if sel_zone >= 0:
			sr[sel_zone] = RING_SELECTED
	view.ships.set_rings(sr)
	view.set_sea_rings(sr)


# ------------------------------------------------------------------------- naval (M5, phase 4)


## The prompted seat's ships in zone z (prompt.ships entries).
func _group_ships(z: int) -> Array:
	var out := []
	if prompt == null or z < 0:
		return out
	for sh in prompt.get("ships", []):
		if int(sh.zone) == z:
			out.append(sh)
	return out


## The engine's ship groups in zone z (prompt.groups entries, attack phase).
func _zone_groups(z: int) -> Array:
	var out := []
	if prompt == null or z < 0:
		return out
	for g in prompt.get("groups", []):
		if int(g.zone) == z:
			out.append(g)
	return out


## The selected group's prompt entry ({} if none).
func _sel_group_info() -> Dictionary:
	for g in _zone_groups(sel_zone):
		if int(g.group) == sel_group:
			return g
	return {}


## Ships of the selected group (prompt.ships entries).
func _selected() -> Array:
	return _group_ships(sel_zone).filter(func(sh): return sel_ships.has(int(sh.ship)))


## Pick group `g` in the selected sea (sel_ships follows it).
func _select_group(g: int) -> void:
	sel_group = g
	sel_ships = []
	for sh in _group_ships(sel_zone):
		if int(sh.get("group", sh.ship)) == g:
			sel_ships.append(int(sh.ship))


## Seas holding own ships that can do something now.
func _own_ship_zones() -> Array:
	var out := []
	if prompt == null:
		return out
	for sh in prompt.get("ships", []):
		var z := int(sh.zone)
		if not out.has(z) and (not (sh.get("moves", []) as Array).is_empty() or not (sh.get("load", []) as Array).is_empty()
				or not (sh.get("unload", []) as Array).is_empty()):
			out.append(z)
	for g in prompt.get("groups", []):
		var z := int(g.zone)
		if not out.has(z) and (not (g.get("moves", []) as Array).is_empty() or not (g.get("unload", []) as Array).is_empty()):
			out.append(z)
	return out


func _build_zone(z: int) -> Dictionary:
	if prompt == null or prompt.get("build") == null:
		return {}
	for bz in prompt.build.zones:
		if int(bz.zone) == z:
			return bz
	return {}


## Is this action among the current prompt's options? (Queued per-ship actions are rechecked.)
func _offered(a: Dictionary) -> bool:
	if prompt == null:
		return false
	for sh in prompt.get("ships", []):
		if int(sh.ship) != int(a.get("ship", -1)):
			continue
		match str(a.kind):
			"move_ship":
				return (sh.get("moves", []) as Array).any(func(m): return int(m.to) == int(a.to))
			"unload":
				return (sh.get("unload", []) as Array).any(func(u): return int(u.to) == int(a.to))
			"load":
				return (sh.get("load", []) as Array).any(func(l): return int(l.from) == int(a.from) and int(l.max) >= int(a.count))
	return false


## The group's sail targets: its `move_group` targets, else (no group move) every target a
## selected ship can reach on its own.
func _sail_targets() -> Dictionary:
	var out := {}
	var g := _sel_group_info()
	for m in g.get("moves", []):
		out[int(m.to)] = m
	if out.is_empty():
		for sh in _selected():
			for m in sh.get("moves", []):
				if not out.has(int(m.to)):
					out[int(m.to)] = m
	return out


## Unload / landing targets of the group: its `unload_group` targets, else per ship.
func _unload_targets() -> Dictionary:
	var out := {}
	var g := _sel_group_info()
	for u in g.get("unload", []):
		out[int(u.to)] = u
	for sh in _selected():
		for u in sh.get("unload", []):
			if not out.has(int(u.to)):
				out[int(u.to)] = u
	return out


func _prompt_build(p: Dictionary) -> void:
	var bz := _build_zone(sel_zone)
	var f := maxi(1, int(bz.get("cost_factor", 1)))
	prompt_hint.text = "Build in %s (%d points left)." % [data.sea_name(sel_zone), int(p.pool)]
	if int(bz.get("sinks", 0)) > 0:
		prompt_hint.text += " A fleet here sinks %d enemy transport(s)." % int(bz.sinks)
	var row := HBoxContainer.new()
	prompt_box.add_child(row)
	for k in bz.kinds:
		var b := Button.new()
		var cost := (int(p.build.fleet_cost) if str(k) == "fleet" else int(p.build.transport_cost)) * f
		b.text = "Build %s (%d)" % [k, cost]
		b.pressed.connect(func(): act({"kind": "build", "zone": sel_zone, "ship_kind": str(k)}))
		row.add_child(b)
	row.add_child(_cancel_button())


static func group_label(g: Dictionary) -> String:
	var parts := PackedStringArray()
	if int(g.get("fleets", 0)) > 0:
		parts.append("⚓%d" % int(g.fleets))
	if int(g.get("transports", 0)) > 0:
		parts.append("⛵%d" % int(g.transports))
	var t := " ".join(parts)
	if int(g.get("cargo", 0)) > 0:
		t += " (+%d)" % int(g.cargo)
	return t


## The selected group (the engine's ship groups): its ships, split / merge, the odds of the
## moves on offer, and the load or unload being confirmed.
func _prompt_group(p: Dictionary) -> void:
	var groups := _zone_groups(sel_zone)
	var g := _sel_group_info()
	prompt_hint.text = "Ships in %s: click a ringed sea to sail the group, a green coast to load, a coast to unload or land." % data.sea_name(sel_zone)
	# Other groups here: switch to one, or merge it into this one.
	if groups.size() > 1:
		var gl := Label.new()
		gl.text = "Groups here (each sails as one):"
		gl.add_theme_font_size_override("font_size", 13)
		prompt_box.add_child(gl)
		for og in groups:
			var row := HBoxContainer.new()
			prompt_box.add_child(row)
			var gid := int(og.group)
			var cur := gid == sel_group
			var b := _button(("▶ " if cur else "") + _group_text(og), func():
				_select_group(gid)
				sel_land = -1
				sel_load = -1
				_rebuild_prompt(), "Select this group")
			b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			b.alignment = HORIZONTAL_ALIGNMENT_LEFT
			row.add_child(b)
			if not cur and not g.is_empty():
				var into := int(og.ships[0])
				row.add_child(_button("Merge in", func():
					act({"kind": "join_group", "ship": into, "into": int(g.ships[0])}), "Join that group into the selected one (free)"))
		if groups.size() > 2 and not g.is_empty():
			prompt_box.add_child(_button("Merge all groups here", func(): _merge_all(sel_zone), "Join every group in this sea into one (free)"))
	if not g.is_empty():
		var head := Label.new()
		head.text = "Selected: %s · %d move%s left" % [_group_text(g), int(g.moves_left), "" if int(g.moves_left) == 1 else "s"]
		head.autowrap_mode = TextServer.AUTOWRAP_WORD
		prompt_box.add_child(head)
	var sel := _selected()
	for sh in sel:
		var row := HBoxContainer.new()
		prompt_box.add_child(row)
		var l := Label.new()
		var id := int(sh.ship)
		var t := "  #%d %s · %d move%s" % [id, sh.kind, int(sh.moves_left), "" if int(sh.moves_left) == 1 else "s"]
		if str(sh.kind) == "transport":
			t += " · %d/%d%s" % [int(sh.cargo), int(sh.capacity), " " + kinds_text(sh.units) if sh.get("units") != null and int(sh.cargo) > 0 else ""]
			if sh.get("marshal") != null:
				t += " · " + marshal_name(int(sh.marshal))
			elif sh.get("loaded_this_turn", false):
				t += " (loaded)"
		l.text = t
		l.add_theme_font_size_override("font_size", 13)
		l.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		row.add_child(l)
		if sel.size() > 1 and sh.get("marshal") == null:
			row.add_child(_button("Split", func(): act({"kind": "split_ship", "ship": id}), "Take this ship out of the group (free)"))
	# Battle odds for the moves on offer.
	var odds := PackedStringArray()
	var targets := _sail_targets()
	for z in targets:
		var m: Dictionary = targets[z]
		if m.get("battle") != null:
			odds.append("%s: sea battle %d vs %d, %d%% to win" % [data.sea_name(int(z)), int(m.battle.attackers), int(m.battle.defenders), roundi(float(m.battle.p_win) * 100)])
		elif int(m.get("sinks", 0)) > 0:
			odds.append("%s: sinks %d transport(s)" % [data.sea_name(int(z)), int(m.sinks)])
	if not odds.is_empty():
		var l := Label.new()
		l.text = "\n".join(odds)
		l.add_theme_font_size_override("font_size", 13)
		prompt_box.add_child(l)
	if sel_load >= 0:
		var total := 0
		for sh in sel:
			for lf in sh.get("load", []):
				if int(lf.from) == sel_load:
					total += int(lf.max)
		var h := Label.new()
		h.text = "Load garrison units from %s (infantry first):" % data.territory_name(sel_load)
		h.autowrap_mode = TextServer.AUTOWRAP_WORD
		prompt_box.add_child(h)
		_count_row(1, maxi(1, total), maxi(1, total), "Load", func(n): queue_load(sel_load, n))
	elif sel_land >= 0:
		var h := Label.new()
		var u: Dictionary = _unload_targets().get(sel_land, {})
		var landing = u.get("landing")
		if landing != null:
			h.text = "Land on %s: %d vs %d, %d%% to conquer." % [data.territory_name(sel_land),
				int(landing.attackers), int(landing.defenders), roundi(float(landing.p_win) * 100)]
			if landing.get("attacker_kinds") != null:
				h.text += "\nYours %s (with armies that join) vs theirs %s. The landing party can't retreat." % [
					kinds_text(landing.attacker_kinds), kinds_text(landing.defender_kinds)]
			else:
				h.text += " Expect %.1f to survive." % float(landing.expected_left)
		else:
			h.text = "Unload onto %s." % data.territory_name(sel_land)
		h.autowrap_mode = TextServer.AUTOWRAP_WORD
		prompt_box.add_child(h)
		var b := Button.new()
		b.name = "Confirm"
		b.text = ("Land" if landing != null else "Unload") + " (Enter)"
		b.pressed.connect(func(): queue_unload(sel_land))
		prompt_box.add_child(b)
	var row := HBoxContainer.new()
	prompt_box.add_child(row)
	row.add_child(_button("Deselect ships (Esc)", func():
		sel_zone = -1
		sel_group = -1
		sel_ships = []
		sel_land = -1
		sel_load = -1
		_rebuild_prompt()))


## "⚓2 ⛵3 (+6) · Ney aboard" for a group entry.
func _group_text(g: Dictionary) -> String:
	var t := group_label(g)
	var ms := PackedStringArray()
	for m in g.get("marshals", []):
		ms.append(marshal_name(int(m)))
	if not ms.is_empty():
		t += " · " + ", ".join(ms) + " aboard"
	return t


## Join every group in sea z into the selected one (one free action each, queued).
func _merge_all(z: int) -> void:
	var g := _sel_group_info()
	if g.is_empty():
		return
	var acts := []
	for og in _zone_groups(z):
		if int(og.group) != sel_group:
			acts.append({"kind": "join_group", "ship": int(og.ships[0]), "into": int(g.ships[0])})
	queue_actions(acts)


## Select own ships in a sea (or the build sea in reinforce); with a group selected, a ringed
## sea sails it; with an army selected, a ringed sea embarks it. Also called by tests.
func click_sea(z: int) -> void:
	if not can_act() or z < 0:
		return
	var phase := str(prompt.phase)
	if phase == "reinforce":
		if not _build_zone(z).is_empty():
			sel_zone = z
			_rebuild_prompt()
		return
	if phase != "attack":
		return
	if sel_army >= 0:
		var ship := _embark_ship(sel_army, z)
		if ship >= 0:
			act({"kind": "embark", "marshal": sel_army, "ship": ship})
			return
	if sel_zone >= 0 and z != sel_zone:
		var g := _sel_group_info()
		if (g.get("moves", []) as Array).any(func(m): return int(m.to) == z):
			var gid := sel_group
			if act({"kind": "move_group", "ship": int(g.ships[0]), "to": z}) == "":
				sel_zone = z
				sel_group = gid
				sel_ships = Array(g.ships)
			return
		# No group move: every selected ship that can sail there, one move_ship each.
		var acts := []
		for sh in _selected():
			if (sh.get("moves", []) as Array).any(func(m): return int(m.to) == z):
				acts.append({"kind": "move_ship", "ship": int(sh.ship), "to": z})
		if not acts.is_empty():
			queue_actions(acts)
			sel_zone = z
			return
	var ships := _group_ships(z)
	if ships.is_empty():
		return
	sel_zone = z
	sel_army = -1
	var groups := _zone_groups(z)
	var pick := int(ships[0].get("group", ships[0].ship))
	# Prefer a group that can still do something.
	for g in groups:
		if not (g.get("moves", []) as Array).is_empty() or not (g.get("unload", []) as Array).is_empty():
			pick = int(g.group)
			break
	_select_group(pick)
	sel_from = -1
	sel_to = -1
	sel_via = -1
	sel_land = -1
	sel_load = -1
	_rebuild_prompt()


## A ship of a group in sea z that army `marshal` may embark on, or -1.
func _embark_ship(marshal: int, z: int) -> int:
	for ship in _march(marshal).get("embark", []):
		for sh in prompt.get("ships", []):
			if int(sh.ship) == int(ship) and int(sh.zone) == z:
				return int(ship)
	return -1


## With a group selected, a territory click loads or unloads; returns true if it was naval.
func _group_click(t: int) -> bool:
	if sel_zone < 0:
		return false
	if _unload_targets().has(t):
		sel_land = t
		sel_load = -1
		_rebuild_prompt()
		return true
	var why := SI.treaty_refusal(_hd, state, int(prompt.seat), t, names)
	if why != "" and data.territory_seas(t).has(sel_zone):
		error_label.text = why
		return true
	for sh in _selected():
		if (sh.get("load", []) as Array).any(func(l): return int(l.from) == t):
			sel_load = t
			sel_land = -1
			_rebuild_prompt()
			return true
	return false


## Load n units from t onto the selected transports, filling them in order.
func queue_load(t: int, n: int) -> void:
	var acts := []
	var left := n
	for sh in _selected():
		for lf in sh.get("load", []):
			if int(lf.from) == t and left > 0:
				var k := mini(left, int(lf.max))
				acts.append({"kind": "load", "ship": int(sh.ship), "from": t, "count": k})
				left -= k
	queue_actions(acts)


## Unload (or land) the group on t: one `unload_group` when offered, else per ship.
func queue_unload(t: int) -> void:
	var g := _sel_group_info()
	if (g.get("unload", []) as Array).any(func(u): return int(u.to) == t):
		act({"kind": "unload_group", "ship": int(g.ships[0]), "to": t})
		return
	var acts := []
	for sh in _selected():
		if (sh.get("unload", []) as Array).any(func(u): return int(u.to) == t):
			acts.append({"kind": "unload", "ship": int(sh.ship), "to": t})
	queue_actions(acts)


## Submit the first action now and the rest one prompt at a time.
func queue_actions(acts: Array) -> void:
	if acts.is_empty():
		return
	var first: Dictionary = acts[0]
	var rest := acts.slice(1)
	if act(first) == "":
		pending = rest


# ------------------------------------------------------------------------- Napoleonic (M6)


## Diplomacy: the legal `march_through` actions of army `id` (from the prompt, so a rules
## change to marching through access land shows up here without client changes).
func _through(id: int) -> Array:
	var out := []
	if prompt == null or prompt.get("diplomacy") == null:
		return out
	for a in prompt.diplomacy.get("marches_through", []):
		if int(a.marshal) == id:
			out.append(a)
	return out


## Territories of the powers that granted the prompted seat military access.
func _access_land() -> Dictionary:
	var out := {}
	if prompt == null or prompt.get("diplomacy") == null:
		return out
	var acc: Array = prompt.diplomacy.get("access", [])
	if acc.is_empty():
		return out
	var own: PackedInt32Array = state.get("owner", PackedInt32Array())
	for t in own.size():
		if acc.has(own[t]):
			out[t] = true
	return out


## Standing access: the stay option for army `id` marching to `t` (diplomacy.stays), or {}.
func _stay(id: int, t: int) -> Dictionary:
	if prompt == null or prompt.get("diplomacy") == null:
		return {}
	for st in prompt.diplomacy.get("stays", []):
		if int(st.marshal) == id and int(st.to) == t:
			return st
	return {}


## "Bavaria as a guest of Austria (at the forage limit: +1 unrest a turn)".
func stay_text(id: int, t: int) -> String:
	var st := _stay(id, t)
	var own: PackedInt32Array = state.get("owner", PackedInt32Array())
	var host := int(st.get("host", own[t] if t < own.size() else -1))
	var txt := "%s as a guest of %s" % [data.territory_name(t), nation_name(host)]
	if st.is_empty():
		return txt
	if bool(st.get("threatened", false)):
		return txt + " (an enemy is near: no cost)"
	if bool(st.get("over_limit", false)):
		return txt + " (over the forage limit: +%d unrest a turn, %s less friendly)" % [int(st.guest_unrest), nation_name(host)]
	if bool(st.get("at_limit", false)):
		return txt + " (at the forage limit: +%d unrest a turn)" % int(st.guest_unrest)
	return txt


func _march(id: int) -> Dictionary:
	if prompt == null:
		return {}
	for m in prompt.get("marches", []):
		if int(m.marshal) == id:
			return m
	return {}


static func kinds_text(k) -> String:
	if k == null:
		return ""
	return "%di %dc %da" % [int(k[0]), int(k[1]), int(k[2])]


## Attack phase: a click on an own territory with armies selects one (several: a list); with
## an army selected, a click on a target marches (friendly) or asks to confirm (attack).
func _army_click(t: int) -> bool:
	if sel_army >= 0:
		var m := _march(sel_army)
		for tt in m.get("to", []):
			if int(tt.to) == t:
				sel_via = -1
				if tt.attack:
					sel_to = t
					_rebuild_prompt()
				else:
					act({"kind": "march_army", "marshal": sel_army, "to": t})
				return true
		# Through an access partner's land (two marches; the army doesn't stop there).
		for a in _through(sel_army):
			if int(a.to) == t:
				var own: PackedInt32Array = state.get("owner", PackedInt32Array())
				if t < own.size() and (own[t] == int(prompt.seat) or _access_land().has(t)):
					act({"kind": "march_through", "marshal": sel_army, "via": int(a.via), "to": t})
				else:
					sel_to = t
					sel_via = int(a.via)
					_rebuild_prompt()
				return true
	var here := []
	for m in prompt.get("marches", []):
		if int(m.from) == t:
			here.append(m)
	if here.is_empty():
		return false
	sel_zone = -1
	sel_from = -1
	sel_to = -1
	sel_via = -1
	if here.size() == 1 and _attack_from(t).is_empty():
		sel_army = int(here[0].marshal)
	else:
		# Several choices: show them as buttons.
		sel_army = -1
		_rebuild_prompt()
		prompt_hint.text = "%s: which force?" % data.territory_name(t)
		for m in here:
			var b := Button.new()
			b.text = "Army: %s (%d · %s)" % [marshal_name(int(m.marshal)), int(m.units), kinds_text(m.kinds)]
			var id := int(m.marshal)
			b.pressed.connect(func():
				sel_army = id
				_rebuild_prompt())
			prompt_box.add_child(b)
		var a := _attack_from(t)
		if not a.is_empty():
			var g := Button.new()
			g.text = "Garrison attack (%d units)" % int(a.get("units", 0))
			g.pressed.connect(func():
				sel_army = -1
				sel_from = t
				_rebuild_prompt())
			prompt_box.add_child(g)
		return true
	_rebuild_prompt()
	return true


func _prompt_army(p: Dictionary) -> void:
	var m := _march(sel_army)
	if m.is_empty():
		sel_army = -1
		_prompt_attack(p)
		return
	var sheet := Label.new()
	sheet.text = "%s at %s: %d units (%s)\nMarches left %d · movement %d · supply %d · wins %d" % [marshal_name(sel_army),
		data.territory_name(int(m.from)), int(m.units), kinds_text(m.kinds), int(m.moves_left), int(m.movement), int(m.supply), int(m.wins)]
	sheet.text += level_text(m)
	sheet.autowrap_mode = TextServer.AUTOWRAP_WORD
	prompt_box.add_child(sheet)
	prompt_box.add_child(UnitIcons.row(m.kinds, 20.0, 14))
	if sel_to < 0:
		prompt_hint.text = "Click a green territory to march, a red one to attack%s. Esc deselects." % (
			", a blue one to stay as a guest" if (m.to as Array).any(func(x): return x.get("stay", false)) else "")
		var lines := PackedStringArray()
		for t in m.to:
			if t.attack:
				var wl := int(t.odds.get("walls", 0))
				lines.append("⚔ %s: %d%% (%d vs %d%s)" % [data.territory_name(int(t.to)), roundi(float(t.odds.p_win) * 100),
					_sum(t.odds.attackers), _sum(t.odds.defenders), ", incl. %d walls" % wl if wl > 0 else ""])
			elif t.get("stay", false):
				lines.append("⌂ %s" % stay_text(sel_army, int(t.to)))
			else:
				lines.append("→ %s%s" % [data.territory_name(int(t.to)), " (−%d attrition)" % int(t.attrition) if int(t.get("attrition", 0)) > 0 else ""])
		for a in _through(sel_army):
			lines.append("⇢ %s through %s (access, 2 marches)" % [data.territory_name(int(a.to)), data.territory_name(int(a.via))])
		var l := Label.new()
		l.text = "\n".join(lines)
		l.add_theme_font_size_override("font_size", 13)
		prompt_box.add_child(l)
		_embark_buttons(m)
	elif sel_via >= 0:
		prompt_hint.text = "March %s through %s (military access) and attack %s. It uses two marches and doesn't stop on the way." % [
			marshal_name(sel_army), data.territory_name(sel_via), data.territory_name(sel_to)]
		var row := HBoxContainer.new()
		prompt_box.add_child(row)
		var b := Button.new()
		b.name = "Confirm"
		b.text = "March through to battle (Enter)"
		var via := sel_via
		var to := sel_to
		b.pressed.connect(func(): act({"kind": "march_through", "marshal": sel_army, "via": via, "to": to}))
		row.add_child(b)
		row.add_child(_cancel_button())
	else:
		var target := {}
		for t in m.to:
			if int(t.to) == sel_to:
				target = t
		var o: Dictionary = target.get("odds", {})
		prompt_hint.text = "Attack %s with %s: %d%% to win if every army in reach joins.\nYours %s vs theirs %s." % [
			data.territory_name(sel_to), marshal_name(sel_army), roundi(float(o.get("p_win", 0.0)) * 100),
			kinds_text(o.get("attackers")), kinds_text(o.get("defenders"))]
		if int(o.get("walls", 0)) > 0:
			prompt_hint.text += "\nTheirs include %d walls (%s): extra defending infantry that take your first hits." % [
				int(o.walls), str(SI.fortress(_hd, sel_to).get("name", "a fortress"))]
		var row := HBoxContainer.new()
		prompt_box.add_child(row)
		var b := Button.new()
		b.name = "Confirm"
		b.text = "March to battle (Enter)"
		b.pressed.connect(func(): act({"kind": "march_army", "marshal": sel_army, "to": sel_to}))
		row.add_child(b)
		row.add_child(_cancel_button())
	prompt_box.add_child(_button("Deselect army (Esc)", func():
		sel_army = -1
		sel_to = -1
		sel_via = -1
		_rebuild_prompt()))


## Rules round 3: the army sheet's level line: a level won this turn (usable from the next
## turn, `marshals.level_after_turn`), and the victories still needed for the next level.
static func level_text(m: Dictionary) -> String:
	var parts := PackedStringArray()
	var earned := int(m.get("earned", 0))
	if earned > 0:
		parts.append("%s won this turn: choose %s at the start of your next turn" % ["a level" if earned == 1 else "%d levels" % earned, "it" if earned == 1 else "them"])
	if m.get("wins_to_level") != null:
		var n := int(m.wins_to_level)
		parts.append("%d more %s to the next level" % [n, "victory" if n == 1 else "victories"])
	return ("\n" + " · ".join(parts)) if not parts.is_empty() else ""


## Phase 4: board the ships of a group in a sea this army's territory touches (or click the
## green-ringed sea). Uses the army's march; it lands later with the group's unload.
func _embark_buttons(m: Dictionary) -> void:
	var id := int(m.marshal)
	for ship in m.get("embark", []):
		var z := -1
		var g := {}
		for sh in prompt.get("ships", []):
			if int(sh.ship) == int(ship):
				z = int(sh.zone)
		for gg in prompt.get("groups", []):
			if (gg.ships as Array).has(int(ship)):
				g = gg
		var empty := 0
		for sh in prompt.get("ships", []):
			if (g.get("ships", []) as Array).has(int(sh.ship)) and str(sh.kind) == "transport" and int(sh.cargo) == 0:
				empty += 1
		var cap := 3
		for sh in prompt.get("ships", []):
			if str(sh.kind) == "transport":
				cap = int(sh.capacity)
				break
		var sid := int(ship)
		var b := _button("⛵ Embark in %s (%s · room for %d)" % [data.sea_name(z), group_label(g), empty * cap],
			func(): act({"kind": "embark", "marshal": id, "ship": sid}),
			"The army boards the group's empty transports (its best units, up to their room); this uses its march. Land later by selecting the ships and clicking a coast.")
		prompt_box.add_child(b)


static func _sum(k) -> int:
	return int(k[0]) + int(k[1]) + int(k[2]) if k != null else 0


## Follow army battles and landings through the lines (every seat's: the human's own battles
## fill the modal from the prompt, others play back in it): sides, rounds fought, armies that
## joined, the outcome. Returns true when the line belongs to a battle.
func _track_battle(l: Dictionary) -> bool:
	var a: Dictionary = l.get("action", {})
	var ak := str(a.get("kind", ""))
	var player := int(l.player)
	var evs: Array = l.get("events", [])
	var owner: PackedInt32Array = state.get("owner", PackedInt32Array())
	var started := false
	if ak == "march_army":
		var fought := false
		for e in evs:
			fought = fought or str(e.kind) in ["battle", "army_battle"]
		var to := int(a.get("to", -1))
		var from := -1
		var units := 0
		for m in state.get("marshals", []):
			if int(m.id) == int(a.get("marshal", -1)):
				if m.get("territory") != null:
					from = int(m.territory)
				units = int(m.get("units", 0))
		# A march into an enemy territory declares a battle (it may wait for joins).
		if fought or (to >= 0 and to < owner.size() and owner[to] != player):
			var lead := int(a.get("marshal", -1))
			battle_track = _new_track(to, from, player, owner[to] if to >= 0 and to < owner.size() else -1)
			battle_track.lead = lead
			battle_track.att_rows = [[marshal_name(lead), units, "(%s)" % data.territory_name(from) if from >= 0 else ""]]
			battle_track.att_left = units
			started = true
		else:
			return false
	# Garrison battles: a garrison attack opens a battle like a march (it may wait for joins).
	if ak in ["attack", "blitz"] and garrison_battles():
		var to := int(a.get("to", -1))
		var from := int(a.get("from", -1))
		var units := maxi(0, int(state.armies[from]) - 1) if from >= 0 and from < (state.armies as PackedInt32Array).size() else 0
		for m in state.get("marshals", []):
			if m.get("territory") != null and int(m.territory) == from:
				units -= int(m.get("units", 0))
		battle_track = _new_track(to, from, player, owner[to] if to >= 0 and to < owner.size() else -1)
		battle_track.att_rows = [["Garrison", maxi(0, units), "(%s)" % data.territory_name(from) if from >= 0 else ""]]
		battle_track.att_left = maxi(0, units)
		started = true
	for e in evs:
		if str(e.kind) == "landing_started":
			var to := int(e.to)
			battle_track = _new_track(to, to, player, int(e.get("previous_owner", owner[to] if to < owner.size() else -1)))
			battle_track.landing = true
			battle_track.zone = int(e.get("zone", -1))
			var ms := PackedStringArray()
			for m in e.get("marshals", []):
				ms.append(marshal_name(int(m)))
			battle_track.att_rows = [["Landing party" + (" (%s)" % ", ".join(ms) if not ms.is_empty() else ""), int(e.count), ""]]
			battle_track.att_left = int(e.count)
			started = true
	if battle_track.is_empty() or battle_track.get("ended", false):
		return false
	if not started and not ak in ["join_battle", "continue_battle", "retreat_battle"]:
		return false
	var bt := battle_track
	for e in evs:
		match str(e.kind):
			"battle":
				if int(e.get("to", -1)) == int(bt.to):
					var bu0 = e.get("by_unit")
					(bt.rounds as Array).append([int(e.attacker_losses), int(e.defender_losses)]
						+ ([bu0.attacker, bu0.defender] if bu0 != null else []))
					# The round's dice: the engine's phases, or dice consistent with the losses.
					var ph: Array = e.get("phases", [])
					if ph.is_empty():
						var bu = e.get("by_unit")
						ph = DiceTray.synth_round(int(bt.att_left), int(bt.def_left),
							bu.attacker if bu != null else int(e.attacker_losses), bu.defender if bu != null else int(e.defender_losses))
					(bt.dice as Array).append(ph)
					bt.att_left = maxi(0, int(bt.att_left) - int(e.attacker_losses))
					bt.def_left = maxi(0, int(bt.def_left) - int(e.defender_losses))
			"army_joined":
				var j := {"marshal": int(e.marshal), "from": int(e.get("from", -1)), "count": int(e.count)}
				if int(e.get("player", -1)) == int(bt.attacker):
					(bt.joined as Array).append(j)
					bt.att_left = int(bt.att_left) + int(e.count)
				else:
					(bt.def_joined as Array).append(j)
					bt.def_left = int(bt.def_left) + int(e.count)
			"conquered":
				if int(e.get("to", -1)) == int(bt.to):
					bt.outcome = "won"
			"retreat":
				if bool(e.get("attacker", false)):
					bt.outcome = "retreated"
			"landing_ended":
				if bool(e.get("conquered", false)):
					bt.outcome = "won"
				bt.ended = true
			"marshal_victory":
				if not bool(e.get("no_level", false)):
					if not bt.has("levels"):
						bt["levels"] = []
					(bt.levels as Array).append(int(e.marshal))
			"army_battle":
				if e.get("attacker_won") != null and bool(e.attacker_won):
					bt.outcome = "won"
				bt.ended = true
	if bt.ended and str(bt.outcome) == "":
		bt.outcome = "lost"
	return true


## A battle being followed: the target, both seats, the defenders as the board shows them.
func _new_track(to: int, from: int, attacker: int, defender: int) -> Dictionary:
	var rows := []
	var garrison := int(state.armies[to]) if to >= 0 and to < (state.armies as PackedInt32Array).size() else 0
	var total := garrison
	for m in state.get("marshals", []):
		if m.get("territory") != null and int(m.territory) == to and int(m.get("owner", -1)) == defender:
			rows.append([marshal_name(int(m.id)), int(m.get("units", 0)), ""])
			garrison -= int(m.get("units", 0))
	if garrison > 0 or rows.is_empty():
		rows.append(["Garrison", maxi(0, garrison), ""])
	# Fortress walls: extra defenders that take the first hits; battle events report only real
	# losses, so they stay out of the total.
	var w := SI.walls(_hd, to, defender)
	if w > 0:
		rows.append([_walls_label(to), w, "first hits"])
	return {"to": to, "from": from, "lead": -1, "attacker": attacker, "defender": defender, "rounds": [], "joined": [],
		"def_joined": [], "open": true, "outcome": "", "ended": false, "landing": false, "zone": -1, "att_rows": [],
		"def_rows": rows, "att_left": 0, "def_left": total, "dice": [], "key": "%d:%d:%d" % [shown, to, attacker]}


## "🏰 Walls (Magdeburg)" for a fortress territory's walls row.
func _walls_label(t: int) -> String:
	var f := SI.fortress(_hd, t)
	return "Walls (%s)" % f.name if not f.is_empty() else "Walls"


## The battle modal's content from the prompt's battle (`b`, the human's) or the track.
func _battle_info(b) -> Dictionary:
	var bt := battle_track
	var to := int(b.to) if b != null else int(bt.get("to", -1))
	var att := int(bt.get("attacker", prompt.seat if prompt != null else -1)) if b == null else int(prompt.seat)
	var def := int(b.defender) if b != null else int(bt.get("defender", -1))
	var landing := (b != null and b.get("landing") != null) or bool(bt.get("landing", false))
	var zone := int(b.landing.zone) if b != null and b.get("landing") != null else int(bt.get("zone", -1))
	var an := names[att] if att >= 0 and att < names.size() else "?"
	var dn := names[def] if def >= 0 and def < names.size() else "?"
	var info := {"key": str(bt.get("key", "")) if not bt.is_empty() else "%d" % to}
	info.title = ("Landing at %s" if landing else "Battle for %s") % data.territory_name(to)
	var rounds: Array = bt.get("rounds", [])
	info.sub = "%s attacks %s%s%s" % [an, dn, " from the %s" % data.sea_name(zone) if landing and zone >= 0 else "",
		"  ·  after round %d" % rounds.size() if not rounds.is_empty() else ""]
	info.odds = roundi(float(b.p_win) * 100) if b != null else -1
	var att_rows := []
	var def_rows := []
	var at := 0
	var dt := 0
	var ak = null  # [inf, cav, art] (shown with icons)
	var dk = null
	var walls_now := 0
	if b != null:
		if b.get("landing") != null:
			var ms := PackedStringArray()
			for m in b.landing.marshals:
				ms.append(marshal_name(int(m)))
			att_rows.append(["Landing party" + (" (%s)" % ", ".join(ms) if not ms.is_empty() else ""), int(b.landing.units), ""])
		# Garrison battles: the attacking garrison fights from its province.
		if b.get("garrison") != null:
			att_rows.append(["Garrison", _sum(b.garrison), "(%s)" % data.territory_name(int(b.from))])
		for x in b.attackers:
			var joined := _joined_from(int(x.marshal))
			att_rows.append([marshal_name(int(x.marshal)), int(x.units),
				"(joined from %s)" % data.territory_name(joined) if joined >= 0 else "(%s)" % data.territory_name(int(x.territory))])
		var dsum := 0
		for x in b.defenders:
			def_rows.append([marshal_name(int(x.marshal)), int(x.units), ""])
			dsum += int(x.units)
		at = _sum(b.attacker_kinds)
		var w := int(b.get("walls", 0))
		dt = _sum(b.defender_kinds) - w
		if dt - dsum > 0 or def_rows.is_empty():
			def_rows.append(["Garrison", maxi(0, dt - dsum), ""])
		if w > 0:
			def_rows.append([_walls_label(to), w, "first hits"])
		ak = b.attacker_kinds
		walls_now = w
		var dkk: Array = (b.defender_kinds as Array).duplicate()
		dkk[0] = maxi(0, int(dkk[0]) - w)
		dk = dkk
	else:
		att_rows = (bt.get("att_rows", []) as Array).duplicate()
		for j in bt.get("joined", []):
			att_rows.append([marshal_name(int(j.marshal)), int(j.count), "(joined from %s)" % data.territory_name(int(j.from)) if int(j.from) >= 0 else ""])
		def_rows = (bt.get("def_rows", []) as Array).duplicate()
		for j in bt.get("def_joined", []):
			def_rows.append([marshal_name(int(j.marshal)), int(j.count), "(joined from %s)" % data.territory_name(int(j.from)) if int(j.from) >= 0 else ""])
		at = int(bt.get("att_left", 0))
		dt = int(bt.get("def_left", 0))
	var you_att := is_human(att) and not watching
	var you_def := is_human(def) and not watching
	info.sides = [{"head": ("Your armies" if you_att else an), "rows": att_rows, "total": at, "kinds": ak},
		{"head": ("Your defenders" if you_def else dn + " (defending)"), "rows": def_rows, "total": dt, "kinds": dk, "walls": walls_now}]
	info.rounds = rounds
	var dl: Array = bt.get("dice", [])
	if not dl.is_empty() and dl.size() == rounds.size():
		info.dice = dl[dl.size() - 1]
		if not (info.dice as Array).is_empty() and bool(info.dice[0].get("synthetic", false)):
			info.dice_note = "(dice drawn from the losses)"
	if you_att:
		info.heads = ["You lost", "You killed"]
		info.loss_colours = [BattleView.RED, BattleView.GREEN]
	elif you_def:
		info.heads = ["You killed", "You lost"]
		info.loss_colours = [BattleView.GREEN, BattleView.RED]
	else:
		info.heads = ["%s lost" % an, "%s lost" % dn]
		info.loss_colours = [BattleView.NEUTRAL, BattleView.NEUTRAL]
	return info


## Battle and join phases (the human attacking): both sides, the odds, the rounds, the choices.
func _prompt_battle(p: Dictionary) -> void:
	var b = p.get("battle")
	if b == null:
		prompt_hint.text = "Waiting for the battle."
		return
	var join := str(p.phase) == "join"
	prompt_hint.text = "Battle for %s: choose in the battle window." % data.territory_name(int(b.to))
	if battle_track.is_empty() or int(battle_track.get("to", -1)) != int(b.to) or battle_track.get("ended", false):
		battle_track = _new_track(int(b.to), int(b.from), int(p.seat), int(b.defender))
	battle_track.open = true
	battle_layer.remove_meta("result")
	battle_layer.remove_meta("watch")
	_battle_extra(false)
	var info := _battle_info(b)
	if join:
		info.note = "Armies in reach may march to the guns: their units fight from where they stand, and they can't move again this turn."
		if b.get("landing") != null:
			info.note = "The landing party can't retreat: once the fight starts it goes on to the end. Armies in reach may join from the land."
	elif b.get("landing") != null:
		info.note = "A landing is fought to the end."
	else:
		info.note = "Press on for another round, or retreat (the defender gets a free round of hits and pursuit)."
	battle_view.pace = _battle_pace()
	battle_view.show_battle(info)
	if join:
		for j in b.get("join", []):
			var id := int(j.marshal)
			var jb := _button("Join with %s (+%d from %s)" % [marshal_name(id), int(j.units), data.territory_name(int(j.territory))],
				func(): act({"kind": "join_battle", "marshal": id}))
			battle_box.add_child(jb)
		var go := _button("Fight (Enter)", func(): act({"kind": "continue_battle"}))
		go.name = "Confirm"
		battle_box.add_child(go)
	else:
		var on := _button("Press on (Enter)", func(): act({"kind": "continue_battle"}))
		on.name = "Confirm"
		battle_box.add_child(on)
		if b.get("can_retreat", false):
			battle_box.add_child(_button("Retreat", func(): act({"kind": "retreat_battle"}),
				"Pull back home; the defender gets a free round of hits and pursuit"))
	battle_layer.visible = true


## Seconds per animated round, from the playback speed (0 at Instant).
func _battle_pace() -> float:
	return float(SPEEDS[speed][1]) * 0.9


## The joining territory of an army that marched to the guns in this battle, or -1.
func _joined_from(marshal: int) -> int:
	for j in battle_track.get("joined", []):
		if int(j.marshal) == marshal:
			return int(j.from)
	return -1


static func kinds_long(k) -> String:
	if k == null:
		return ""
	var parts := PackedStringArray()
	for i in 3:
		if int(k[i]) > 0:
			parts.append("%d %s" % [int(k[i]), ["inf", "cav", "art"][i]])
	return "(" + ", ".join(parts) + ")" if not parts.is_empty() else ""


static func odds_colour(pct: int) -> String:
	return BattleView.odds_colour(pct)


## The result headline for the battle followed: from the human's side when they fought in it.
func _result_head() -> Array:
	var bt := battle_track
	var to := int(bt.get("to", -1))
	var name := data.territory_name(to) if to >= 0 else "?"
	var outcome := str(bt.get("outcome", ""))
	var att := int(bt.get("attacker", -1))
	var def := int(bt.get("defender", -1))
	if outcome == "" and to >= 0 and to < (state.owner as PackedInt32Array).size() and int(state.owner[to]) == att:
		outcome = "won"
	var an := names[att] if att >= 0 and att < names.size() else "?"
	var dn := names[def] if def >= 0 and def < names.size() else "?"
	if is_human(def) and not is_human(att) and not watching:
		match outcome:
			"won":
				return ["%s lost to %s" % [name, an], BattleView.RED]
			"retreated":
				return ["%s held: %s retreats" % [name, an], BattleView.GREEN]
			_:
				return ["%s held" % name, BattleView.GREEN]
	if is_human(att) and not watching:
		match outcome:
			"won":
				return ["Victory: %s taken" % name, BattleView.GREEN]
			"retreated":
				return ["Retreat from %s" % name, BattleView.NEUTRAL]
			_:
				return ["Repulsed at %s" % name, BattleView.RED]
	match outcome:
		"won":
			return ["%s takes %s" % [an, name], BattleView.NEUTRAL]
		"retreated":
			return ["%s retreats from %s" % [an, name], BattleView.NEUTRAL]
		_:
			return ["%s holds %s" % [dn, name], BattleView.NEUTRAL]


## The battle ended: say how, with the totals, until closed (the human's battles).
func _show_battle_result() -> void:
	battle_track.open = false
	var info := _battle_info(null)
	var head := _result_head()
	info.title = head[0]
	info.title_colour = head[1]
	var joined: Array = battle_track.get("joined", [])
	var js := PackedStringArray()
	for j in joined:
		js.append("%s from %s (+%d)" % [marshal_name(int(j.marshal)), data.territory_name(int(j.from)), int(j.count)])
	info.note = ("Marched to the guns: " + ", ".join(js)) if not js.is_empty() else ("No rounds were fought." if (info.rounds as Array).is_empty() else "")
	for id in battle_track.get("levels", []):
		if is_human(_marshal_owner(int(id))):
			info.note += ("\n" if info.note != "" else "") + ("%s earns a level: choose it at the start of your next turn." if level_after_turn() else "%s earns a level.") % marshal_name(int(id))
	battle_view.pace = _battle_pace()
	battle_view.show_battle(info)
	battle_layer.set_meta("result", true)
	battle_layer.remove_meta("watch")
	levelup_layer.visible = false  # it opens once the result is closed
	_battle_extra(false)
	_clear(battle_box)
	_battle_result_buttons()
	battle_layer.visible = true


func _battle_result_buttons() -> void:
	var c := _button("Continue (Enter)", close_battle_result)
	c.name = "Confirm"
	battle_box.add_child(c)


func close_battle_result() -> void:
	battle_layer.remove_meta("result")
	battle_layer.remove_meta("watch")
	battle_layer.visible = false
	battle_view.finish_animations()
	_clear(battle_box)
	if can_act():
		_rebuild_prompt()


## Watch mode: another seat's battle plays back in the modal (auto-advancing with the paced
## playback); its result stays a moment, then the modal closes by itself.
func _watch_battle(k: int) -> void:
	if not show_ai_battles or skipping or speed == SPEEDS.size() - 1 or k <= session.fork_prefix() or cover.visible:
		return
	var bt := battle_track
	var before := battle_view._rounds_shown if battle_view._key == str(bt.get("key", "")) else 0
	var info := _battle_info(null)
	var new_rounds := maxi(0, (info.rounds as Array).size() - before)
	if bt.get("ended", false):
		var head := _result_head()
		info.title = head[0]
		info.title_colour = head[1]
		info.note = ""
	else:
		info.note = "Waiting for armies to join…" if (info.rounds as Array).is_empty() else ""
	battle_view.pace = _battle_pace()
	battle_view.show_battle(info)
	battle_layer.remove_meta("result")
	battle_layer.set_meta("watch", true)
	_clear(battle_box)
	var c := _button("Continue (Enter)", func(): _close_watch(), "Close this battle and play on")
	c.name = "Confirm"
	battle_box.add_child(c)
	_battle_extra(true)
	battle_layer.visible = true
	var base := float(SPEEDS[speed][1])
	var dice_s := battle_view.dice.duration() if battle_view.dice.is_playing() else 0.0
	_watch_hold = maxf(_watch_hold, maxf(base * (1.0 + 1.8 * new_rounds), dice_s + base) + (base * 4.0 if bt.get("ended", false) else 0.0))
	_watch_close = bool(bt.get("ended", false))


func _close_watch() -> void:
	_watch_hold = 0.0
	_watch_close = false
	if battle_layer.has_meta("watch"):
		battle_layer.remove_meta("watch")
		battle_layer.visible = false
		battle_view.finish_animations()
		_clear(battle_box)
		_ui_prompt_id = -2


## Watch-mode controls under the buttons: skip the AI's battles, or stop showing them.
func _battle_extra(on: bool) -> void:
	battle_view.extra.visible = on
	# Watching after a surrender there is no turn of yours to skip to (playtest 3).
	var sk := battle_view.extra.get_node_or_null("SkipTurn")
	if sk != null:
		sk.visible = not watching
	if not on or battle_view.extra.get_child_count() > 0:
		return
	var skb := _button("Skip to my turn (S)", func():
		skipping = true
		_close_watch(), "Play the rest of the AI moves at once")
	skb.name = "SkipTurn"
	skb.visible = not watching
	battle_view.extra.add_child(skb)
	var cb := CheckBox.new()
	cb.text = "Show AI battles"
	cb.button_pressed = show_ai_battles
	cb.focus_mode = Control.FOCUS_NONE
	cb.toggled.connect(func(v: bool):
		show_ai_battles = v
		if not v:
			_close_watch())
	battle_view.extra.add_child(cb)


## Reinforce with unit types: infantry, cavalry or artillery on the selected territory.
func _prompt_recruit(p: Dictionary) -> void:
	var pool := int(p.pool)
	var factor := 1
	var site := false
	for x in p.raise.sites:
		if int(x.territory) == sel_from:
			factor = int(x.factor)
			site = true
	prompt_hint.text = "%s: %d points. Infantry %d, cavalry %d, artillery %d per unit%s." % [data.territory_name(sel_from), pool,
		factor, int(p.raise.cavalry_cost) * factor, int(p.raise.artillery_cost) * factor, " (away from home)" if factor > 1 else ""]
	var row := HBoxContainer.new()
	prompt_box.add_child(row)
	var l := Label.new()
	l.text = "Count"
	row.add_child(l)
	place_count = SpinBox.new()
	place_count.min_value = 1
	place_count.max_value = maxi(1, pool)
	place_count.value = 1
	row.add_child(place_count)
	var brow := HBoxContainer.new()
	prompt_box.add_child(brow)
	var pl = p.get("place")
	if pl != null and (pl.territories as Array).has(sel_from):
		var cap := int(pl.max) / maxi(1, factor)
		var bi := Button.new()
		bi.text = "Infantry"
		bi.icon = UnitIcons.texture("infantry")
		bi.add_theme_constant_override("icon_max_width", 20)
		bi.name = "Confirm"
		bi.pressed.connect(func(): act({"kind": "place", "territory": sel_from, "count": clampi(int(place_count.value), 1, maxi(1, cap))}))
		brow.add_child(bi)
	if site:
		for spec in [["cavalry", int(p.raise.cavalry_cost)], ["artillery", int(p.raise.artillery_cost)]]:
			var kind: String = spec[0]
			var mx := pool / maxi(1, spec[1] * factor)
			if mx < 1:
				continue
			var b := Button.new()
			var each: int = spec[1] * factor
			# The cap is what the points left pay for (not a unit limit): say so.
			b.text = "%s · %d pts (afford %d)" % [kind.capitalize(), each, mx]
			b.icon = UnitIcons.texture(kind)
			b.add_theme_constant_override("icon_max_width", 20)
			b.tooltip_text = "%s costs %d points per unit here%s. With %d points left you can afford up to %d; the Count box sets how many to raise." % [
				kind.capitalize(), each, " (away from home)" if factor > 1 else "", pool, mx]
			b.pressed.connect(func(): act({"kind": "raise", "territory": sel_from, "unit": kind, "count": clampi(int(place_count.value), 1, mx)}))
			brow.add_child(b)
	brow.add_child(_cancel_button())


## Treasury: keep the rest of the pool for later turns (ends placement).
func _prompt_bank(p: Dictionary) -> void:
	if not offers_kind("bank"):
		return
	var b := _button("Bank the rest (%d) →" % int(p.pool), func(): act({"kind": "bank"}),
		"Stop placing and keep the %d points left in the treasury for later turns (e.g. to save for a reform)" % int(p.pool))
	b.name = "Bank"
	prompt_box.add_child(b)


## Does the prompt's phase-4 action list (`more`) hold an action of this kind?
func offers_kind(kind: String) -> bool:
	if prompt == null:
		return false
	for a in prompt.get("more", []):
		if str(a.get("kind", "")) == kind:
			return true
	return false


## Scenario turns: reform, appease unrest, subsidies.
func _prompt_nation(p: Dictionary) -> void:
	if p.get("reform") != null:
		var b := Button.new()
		b.text = "Reform (%d points)" % int(p.reform.cost)
		b.tooltip_text = "Spend points on the nation's reform (it may fail)"
		b.pressed.connect(func(): act({"kind": "reform"}))
		prompt_box.add_child(b)
	if p.get("appease") != null:
		var row := HBoxContainer.new()
		prompt_box.add_child(row)
		var sp := SpinBox.new()
		sp.min_value = 1
		sp.max_value = int(p.appease.max)
		sp.value = clampi(int(p.appease.needed), 1, int(p.appease.max))
		var b := Button.new()
		b.text = "Appease unrest"
		b.tooltip_text = "%d keeps it below the revolt threshold this turn" % int(p.appease.needed)
		b.pressed.connect(func(): act({"kind": "appease", "amount": int(sp.value)}))
		row.add_child(b)
		row.add_child(sp)
	var subs: Array = p.get("subsidies", [])
	if not subs.is_empty():
		var row := HBoxContainer.new()
		prompt_box.add_child(row)
		var pick := OptionButton.new()
		for x in subs:
			pick.add_item(names[int(x.to)] if int(x.to) < names.size() else str(x.to))
		var sp := SpinBox.new()
		sp.min_value = 1
		sp.max_value = int(subs[0].max)
		pick.item_selected.connect(func(i): sp.max_value = int(subs[i].max))
		var b := Button.new()
		b.text = "Subsidy"
		b.pressed.connect(func(): act({"kind": "subsidy", "to": int(subs[pick.selected].to), "amount": int(sp.value)}))
		row.add_child(b)
		row.add_child(pick)
		row.add_child(sp)


## Diplomacy: an offer to this seat (the acting seat, not the one whose turn it is).
func _prompt_respond(p: Dictionary) -> void:
	var d = p.get("diplomacy")
	var o = d.get("respond") if d != null else null
	if o == null:
		prompt_hint.text = "An offer is waiting for an answer."
		return
	prompt_hint.text = offer_text(o) + ("\nAnswer in the window: Accept, Reject or Counter…" if d.get("counter") != null else "\nAnswer in the window: Accept or Reject.")
	_show_respond(p)


const DEAL_NAMES := {"peace": "peace (no attacks)", "access": "military access", "trade": "a trade treaty"}


## "Prussia: France offers you peace (no attacks) for 5 rounds (through round 9) + 3 points";
## a counter: "France: Prussia counters with military access for 3 rounds (…), you pay 2 points".
func offer_text(o: Dictionary) -> String:
	var to := nation_name(int(o.to))
	var from := nation_name(int(o.from))
	var terms := "%s for %d rounds (through round %d)" % [DEAL_NAMES.get(str(o.deal), str(o.deal)), int(o.rounds), int(o.until)]
	if bool(o.get("counter", false)):
		var paying := ", you pay %d points" % int(o.payment) if int(o.get("payment", 0)) > 0 else ""
		return "%s: %s counters your offer with %s%s" % [from, to, terms, paying]
	var pay := " + %d points" % int(o.payment) if int(o.get("payment", 0)) > 0 else ""
	return "%s: %s offers you %s%s" % [to, from, terms, pay]


func _prompt_level_ups(p: Dictionary) -> void:
	for lu in p.get("level_ups", []):
		var row := HBoxContainer.new()
		prompt_box.add_child(row)
		var l := Label.new()
		var id := int(lu.marshal)
		l.text = "%s levels up:" % marshal_name(id)
		row.add_child(l)
		for sk in lu.skills:
			var b := Button.new()
			b.text = "+" + str(sk)
			b.tooltip_text = "movement: one more march per turn; supply: a bigger forage train"
			var skill := str(sk)
			b.pressed.connect(func(): act({"kind": "level_up", "marshal": id, "skill": skill}))
			row.add_child(b)
	_show_levelup_modal(p)


## Playtest 2: a level-up opens a window (so it isn't missed): each marshal's choice with
## what it does. Playtest 3: no "Decide later"; the window stays until every choice is made.
func _show_levelup_modal(p: Dictionary) -> void:
	var lus: Array = p.get("level_ups", [])
	if lus.is_empty() or battle_layer.visible:
		levelup_layer.visible = false
		return
	_clear(levelup_box)
	var title := Label.new()
	title.text = "Promotion!" if lus.size() == 1 else "Promotions!"
	title.add_theme_font_size_override("font_size", 26)
	title.add_theme_color_override("font_color", Color("#f2c46b"))
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	levelup_box.add_child(title)
	for lu in lus:
		var id := int(lu.marshal)
		var m := {}
		for mm in state.get("marshals", []):
			if int(mm.id) == id:
				m = mm
		var head := Label.new()
		head.text = ("%s's victories last turn earned a level, usable from now. Choose a skill:" if level_after_turn() else
			"%s won a battle and gains a level. Choose a skill:") % marshal_name(id)
		head.autowrap_mode = TextServer.AUTOWRAP_WORD
		head.custom_minimum_size = Vector2(460, 0)
		levelup_box.add_child(head)
		var row := HBoxContainer.new()
		row.alignment = BoxContainer.ALIGNMENT_CENTER
		row.add_theme_constant_override("separation", 12)
		levelup_box.add_child(row)
		for sk in lu.skills:
			var skill := str(sk)
			var text := ""
			if skill == "movement":
				var mv := int(m.get("movement", 1))
				text = "+Movement\n%d → %d marches a turn" % [mv, mv + 1]
			else:
				var sp := int(m.get("supply", 0))
				text = "+Supply\nforage train +%d → +%d" % [4 + 2 * sp, 4 + 2 * (sp + 1)]
			var b := _button(text, func(): act({"kind": "level_up", "marshal": id, "skill": skill}),
				"movement: one more march per turn (reach, joining battles from further away); supply: his army feeds more units where it stands")
			b.custom_minimum_size = Vector2(200, 64)
			b.name = "LevelUp_" + skill
			row.add_child(b)
	var must := Label.new()
	must.text = "The choice is made now."
	must.add_theme_font_size_override("font_size", 13)
	must.add_theme_color_override("font_color", Color(0.75, 0.72, 0.64))
	must.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	levelup_box.add_child(must)
	levelup_layer.visible = true


func _build_levelup_modal() -> void:
	var cl := CanvasLayer.new()
	cl.layer = 4
	add_child(cl)
	var dim := ColorRect.new()
	dim.color = Color(0.03, 0.05, 0.09, 0.5)
	dim.set_anchors_preset(Control.PRESET_FULL_RECT)
	dim.mouse_filter = Control.MOUSE_FILTER_STOP
	dim.visible = false
	cl.add_child(dim)
	levelup_layer = dim
	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	dim.add_child(center)
	var box := PanelContainer.new()
	box.add_theme_stylebox_override("panel", _flat(Color("#16202f"), Color("#d9b45a"), 2, 8))
	center.add_child(box)
	levelup_box = VBoxContainer.new()
	levelup_box.add_theme_constant_override("separation", 10)
	box.add_child(levelup_box)


func _by_type_toggle() -> void:
	var cb := CheckBox.new()
	cb.text = "By type"
	cb.button_pressed = by_type
	cb.focus_mode = Control.FOCUS_NONE
	cb.toggled.connect(func(on: bool):
		by_type = on
		_rebuild_prompt())
	prompt_box.add_child(cb)


## Three spin boxes (infantry, cavalry, artillery) within `avail`, total lo..hi.
func _typed_row(avail, lo: int, hi: int, verb: String, cb: Callable) -> void:
	var row := HBoxContainer.new()
	prompt_box.add_child(row)
	type_spins = []
	var left := hi
	for k in 3:
		var sp := SpinBox.new()
		sp.min_value = 0
		sp.max_value = int(avail[k])
		sp.value = mini(int(avail[k]), left)
		left -= int(sp.value)
		sp.prefix = ["i", "c", "a"][k]
		row.add_child(sp)
		type_spins.append(sp)
	var b := Button.new()
	b.name = "Confirm"
	b.text = verb + " (Enter)"
	b.pressed.connect(func():
		var k := [int(type_spins[0].value), int(type_spins[1].value), int(type_spins[2].value)]
		var n: int = k[0] + k[1] + k[2]
		if n < lo or n > hi:
			error_label.text = "Pick %d to %d units." % [lo, hi]
			return
		cb.call(k))
	row.add_child(b)


func show_rules() -> void:
	if rules_dialog == null:
		rules_dialog = AcceptDialog.new()
		rules_dialog.title = "Rules"
		var rt := RichTextLabel.new()
		rt.custom_minimum_size = Vector2(760, 560)
		rt.bbcode_enabled = true
		rt.selection_enabled = true
		var text := ""
		# Player-facing rules (playtest 2: rules, not the design documents); classic and
		# naval games still show the naval rules.
		var files := ["docs/rules-play.md"] if _is_napoleonic() else ["docs/rules-naval.md"]
		for f in files:
			var t := FileAccess.get_file_as_string(root_dir.path_join(f))
			if t != "":
				text += md_to_bbcode(t) + "\n\n"
		rt.text = text if text != "" else "Rules files not found under " + root_dir
		rules_dialog.add_child(rt)
		add_child(rules_dialog)
	rules_dialog.popup_centered()


## Garrison attacks are army battles (`battles.garrison` with battles and unit types on).
func garrison_battles() -> bool:
	var r = session.header().get("rules") if session != null else null
	if not (r is Dictionary and r.get("battles") is Dictionary and r.get("units") is Dictionary):
		return false
	return _is_napoleonic() and bool(r.battles.get("enabled", false)) and bool(r.battles.get("garrison", false)) and bool(r.units.get("enabled", false))


## `marshals.level_after_turn`: a level won is chosen (and usable) from the owner's next turn.
func level_after_turn() -> bool:
	var r = session.header().get("rules") if session != null else null
	return r is Dictionary and r.get("marshals") is Dictionary and bool(r.marshals.get("level_after_turn", false))


func _is_napoleonic() -> bool:
	var r = session.header().get("rules") if session != null else null
	return r is Dictionary and r.get("marshals") is Dictionary and bool(r.marshals.get("enabled", false))


## Markdown (the rules docs) to RichTextLabel BBCode: headings, bold, italics, inline code,
## bullet and numbered lists, block quotes, tables as monospace, links as their text.
static func md_to_bbcode(md: String) -> String:
	var out := PackedStringArray()
	var in_code := false
	var bold := RegEx.create_from_string("\\*\\*(.+?)\\*\\*")
	var ital := RegEx.create_from_string("(?<![*\\w])[*_]([^*_\\s][^*_]*?)[*_](?![*\\w])")
	var code := RegEx.create_from_string("`([^`]+)`")
	var link := RegEx.create_from_string("\\[([^\\]]+)\\]\\([^)]+\\)")
	var num := RegEx.create_from_string("^(\\s*)(\\d+)\\.\\s+(.*)$")
	for raw in md.split("\n"):
		var line: String = raw
		if line.strip_edges().begins_with("```"):
			in_code = not in_code
			continue
		if in_code:
			out.append("[code]%s[/code]" % _bb_escape(line))
			continue
		# Links become their text, then BBCode's own brackets are escaped.
		var l := _bb_escape(link.sub(line, "$1", true))
		l = code.sub(l, "[code]$1[/code]", true)
		l = bold.sub(l, "[b]$1[/b]", true)
		l = ital.sub(l, "[i]$1[/i]", true)
		var s := l.strip_edges(true, false)
		if s.begins_with("#"):
			var level := 0
			while level < s.length() and s[level] == "#":
				level += 1
			var title := s.substr(level).strip_edges()
			var size: int = {1: 26, 2: 21, 3: 18}.get(level, 16)
			out.append("\n[font_size=%d][b][color=#e8c66a]%s[/color][/b][/font_size]" % [size, title])
		elif s.begins_with("- ") or s.begins_with("* "):
			var indent := (l.length() - s.length()) / 2
			out.append("%s  •  %s" % ["    ".repeat(indent), s.substr(2)])
		elif num.search(l) != null:
			var m := num.search(l)
			out.append("%s  %s.  %s" % ["    ".repeat(m.get_string(1).length() / 2), m.get_string(2), m.get_string(3)])
		elif s.begins_with(">"):
			out.append("[i][color=#c9bfa5]%s[/color][/i]" % s.substr(1).strip_edges())
		elif s.begins_with("|"):
			if s.replace("|", "").replace("-", "").replace(":", "").strip_edges() == "":
				continue
			out.append("[code]%s[/code]" % s)
		else:
			out.append(l)
	return "\n".join(out)


static func _bb_escape(s: String) -> String:
	return s.replace("[", "\u0001").replace("]", "\u0002").replace("\u0001", "[lb]").replace("\u0002", "[rb]")


## A territory was clicked (also called by tests).
func click_territory(t: int, shift := false) -> void:
	if not can_act() or t < 0:
		return
	var phase := str(prompt.phase)
	if phase == "attack" and _group_click(t):
		return
	if phase == "reinforce" and sel_zone >= 0:
		sel_zone = -1
	if phase == "attack" and _army_click(t):
		return
	match phase:
		"reinforce":
			var pl = prompt.get("place")
			if prompt.get("raise") != null and not shift:
				# Unit types: select the territory; the panel offers infantry, cavalry, artillery.
				var site := false
				for x in prompt.raise.sites:
					site = site or int(x.territory) == t
				if site or (pl != null and (pl.territories as Array).has(t)):
					sel_from = t
					_rebuild_prompt()
				return
			if pl == null or not (pl.territories as Array).has(t):
				return
			# Shift-click: one infantry at once.
			act({"kind": "place", "territory": t, "count": 1})
		"attack":
			if sel_from >= 0 and (_attack_from(sel_from).get("to", []) as Array).has(t):
				sel_to = t
			elif not _attack_from(t).is_empty():
				sel_from = t
				sel_to = -1
				sel_via = -1
				sel_zone = -1
			else:
				_explain_idle(t)
				return
			_rebuild_prompt()
		"fortify":
			if sel_from >= 0 and (_fortify_from(sel_from).get("to", []) as Array).has(t):
				sel_to = t
			elif not _fortify_from(t).is_empty():
				sel_from = t
				sel_to = -1
				sel_via = -1
			else:
				return
			_rebuild_prompt()


## A click on an own territory that can't act this phase: say why (playtest: spent armies
## looked selectable).
func _explain_idle(t: int) -> void:
	var why := SI.treaty_refusal(_hd, state, int(prompt.seat), t, names)
	if why != "":
		if _access_land().has(t):
			why += " With military access an army may march through it (two marches, ringed targets beyond it), but not stop there."
		error_label.text = why
		return
	if t < 0 or t >= (state.owner as PackedInt32Array).size() or int(state.owner[t]) != int(prompt.seat):
		return
	var spent := PackedStringArray()
	for m in state.marshals:
		if int(m.get("owner", -1)) == int(prompt.seat) and m.get("territory") != null and int(m.territory) == t:
			spent.append(marshal_name(int(m.id)))
	if not spent.is_empty():
		error_label.text = "%s: no moves left this turn." % ", ".join(spent)
	elif int(state.armies[t]) > 1:
		error_label.text = "%s: this garrison can't attack anything from here this turn." % data.territory_name(t)
	else:
		error_label.text = "%s: one unit must stay to hold it." % data.territory_name(t)


func cancel() -> void:
	if sel_army >= 0:
		if sel_to >= 0:
			sel_to = -1
			sel_via = -1
		else:
			sel_army = -1
	elif sel_land >= 0 or sel_load >= 0:
		sel_land = -1
		sel_load = -1
	elif sel_zone >= 0:
		sel_zone = -1
		sel_group = -1
		sel_ships = []
	elif sel_to >= 0:
		sel_to = -1
		sel_via = -1
	else:
		sel_from = -1
	if can_act():
		_rebuild_prompt()


## End the phase (E or the bottom-right button). With armies that could still march, the first
## press only asks (the button says so); a second press ends it.
func end_phase(force := false) -> void:
	if not can_act() or battle_layer.visible:
		return
	var ce = prompt.get("can_end")
	if ce == null:
		return
	var idle := idle_armies()
	if idle > 0 and not _end_armed and not force:
		_end_armed = true
		end_btn.text = "%d %s can still move: finish anyway? (E)" % [idle, "army" if idle == 1 else "armies"]
		return
	act({"kind": ce})


func confirm() -> void:
	if menu_layer.visible:
		return
	var b: Node = null
	if battle_layer.visible:
		b = battle_box.find_child("Confirm", true, false)
	else:
		b = prompt_box.find_child("Confirm", true, false)
	if b is Button:
		(b as Button).pressed.emit()


## Submit an action; on rejection the error shows and the prompt stays.
func act(action: Dictionary, from_queue := false) -> String:
	if not can_act():
		return "not your move"
	if not from_queue:
		pending.clear()
	var e := session.submit(action, prompt_id)
	if e != "":
		error_label.text = e
		pending.clear()
		return e
	prompt = null
	_ui_prompt_id = -2
	return ""


func _click(screen_pos: Vector2) -> void:
	if data == null or screen_pos.x > get_viewport_rect().size.x - PANEL_W:
		return
	var mp := camera.screen_to_map(screen_pos)
	if data.sea_count() > 0:
		var z := view.sea_at(mp, 20.0 / camera.zoom.x)
		if z >= 0:
			click_sea(z)
			return
	var t := data.territory_at(mp)
	click_territory(t, Input.is_key_pressed(KEY_SHIFT))


func _unhandled_input(event: InputEvent) -> void:
	if not is_instance_valid(camera) or not camera.is_inside_tree() or is_queued_for_deletion():
		return
	if menu_layer.visible:
		if event is InputEventKey and event.pressed and (event as InputEventKey).keycode in [KEY_ESCAPE, KEY_M]:
			close_menu()
			get_viewport().set_input_as_handled()
		return
	if diplo.visible:
		if event is InputEventKey and event.pressed and (event as InputEventKey).keycode in [KEY_ESCAPE, KEY_D]:
			close_diplomacy()
			get_viewport().set_input_as_handled()
		return
	# Drag a counter to move or attack (click-click still works).
	if event is InputEventMouseButton and (event as InputEventMouseButton).button_index == MOUSE_BUTTON_LEFT:
		var mb := event as InputEventMouseButton
		if mb.pressed and data != null and mb.position.x < get_viewport_rect().size.x - PANEL_W and not mb.shift_pressed:
			var mp := camera.screen_to_map(mb.position)
			var on_sea := data.sea_count() > 0 and view.sea_at(mp, 20.0 / camera.zoom.x) >= 0
			if not on_sea and drag_begin(data.territory_at(mp), mb.position):
				get_viewport().set_input_as_handled()
				return
		elif not mb.pressed and _drag_from >= 0:
			drag_end(mb.position)
			get_viewport().set_input_as_handled()
			return
	if event is InputEventMouseMotion and _drag_from >= 0:
		drag_motion((event as InputEventMouseMotion).position)
		_hover((event as InputEventMouseMotion).position)
		get_viewport().set_input_as_handled()
		return
	if camera.handle(event):
		return
	if not (event is InputEventKey and event.pressed):
		return
	match (event as InputEventKey).keycode:
		KEY_E:
			end_phase()
		KEY_ESCAPE:
			if battle_layer.visible:
				pass
			elif sel_army < 0 and sel_from < 0 and sel_zone < 0 and sel_to < 0:
				open_menu()
			else:
				cancel()
		KEY_M:
			open_menu()
		KEY_I:
			set_income(not income_on)
		KEY_ENTER, KEY_KP_ENTER:
			confirm()
		KEY_S:
			skipping = not watching
		KEY_T:
			view.trail.visible_trail = not view.trail.visible_trail
			view.trail.queue_redraw()
		KEY_G:
			set_forage(not forage_on)
		KEY_H:
			show_rules()
		KEY_L:
			set_log_visible(not log_visible)
		KEY_D:
			if not cover.visible and not respond_layer.visible:
				toggle_diplomacy()
		KEY_F:
			camera.fit()
		_:
			return
	get_viewport().set_input_as_handled()


func _hover(screen_pos: Vector2) -> void:
	if data == null or state.is_empty():
		return
	if battle_layer.visible or levelup_layer.visible or menu_layer.visible or diplo.visible or respond_layer.visible:
		tooltip.visible = false
		return
	var mp := camera.screen_to_map(screen_pos)
	var t := data.territory_at(mp)
	view.set_hovered(t)
	var z := view.sea_at(mp, 20.0 / camera.zoom.x) if data.sea_count() > 0 else -1
	if z >= 0 and screen_pos.x < get_viewport_rect().size.x - PANEL_W and not cover.visible:
		var sl := PackedStringArray([data.sea_name(z)])
		sl.append_array(view.ships.zone_lines(z, names))
		tooltip_text.text = "\n".join(sl)
		tooltip.reset_size()
		tooltip.position = screen_pos + Vector2(14, 14)
		tooltip.visible = true
		return
	if t < 0 or screen_pos.x > get_viewport_rect().size.x - PANEL_W or cover.visible:
		tooltip.visible = false
		return
	var lines := counter_lines(mp) if view.badges != null else PackedStringArray()
	if lines.is_empty():
		lines = province_lines(t)
	tooltip_text.text = "\n".join(lines)
	tooltip.reset_size()
	var p := screen_pos + Vector2(14, 14)
	var vs := get_viewport_rect().size
	p.x = minf(p.x, vs.x - PANEL_W - tooltip.size.x - 4)
	p.y = minf(p.y, vs.y - tooltip.size.y - 4)
	tooltip.position = p
	tooltip.visible = true


## Tooltip for the counter under the mouse (playtest 2: apart from the province's): the
## badge's units by type, or one army's marshal, size, types and skills. Empty: no counter.
func counter_lines(mp: Vector2) -> PackedStringArray:
	var lines := PackedStringArray()
	var c := view.badges.counter_at(mp)
	if c.is_empty():
		return lines
	var t := int(c.territory)
	var o: int = state.owner[t]
	var who := names[o] if o < names.size() else "?"
	var mk: Dictionary = view.badges.marshals.get(t, {})
	if int(c.army) < 0:
		var army := "%d units" % state.armies[t]
		var cav: PackedInt32Array = state.cavalry
		if not cav.is_empty():
			army += " (%d inf, %d cav, %d art)" % [state.armies[t] - cav[t] - state.artillery[t], cav[t], state.artillery[t]]
		lines.append("%s · %s" % [who, data.territory_name(t)])
		lines.append(army)
		if not mk.is_empty():
			var in_armies := 0
			for u in mk.units:
				in_armies += int(u)
			lines.append("In armies: %d · garrison: %d" % [in_armies, state.armies[t] - in_armies])
			var gu := 0
			for k in mk.ids.size():
				if k < mk.get("guests", []).size() and mk.guests[k]:
					gu += int(mk.units[k])
			if gu > 0:
				lines.append("Incl. %d in guest armies (standing access)" % gu)
		return lines
	var i := int(c.army)
	var id: int = mk.ids[i]
	for m in state.marshals:
		if int(m.id) != id:
			continue
		var mo := int(m.get("owner", o))
		lines.append("%s · %s's army" % [marshal_name(id), names[mo] if mo >= 0 and mo < names.size() else "?"])
		if mo != o:
			lines.append(guest_line(id, mo, o))
		var u := "%d units" % int(m.get("units", 0))
		if m.get("cavalry") != null:
			u += " (%d inf, %d cav, %d art)" % [int(m.units) - int(m.cavalry) - int(m.get("artillery", 0)), int(m.cavalry), int(m.get("artillery", 0))]
		lines.append(u)
		lines.append("Movement %d · supply %d · wins %d" % [int(m.get("movement", 1)), int(m.get("supply", 0)), int(m.get("wins", 0))])
		if is_human(o) and int(m.get("moves_left", 0)) == 0:
			lines.append("No marches left this turn")
	return lines


## A guest army's line (standing access): whose land, until when, overstaying.
func guest_line(id: int, guest: int, host: int) -> String:
	var txt := "Guest in %s's land (standing access)" % nation_name(host)
	if prompt != null and prompt.get("diplomacy") != null:
		for g in prompt.diplomacy.get("guests", []) + prompt.diplomacy.get("hosted", []):
			if int(g.marshal) != id:
				continue
			txt += ", access through round %d" % int(g.access_until)
			if bool(g.get("over_limit", false)):
				txt += "; over the forage limit: %s +unrest, %s less friendly" % [nation_name(guest), nation_name(host)]
			elif bool(g.get("at_limit", false)):
				txt += "; at the forage limit: %s +unrest each turn" % nation_name(guest)
	return txt


## Tooltip for a province: name, region, owner, victory city, income, forage.
func province_lines(t: int) -> PackedStringArray:
	var o: int = state.owner[t]
	var lines := PackedStringArray()
	lines.append(data.territory_name(t))
	lines.append("%s · %s (+%d)" % [names[o] if o < names.size() else "?", data.region_name(data.territory_region(t)), data.region_bonus(data.territory_region(t))])
	var mn := view.badges.marshal_names(t)
	lines.append("%d units%s" % [state.armies[t], ("; armies: " + ", ".join(mn)) if not mn.is_empty() else ""])
	if _cities.has(t):
		lines.append("Victory city: %s (1 VP)" % _cities[t])
	if SI.scaled(_hd):
		var pts := SI.points_at(_hd, t, o)
		var home := pts - SI.points_at(_hd, t, -1)
		lines.append("Province income: %d pts%s (%d pts make 1)" % [pts, " (incl. +%d home)" % home if home > 0 else "", int(_hd.income_scale)])
	elif t < _income.size() and _income[t] > 0:
		lines.append("Province income: +%d" % _income[t])
	lines.append_array(SI.fortress_lines(_hd, t, o, names))
	if can_act():
		var why := SI.treaty_refusal(_hd, state, int(prompt.seat), t, names)
		if why != "":
			lines.append("⚖ " + why)
	if t < _forage.size():
		var over: bool = state.armies[t] > _forage[t] and is_human(o)
		var sup := _forage[t] - int(state.armies[t])
		lines.append("Supply: %s (feeds %d, %d units here)%s" % ["+%d" % sup if sup >= 0 else "−%d" % -sup, _forage[t], int(state.armies[t]),
			" · short: attrition at turn end" if over else ""])
	var seas := data.territory_seas(t)
	if not seas.is_empty():
		var sn := PackedStringArray()
		for z in seas:
			sn.append(data.sea_name(z))
		lines.append("Coast: " + ", ".join(sn))
	return lines


# ------------------------------------------------------------------------- UI


## The score table's columns: [key, heading, tooltip]. The simple table (the default) is
## compact: the great powers' VP, provinces and treasury; the full one adds units and the
## minor powers, with each AI's personality after its name.
const LEGEND_SIMPLE := [["vp", "VP", "Victory points: victory cities held"], ["terr", "Prov", "Provinces held"],
	["gold", "Gold", "Treasury: points banked for later turns"]]
const LEGEND_FULL := [["terr", "Prov", "Provinces held"], ["units", "Units", "Units on the map (armies and garrisons)"],
	["vp", "VP", "Victory points: victory cities held"], ["gold", "Gold", "Treasury: points banked for later turns"]]
var legend_full := false
var legend_btn: Button
var _legend_keys: Array = []
var treasury := {}  ## seat -> points banked (from the `banked` and `turn_started` events shown)


## Show the full score table (true) or the simple one.
func set_legend_full(on: bool) -> void:
	legend_full = on
	if legend_btn:
		legend_btn.set_pressed_no_signal(on)
		legend_btn.text = "Full table" if on else "Simple table"
	if session != null and _board:
		_build_legend()
		_update_legend()


## The score table: the nation (or player) in bold (with the AI's personality smaller after it
## in the full table); minor powers in a smaller grey name, only in the full table.
func _build_legend() -> void:
	_clear(legend)
	_legend_rows.clear()
	var hd := session.header()
	var cols: Array = LEGEND_FULL if legend_full else LEGEND_SIMPLE
	_legend_keys.clear()
	for c in cols:
		if c[0] == "vp" and not _has_vp:
			continue
		_legend_keys.append(c)
	legend.columns = 2 + _legend_keys.size()
	for head in [["", "", ""], ["", "Nation", ""]] + _legend_keys:
		var l := _cell(head[1], head[1] != "Nation" and head[1] != "")
		l.add_theme_color_override("font_color", Color(0.7, 0.7, 0.68))
		l.add_theme_font_size_override("font_size", 12)
		l.tooltip_text = head[2]
		l.mouse_filter = Control.MOUSE_FILTER_PASS
		legend.add_child(l)
	for s in session.player_count():
		var minor := _minors.has(s)
		var sw := ColorRect.new()
		sw.color = seat_colour(s)
		sw.custom_minimum_size = Vector2(10, 10) if minor else Vector2(14, 14)
		sw.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		legend.add_child(sw)
		var nl := RichTextLabel.new()
		nl.bbcode_enabled = true
		nl.fit_content = true
		nl.scroll_active = false
		nl.autowrap_mode = TextServer.AUTOWRAP_OFF
		nl.clip_contents = true
		nl.mouse_filter = Control.MOUSE_FILTER_PASS
		nl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		nl.set_meta("plain", _legend_name(s, hd, minor))
		var p: Dictionary = hd.players[s] if s < (hd.players as Array).size() else {}
		nl.tooltip_text = str(p.get("spec", names[s]))
		legend.add_child(nl)
		var row: Array[Control] = [sw, nl]
		for k in _legend_keys.size():
			var l := _cell("", true)
			l.custom_minimum_size = Vector2(40, 0)
			if minor:
				l.add_theme_font_size_override("font_size", 12)
				l.add_theme_color_override("font_color", Color(0.62, 0.62, 0.6))
			legend.add_child(l)
			row.append(l)
		_legend_rows.append(row)


## BBCode for a seat's name: "[b]France[/b] vengeful" (personality smaller and dimmer, a
## human's name instead), minors small and grey.
func _legend_name(s: int, hd: Dictionary, minor: bool) -> String:
	var p: Dictionary = hd.players[s] if s < (hd.players as Array).size() else {}
	var short := str(p.get("short", names[s] if s < names.size() else "?"))
	if minor:
		return "[font_size=12][color=#9a978d]%s[/color][/font_size]" % short
	var extra := str(p.get("personality", "")) if legend_full else ""
	if is_human(s):
		var label := str(p.get("label", ""))
		var open := label.rfind("(")
		extra = label.substr(open + 1).trim_suffix(")") if open >= 0 else "you"
	if short.ends_with(")") and short.contains(" ("):
		short = short.substr(0, short.rfind(" ("))
	return "[b]%s[/b]%s" % [short, "  [font_size=11][color=#b8b2a0]%s[/color][/font_size]" % extra if extra != "" and extra != "<null>" else ""]


func _update_legend() -> void:
	for s in _legend_rows.size():
		var row: Array[Control] = _legend_rows[s]
		var alive: bool = (state.alive as Array)[s]
		var cur: bool = s == int(state.current) and not state.game_over
		var nl := row[1] as RichTextLabel
		var txt := ("▶ " if cur else "") + str(nl.get_meta("plain", ""))
		if nl.text != txt:
			nl.text = txt
		for k in _legend_keys.size():
			var v := ""
			match str(_legend_keys[k][0]):
				"terr":
					v = str(state.territories[s])
				"units":
					v = str(state.army_totals[s])
				"vp":
					v = str(state.vp[s])
				"gold":
					v = str(treasury_of(s)) if not _minors.has(s) else ""
			(row[2 + k] as Label).text = v
		# Seats with nothing on the board (scenario rebels before they rise) and eliminated
		# factions are hidden (playtest 3); an eliminated human stays, greyed. The simple table
		# lists the great powers only.
		var present: bool = alive and (int(state.territories[s]) > 0 or int(state.army_totals[s]) > 0) or is_human(s)
		present = present and (legend_full or not _minors.has(s))
		for c in row:
			c.modulate = Color(1, 1, 1, 1.0 if alive else 0.4)
			c.visible = present


## A seat's treasury: the human's from the prompt when it is to move, else as last banked.
func treasury_of(s: int) -> int:
	if can_act() and int(prompt.seat) == s and prompt.get("treasury") != null:
		return int(prompt.treasury)
	return int(treasury.get(s, 0))


func _cell(text: String, right: bool) -> Label:
	var l := Label.new()
	l.text = text
	l.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT if right else HORIZONTAL_ALIGNMENT_LEFT
	l.custom_minimum_size = Vector2(48 if right else 0, 0)
	return l


func _button(text: String, cb: Callable, tip := "") -> Button:
	var b := Button.new()
	b.text = text
	b.tooltip_text = tip
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(cb)
	return b


func _icon_button(icon: String, tip: String, cb: Callable) -> Button:
	var b := Button.new()
	b.name = "Btn_" + icon
	b.icon = load("res://icons/ui-%s.svg" % icon)
	b.expand_icon = true
	b.custom_minimum_size = Vector2(36, 32)
	b.tooltip_text = tip
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(cb)
	return b


func set_log_visible(on: bool) -> void:
	log_visible = on
	if log_box:
		log_box.visible = on
	if log_btn:
		log_btn.set_pressed_no_signal(on)
	if on:
		_follow_log.call_deferred()


func _follow_log() -> void:
	if log_list.item_count > 0:
		log_list.ensure_current_is_visible()


## The seat whose treasury and armies the screen shows: the human to move, else the human who
## moved last (hot seat), else the only human; -1 when watching.
func viewer_seat() -> int:
	if can_act() and is_human(int(prompt.seat)):
		return int(prompt.seat)
	if last_human >= 0 and is_human(last_human):
		return last_human
	return humans[0] if not humans.is_empty() else -1


func _update_treasury() -> void:
	var s := viewer_seat()
	var on := s >= 0 and _treasury_rules()
	treasury_box.visible = on
	if on:
		var t := treasury_of(s)
		treasury_top.text = str(t)
		var d := int(_drawn.get(s, 0))
		treasury_box.tooltip_text = "%s's treasury: %d points banked for later turns.%s" % [nation_name(s), t,
			" %d drawn into this turn's points." % d if d > 0 and can_act() and int(prompt.seat) == s and str(prompt.phase) == "reinforce" else ""]


func _treasury_rules() -> bool:
	var r = _hd.get("rules")
	return r is Dictionary and r.get("treasury") is Dictionary and bool(r.treasury.get("enabled", false))


## The armies of the seat at the screen, for the footer bar: [{id, name, territory, zone,
## kinds, level, moves_left, movement, supply_at}] (`supply_at`: forage minus units where it
## stands, or null at sea).
func army_list(seat: int) -> Array:
	var out := []
	if seat < 0 or state.is_empty():
		return out
	var marches := {}
	if can_act() and int(prompt.seat) == seat:
		for m in prompt.get("marches", []):
			marches[int(m.marshal)] = m
	for m in state.get("marshals", []):
		if int(m.get("owner", -1)) != seat:
			continue
		var t = m.get("territory")
		var id := int(m.id)
		var units := int(m.get("units", 0))
		var cav := int(m.get("cavalry", 0))
		var art := int(m.get("artillery", 0))
		var e := {"id": id, "name": marshal_name(id), "territory": int(t) if t != null else -1, "zone": -1,
			"kinds": [units - cav - art, cav, art], "units": units,
			"level": maxi(0, int(m.get("movement", 1)) - 1) + int(m.get("supply", 0)),
			"pending": int(m.get("pending", 0)), "moves_left": int(m.get("moves_left", 0)), "movement": int(m.get("movement", 1)),
			"supply_at": null}
		if marches.has(id):
			e.moves_left = int(marches[id].moves_left)
			e.kinds = marches[id].kinds
		if t == null:
			for sh in state.get("ships", []):
				if sh.get("marshal") != null and int(sh.marshal) == id:
					e.zone = int(sh.zone)
		elif int(t) < _forage.size():
			e.supply_at = _forage[int(t)] - int(state.armies[int(t)])
		if e.territory < 0 and e.zone < 0:
			continue
		out.append(e)
	return out


func _update_army_bar() -> void:
	if army_bar == null:
		return
	var seat := viewer_seat()
	var list := army_list(seat)
	var key := "%d|%d|%s|%d" % [seat, sel_army, str(list), prompt_id if can_act() else -1]
	if key == _army_bar_key:
		return
	_army_bar_key = key
	_clear(army_bar)
	if list.is_empty() and seat >= 0:
		var l := Label.new()
		l.text = "No armies in the field." if not state.is_empty() else ""
		l.add_theme_color_override("font_color", Color(0.7, 0.7, 0.68))
		army_bar.add_child(l)
	for e in list:
		army_bar.add_child(_army_card(e, seat))


func _army_card(e: Dictionary, seat: int) -> Button:
	var b := Button.new()
	b.name = "Army_%d" % int(e.id)
	b.focus_mode = Control.FOCUS_NONE
	b.custom_minimum_size = Vector2(178, 58)
	b.toggle_mode = true
	b.set_pressed_no_signal(int(e.id) == sel_army)
	var spent: bool = int(e.moves_left) == 0
	var where := data.territory_name(int(e.territory)) if int(e.territory) >= 0 else data.sea_name(int(e.zone)) + " (at sea)"
	var sup = e.supply_at
	var sup_txt := "at sea" if sup == null else ("supplied (+%d)" % int(sup) if int(sup) >= 0 else "short of supply (−%d): attrition at turn end" % -int(sup))
	b.tooltip_text = "%s · %s\n%d units: %s\nLevel %d (movement %d)%s\nMarches left this turn: %d of %d\n%s\nClick: centre the map on it and select it" % [
		str(e.name), where, int(e.units), kinds_long(e.kinds), int(e.level), int(e.movement),
		", %d level(s) to choose" % int(e.pending) if int(e.pending) > 0 else "", int(e.moves_left), int(e.movement), sup_txt.capitalize()]
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 0)
	col.mouse_filter = Control.MOUSE_FILTER_IGNORE
	col.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT, Control.PRESET_MODE_MINSIZE, 4)
	b.add_child(col)
	var top := HBoxContainer.new()
	top.mouse_filter = Control.MOUSE_FILTER_IGNORE
	col.add_child(top)
	var sw := ColorRect.new()
	sw.color = seat_colour(seat)
	sw.custom_minimum_size = Vector2(8, 8)
	sw.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	sw.mouse_filter = Control.MOUSE_FILTER_IGNORE
	top.add_child(sw)
	var nm := Label.new()
	nm.text = str(e.name)
	nm.clip_text = true
	nm.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	nm.add_theme_font_size_override("font_size", 14)
	nm.add_theme_color_override("font_color", Color(0.6, 0.6, 0.58) if spent else Color("#f3ead2"))
	nm.mouse_filter = Control.MOUSE_FILTER_IGNORE
	top.add_child(nm)
	var lv := Label.new()
	lv.text = "★%d" % int(e.level) + ("+" if int(e.pending) > 0 else "")
	lv.add_theme_font_size_override("font_size", 12)
	lv.add_theme_color_override("font_color", Color("#e8c14a"))
	lv.mouse_filter = Control.MOUSE_FILTER_IGNORE
	top.add_child(lv)
	var units := UnitIcons.row(e.kinds, 13.0, 11)
	units.mouse_filter = Control.MOUSE_FILTER_IGNORE
	for c in units.get_children():
		(c as Control).mouse_filter = Control.MOUSE_FILTER_IGNORE
	col.add_child(units)
	var st := Label.new()
	st.add_theme_font_size_override("font_size", 11)
	var mv := "%d/%d moves" % [int(e.moves_left), int(e.movement)]
	if sup == null:
		st.text = mv + " · at sea"
		st.add_theme_color_override("font_color", Color("#a9c4de"))
	elif int(sup) >= 0:
		st.text = mv + " · supplied +%d" % int(sup)
		st.add_theme_color_override("font_color", Color("#9fd08a"))
	else:
		st.text = mv + " · short −%d" % -int(sup)
		st.add_theme_color_override("font_color", Color("#ee7a5a"))
	st.mouse_filter = Control.MOUSE_FILTER_IGNORE
	col.add_child(st)
	var id := int(e.id)
	b.pressed.connect(func(): focus_army(id))
	return b


## Centre and zoom the map on an army of the seat at the screen, and select it (in its owner's
## attack phase, as a click on its counter would; otherwise the province is highlighted).
func focus_army(id: int) -> void:
	for e in army_list(viewer_seat()):
		if int(e.id) != id:
			continue
		var t := int(e.territory)
		var pt := data.territory_label_point(t) if t >= 0 else data.sea_position(int(e.zone))
		camera.focus(pt)
		view.set_selected(t)
		if can_act() and str(prompt.phase) == "attack" and not _march(id).is_empty():
			sel_zone = -1
			sel_from = -1
			sel_to = -1
			sel_via = -1
			sel_army = id
			_rebuild_prompt()
		_army_bar_key = ""
		_update_army_bar()
		return


func _build_ui() -> void:
	var ui := CanvasLayer.new()
	add_child(ui)
	var top := PanelContainer.new()
	top.set_anchors_and_offsets_preset(Control.PRESET_TOP_WIDE)
	top.custom_minimum_size = Vector2(0, TOP_H)
	ui.add_child(top)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	top.add_child(row)
	# Playtest round 4: icons, with the shortcut keys in the tooltips.
	row.add_child(_icon_button("menu", "Menu (M or Esc)\nSave, load, surrender, main menu", open_menu))
	row.add_child(_icon_button("fit", "Fit the map (F)", func(): camera.fit()))
	speed_pick = OptionButton.new()
	for sp in SPEEDS:
		speed_pick.add_item(sp[0])
	speed_pick.select(speed)
	speed_pick.focus_mode = Control.FOCUS_NONE
	speed_pick.tooltip_text = "How fast AI moves play back"
	speed_pick.item_selected.connect(set_speed)
	row.add_child(speed_pick)
	skip_btn = _icon_button("skip", "Skip to my turn (S)", func(): skipping = true)
	row.add_child(skip_btn)
	row.add_child(VSeparator.new())
	row.add_child(_icon_button("supply", "Supply layer (G)\nUnits each province can feed minus the units there; red where they go hungry", func(): set_forage(not forage_on)))
	row.add_child(_icon_button("income", "Income layer (I)\nWhat each province pays", func(): set_income(not income_on)))
	row.add_child(_icon_button("trail", "Trail (T)\nArrows for the moves of the turn", func():
		view.trail.visible_trail = not view.trail.visible_trail
		view.trail.queue_redraw()))
	diplo_btn = _icon_button("diplomacy", "Diplomacy (D)\nTreaties, relations, offers, subsidies", toggle_diplomacy)
	diplo_btn.visible = false
	row.add_child(diplo_btn)
	log_btn = _icon_button("log", "Show or hide the log (L)", func(): set_log_visible(not log_visible))
	log_btn.toggle_mode = true
	log_btn.set_pressed_no_signal(log_visible)
	row.add_child(log_btn)
	row.add_child(_icon_button("rules", "Rules (H)", show_rules))
	status = Label.new()
	status.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	status.clip_text = true
	status.add_theme_font_size_override("font_size", 13)
	status.add_theme_color_override("font_color", Color(0.75, 0.73, 0.66))
	row.add_child(status)
	# The treasury of the player at the screen, always in view.
	treasury_box = HBoxContainer.new()
	treasury_box.name = "Treasury"
	treasury_box.mouse_filter = Control.MOUSE_FILTER_PASS
	treasury_box.tooltip_text = "Your treasury: points banked for later turns (drawn into your points at the start of your turn)"
	var coin := TextureRect.new()
	coin.texture = load("res://icons/ui-coin.svg")
	coin.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	coin.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	coin.custom_minimum_size = Vector2(24, 24)
	coin.mouse_filter = Control.MOUSE_FILTER_PASS
	treasury_box.add_child(coin)
	treasury_top = Label.new()
	treasury_top.add_theme_font_size_override("font_size", 18)
	treasury_top.add_theme_color_override("font_color", Color("#f2c46b"))
	treasury_top.mouse_filter = Control.MOUSE_FILTER_PASS
	treasury_box.add_child(treasury_top)
	treasury_box.visible = false
	row.add_child(treasury_box)
	var rpad := Control.new()
	rpad.custom_minimum_size = Vector2(6, 0)
	row.add_child(rpad)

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
	var lh := HBoxContainer.new()
	col.add_child(lh)
	var lt := Label.new()
	lt.text = "Powers"
	lt.add_theme_font_size_override("font_size", 13)
	lt.add_theme_color_override("font_color", Color(0.7, 0.7, 0.68))
	lt.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	lh.add_child(lt)
	legend_btn = _button("Simple table", func(): set_legend_full(not legend_full), "Switch between the simple score table (great powers: VP, provinces, treasury) and the full one (units, minor powers, AI personalities)")
	legend_btn.name = "LegendToggle"
	legend_btn.toggle_mode = true
	legend_btn.add_theme_font_size_override("font_size", 12)
	lh.add_child(legend_btn)
	legend = GridContainer.new()
	col.add_child(legend)
	treaty_label = Label.new()
	treaty_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	treaty_label.add_theme_font_size_override("font_size", 12)
	treaty_label.add_theme_color_override("font_color", Color("#a9c4de"))
	treaty_label.visible = false
	col.add_child(treaty_label)
	col.add_child(HSeparator.new())
	prompt_title = Label.new()
	prompt_title.add_theme_font_size_override("font_size", 17)
	col.add_child(prompt_title)
	pool_label = Label.new()
	pool_label.add_theme_font_size_override("font_size", 30)
	pool_label.add_theme_color_override("font_color", Color("#f2c46b"))
	pool_label.add_theme_color_override("font_outline_color", Color("#1a1408"))
	pool_label.add_theme_constant_override("outline_size", 4)
	pool_label.visible = false
	col.add_child(pool_label)
	income_label = Label.new()
	income_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	income_label.add_theme_color_override("font_color", Color("#d9c08a"))
	income_label.tooltip_text = "Provinces pay points (more for capitals and rich provinces, a bonus for each home province held). A set number of points make one unit of income; the rest carries over to your next turn."
	income_label.mouse_filter = Control.MOUSE_FILTER_PASS
	income_label.visible = false
	col.add_child(income_label)
	treasury_label = Label.new()
	treasury_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	treasury_label.add_theme_color_override("font_color", Color("#d9c08a"))
	treasury_label.visible = false
	col.add_child(treasury_label)
	prompt_hint = Label.new()
	prompt_hint.autowrap_mode = TextServer.AUTOWRAP_WORD
	prompt_hint.add_theme_color_override("font_color", Color(0.82, 0.82, 0.8))
	col.add_child(prompt_hint)
	prompt_box = VBoxContainer.new()
	col.add_child(prompt_box)
	error_label = Label.new()
	error_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	error_label.add_theme_color_override("font_color", Color("#e86a5a"))
	col.add_child(error_label)
	# The log (L or the top bar's button shows or hides it).
	log_box = VBoxContainer.new()
	log_box.name = "LogBox"
	log_box.size_flags_vertical = Control.SIZE_EXPAND_FILL
	log_box.visible = log_visible
	col.add_child(log_box)
	log_box.add_child(HSeparator.new())
	# Playtest 3: log filter toggles (default: the important lines).
	log_filter_box = HBoxContainer.new()
	log_filter_box.add_theme_constant_override("separation", 2)
	log_box.add_child(log_filter_box)
	for spec in [["all", "All", "Every line"]] + LOG_CATS:
		var fb := Button.new()
		fb.text = spec[1]
		fb.toggle_mode = true
		fb.tooltip_text = spec[2]
		fb.focus_mode = Control.FOCUS_NONE
		fb.add_theme_font_size_override("font_size", 11)
		fb.set_meta("cat", spec[0])
		fb.name = "Log_" + spec[0]
		var cat: String = spec[0]
		fb.toggled.connect(func(on: bool): set_log_filter(cat, on))
		log_filter_box.add_child(fb)
	_sync_filter_buttons()
	log_list = ItemList.new()
	log_list.size_flags_vertical = Control.SIZE_EXPAND_FILL
	log_list.add_theme_font_size_override("font_size", 13)
	log_list.focus_mode = Control.FOCUS_NONE
	log_list.item_clicked.connect(_on_log_clicked)
	log_box.add_child(log_list)

	var bottom := PanelContainer.new()
	bottom.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_WIDE)
	bottom.offset_top = -BOTTOM_H
	ui.add_child(bottom)
	var bpad := MarginContainer.new()
	bpad.add_theme_constant_override("margin_right", int(PANEL_W) - 8)
	bottom.add_child(bpad)
	var bcol := VBoxContainer.new()
	bcol.add_theme_constant_override("separation", 2)
	bpad.add_child(bcol)
	line_label = Label.new()
	line_label.clip_text = true
	line_label.add_theme_font_size_override("font_size", 12)
	line_label.add_theme_color_override("font_color", Color(0.78, 0.76, 0.7))
	bcol.add_child(line_label)
	# Playtest round 4: the player's armies, with their stats; a click focuses and selects one.
	var ascroll := ScrollContainer.new()
	ascroll.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	ascroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	bcol.add_child(ascroll)
	army_bar = HBoxContainer.new()
	army_bar.name = "ArmyBar"
	army_bar.add_theme_constant_override("separation", 4)
	ascroll.add_child(army_bar)

	# The end-phase button: bottom-right corner, apart from the panel's other buttons.
	end_panel = PanelContainer.new()
	end_panel.visible = false
	end_panel.anchor_left = 1.0
	end_panel.anchor_right = 1.0
	end_panel.anchor_top = 1.0
	end_panel.anchor_bottom = 1.0
	end_panel.offset_left = -PANEL_W
	end_panel.offset_right = 0
	end_panel.offset_top = -BOTTOM_H
	end_panel.offset_bottom = 0
	end_panel.add_theme_stylebox_override("panel", _flat(Color("#16202f"), Color("#d9b45a"), 0, 0))
	ui.add_child(end_panel)
	var epad := MarginContainer.new()
	for side in ["left", "right", "top", "bottom"]:
		epad.add_theme_constant_override("margin_" + side, 6)
	end_panel.add_child(epad)
	end_btn = Button.new()
	end_btn.focus_mode = Control.FOCUS_NONE
	end_btn.add_theme_font_size_override("font_size", 18)
	end_btn.add_theme_stylebox_override("normal", _flat(Color("#8a2f22"), Color("#e8c14a"), 2, 6))
	end_btn.add_theme_stylebox_override("hover", _flat(Color("#a63a2a"), Color("#f5d77a"), 2, 6))
	end_btn.add_theme_stylebox_override("pressed", _flat(Color("#6e2419"), Color("#e8c14a"), 2, 6))
	end_btn.add_theme_color_override("font_color", Color("#fbf3dc"))
	end_btn.add_theme_color_override("font_hover_color", Color.WHITE)
	end_btn.pressed.connect(end_phase)
	epad.add_child(end_btn)

	_build_value_legend(ui)
	# Playtest 3: the news stack at the map's left edge (over the map, under the modals).
	news = NewsStack.new()
	news.name = "News"
	news.offset_right = -PANEL_W
	news.offset_bottom = -BOTTOM_H
	news.nation = nation_name
	news.terr = func(t: int) -> String: return data.territory_name(t) if data != null else str(t)
	news.colour = seat_colour
	ui.add_child(news)
	_build_battle_modal(ui)
	_build_levelup_modal()
	_build_menu_modal()
	_build_respond_modal(ui)
	var dl := CanvasLayer.new()
	dl.layer = 4
	add_child(dl)
	diplo = DiplomacyView.new(self)
	dl.add_child(diplo)
	drag_ghost = Control.new()
	drag_ghost.visible = false
	drag_ghost.mouse_filter = Control.MOUSE_FILTER_IGNORE
	drag_ghost.draw.connect(_draw_ghost)
	ui.add_child(drag_ghost)

	# The result, centred on the map view (left of the side panel, between the bars).
	var map_area := CenterContainer.new()
	map_area.set_anchors_preset(Control.PRESET_FULL_RECT)
	map_area.offset_top = TOP_H
	map_area.offset_bottom = -BOTTOM_H
	map_area.offset_right = -PANEL_W
	map_area.mouse_filter = Control.MOUSE_FILTER_IGNORE
	ui.add_child(map_area)
	result_box = PanelContainer.new()
	result_box.visible = false
	result_box.add_theme_stylebox_override("panel", _flat(Color("#16202f"), Color("#d9b45a"), 2, 14))
	map_area.add_child(result_box)
	var rcol := VBoxContainer.new()
	rcol.add_theme_constant_override("separation", 10)
	result_box.add_child(rcol)
	result_label = Label.new()
	result_label.add_theme_font_size_override("font_size", 24)
	result_label.add_theme_color_override("font_color", Color("#f3ead2"))
	result_label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	rcol.add_child(result_label)
	result_log = Label.new()
	result_log.add_theme_font_size_override("font_size", 12)
	result_log.add_theme_color_override("font_color", Color("#c9bfa5"))
	result_log.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	rcol.add_child(result_log)
	var rrow := HBoxContainer.new()
	rrow.alignment = BoxContainer.ALIGNMENT_CENTER
	rcol.add_child(rrow)
	rrow.add_child(_button("Open in the replay viewer", func():
		ReplayScript.pending_log = _log_path()
		get_tree().change_scene_to_file("res://scenes/replay.tscn")))
	rrow.add_child(_button("New game", func(): get_tree().change_scene_to_file("res://scenes/new_game.tscn")))
	rrow.add_child(_button("Close", func(): result_box.visible = false))

	tooltip = PanelContainer.new()
	tooltip.visible = false
	tooltip.mouse_filter = Control.MOUSE_FILTER_IGNORE
	ui.add_child(tooltip)
	tooltip_text = Label.new()
	tooltip.add_child(tooltip_text)

	# Hot-seat cover: opaque, above everything, hides the board, the hand and the log.
	var cl := CanvasLayer.new()
	cl.layer = 10
	add_child(cl)
	cover = ColorRect.new()
	(cover as ColorRect).color = Color("#121a26")
	cover.set_anchors_preset(Control.PRESET_FULL_RECT)
	cover.mouse_filter = Control.MOUSE_FILTER_STOP
	cover.visible = false
	cl.add_child(cover)
	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	cover.add_child(center)
	var ccol := VBoxContainer.new()
	ccol.add_theme_constant_override("separation", 16)
	center.add_child(ccol)
	cover_label = Label.new()
	cover_label.add_theme_font_size_override("font_size", 30)
	cover_label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	ccol.add_child(cover_label)
	var sub := Label.new()
	sub.text = "Pass the screen. Moves since your last turn play back after Start."
	sub.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	ccol.add_child(sub)
	cover_sub = sub
	cover_btn = Button.new()
	cover_btn.pressed.connect(start_turn)
	ccol.add_child(cover_btn)


static func _flat(bg: Color, border: Color, bw: int, radius: int) -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	sb.bg_color = bg
	sb.border_color = border
	sb.set_border_width_all(bw)
	sb.set_corner_radius_all(radius)
	sb.content_margin_left = 12
	sb.content_margin_right = 12
	sb.content_margin_top = 6
	sb.content_margin_bottom = 6
	return sb


## The battle modal: the map is dimmed and takes no input until the battle is decided and its
## result closed; the only choices are in it (join, fight, press on, retreat, continue). Other
## seats' battles play back in it too (watch mode).
func _build_battle_modal(ui: CanvasLayer) -> void:
	var dim := ColorRect.new()
	dim.color = Color(0.03, 0.05, 0.09, 0.55)
	dim.set_anchors_preset(Control.PRESET_FULL_RECT)
	dim.mouse_filter = Control.MOUSE_FILTER_STOP
	dim.visible = false
	ui.add_child(dim)
	battle_layer = dim
	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	center.mouse_filter = Control.MOUSE_FILTER_IGNORE
	dim.add_child(center)
	battle_view = BattleView.new()
	battle_view.add_theme_stylebox_override("panel", _flat(Color("#16202f"), Color("#d9b45a"), 2, 8))
	center.add_child(battle_view)
	battle_box = battle_view.buttons
	battle_view.extra.visible = false


# ------------------------------------------------------------------------- diplomacy


## The offer modal: shown while the prompted (acting) seat must answer an offer. It names who
## is asked ("Prussia: France offers you peace…") since in hot seat the proposer and the
## responder share the screen.
func _build_respond_modal(ui: CanvasLayer) -> void:
	var dim := ColorRect.new()
	dim.color = Color(0.03, 0.05, 0.09, 0.55)
	dim.set_anchors_preset(Control.PRESET_FULL_RECT)
	dim.mouse_filter = Control.MOUSE_FILTER_STOP
	dim.visible = false
	ui.add_child(dim)
	respond_layer = dim
	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	dim.add_child(center)
	var box := PanelContainer.new()
	box.custom_minimum_size = Vector2(520, 0)
	box.add_theme_stylebox_override("panel", _flat(Color("#16202f"), Color("#d9b45a"), 2, 8))
	center.add_child(box)
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 10)
	box.add_child(col)
	respond_title = Label.new()
	respond_title.add_theme_font_size_override("font_size", 22)
	respond_title.add_theme_color_override("font_color", Color("#e8c66a"))
	col.add_child(respond_title)
	respond_label = Label.new()
	respond_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	respond_label.add_theme_font_size_override("font_size", 18)
	col.add_child(respond_label)
	respond_detail = Label.new()
	respond_detail.autowrap_mode = TextServer.AUTOWRAP_WORD
	respond_detail.add_theme_font_size_override("font_size", 13)
	respond_detail.add_theme_color_override("font_color", Color(0.8, 0.78, 0.7))
	col.add_child(respond_detail)
	respond_box = HBoxContainer.new()
	respond_box.alignment = BoxContainer.ALIGNMENT_CENTER
	respond_box.add_theme_constant_override("separation", 16)
	col.add_child(respond_box)
	respond_editor = VBoxContainer.new()
	respond_editor.add_theme_constant_override("separation", 8)
	respond_editor.visible = false
	col.add_child(respond_editor)


func _show_respond(p: Dictionary) -> void:
	var o = p.diplomacy.get("respond") if p.get("diplomacy") != null else null
	if o == null:
		respond_layer.visible = false
		return
	var me := int(p.seat)
	var countered := bool(o.get("counter", false))
	# Counter offers: the proposer answers the responder's terms (`respond {from: answer_to}`).
	var other := int(o.get("answer_to", o.to if countered else o.from))
	respond_title.text = ("%s answers a counter offer" if countered else "%s is asked") % nation_name(me)
	respond_label.text = offer_text(o)
	var lines := PackedStringArray()
	lines.append(DiplomacyView.DEAL_TIPS.get(str(o.deal), ""))
	if int(o.get("payment", 0)) > 0:
		if countered:
			lines.append("You pay %s %d points if you accept." % [nation_name(other), int(o.payment)])
		else:
			lines.append("%s pays you %d points if you accept (you get them at the start of your next turn)." % [nation_name(other), int(o.payment)])
	if countered:
		lines.append("This is %s's only counter: if you reject it, there is no treaty." % nation_name(other))
	for w in p.diplomacy.get("powers", []):
		if int(w.seat) == other:
			lines.append("%s toward you: %s. You toward %s: %s." % [nation_name(other), DiplomacyView.friendliness_text(float(w.toward_you)),
				nation_name(other), DiplomacyView.friendliness_text(float(w.from_you))])
	var tl: String = DiplomacyView.treaties_text(p.diplomacy, other)
	if tl != "—":
		lines.append("Treaties with %s now: %s" % [nation_name(other), tl.replace("\n", "; ")])
	respond_detail.text = "\n".join(lines)
	_clear(respond_box)
	_clear(respond_editor)
	respond_editor.visible = false
	var yes := _button("Accept", func(): act({"kind": "respond", "from": other, "accept": true}))
	yes.name = "Accept"
	yes.custom_minimum_size = Vector2(140, 38)
	respond_box.add_child(yes)
	var no := _button("Reject", func(): act({"kind": "respond", "from": other, "accept": false}))
	no.name = "Reject"
	no.custom_minimum_size = Vector2(140, 38)
	respond_box.add_child(no)
	var c = p.diplomacy.get("counter")
	if c != null and not (c.get("deals", []) as Array).is_empty():
		var cb := _button("Counter…", func(): _open_counter(o, c),
			"Propose other terms instead: another treaty, fewer rounds, or a payment to you. %s then accepts or rejects; one counter per offer." % nation_name(int(c.from)))
		cb.name = "Counter"
		cb.custom_minimum_size = Vector2(140, 38)
		respond_box.add_child(cb)
	respond_layer.visible = true


## Counter offers: the terms editor in the offer window (deal, rounds, a payment to you).
func _open_counter(o: Dictionary, c: Dictionary) -> void:
	_clear(respond_editor)
	respond_editor.visible = true
	var from := int(c.from)
	var head := Label.new()
	head.text = "Counter %s's offer with:" % nation_name(from)
	head.add_theme_font_size_override("font_size", 16)
	respond_editor.add_child(head)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	respond_editor.add_child(row)
	var deal := OptionButton.new()
	deal.name = "CounterDeal"
	for k in c.deals:
		deal.add_item(DiplomacyView.DEALS.get(str(k), str(k)))
		deal.set_item_metadata(deal.item_count - 1, str(k))
		if str(k) == str(o.deal):
			deal.select(deal.item_count - 1)
	row.add_child(deal)
	var l1 := Label.new()
	l1.text = "for"
	row.add_child(l1)
	var rounds := SpinBox.new()
	rounds.name = "CounterRounds"
	rounds.min_value = 1
	rounds.max_value = maxi(1, int(c.max_rounds))
	rounds.value = clampi(int(o.rounds), 1, int(rounds.max_value))
	row.add_child(rounds)
	var l2 := Label.new()
	l2.text = "rounds; %s pays you" % nation_name(from)
	row.add_child(l2)
	var pay := SpinBox.new()
	pay.name = "CounterPayment"
	pay.min_value = 0
	pay.max_value = int(c.max_payment)
	pay.value = mini(int(o.get("payment", 0)), int(c.max_payment))
	pay.editable = int(c.max_payment) > 0
	row.add_child(pay)
	var l3 := Label.new()
	l3.text = "points (of %d)" % int(c.max_payment)
	row.add_child(l3)
	var note := Label.new()
	note.autowrap_mode = TextServer.AUTOWRAP_WORD
	note.add_theme_font_size_override("font_size", 13)
	note.add_theme_color_override("font_color", Color(0.8, 0.78, 0.7))
	respond_editor.add_child(note)
	var brow := HBoxContainer.new()
	brow.alignment = BoxContainer.ALIGNMENT_CENTER
	brow.add_theme_constant_override("separation", 16)
	respond_editor.add_child(brow)
	var send := _button("Send the counter", func():
		var e := act({"kind": "counter", "from": from, "deal": str(deal.get_item_metadata(deal.selected)),
			"rounds": int(rounds.value), "payment": int(pay.value)})
		if e != "":
			note.text = "Can't counter with that: " + e)
	send.name = "SendCounter"
	brow.add_child(send)
	brow.add_child(_button("Back", func():
		_clear(respond_editor)
		respond_editor.visible = false))
	var same := func() -> bool:
		return str(deal.get_item_metadata(deal.selected)) == str(o.deal) and int(rounds.value) == int(o.rounds) and int(pay.value) == int(o.get("payment", 0))
	var upd := func():
		var rnd := maxi(1, int(state.get("round", 0)))
		var k := str(deal.get_item_metadata(deal.selected))
		note.text = "%s Through round %d if %s accepts.%s" % [DiplomacyView.DEAL_TIPS.get(k, ""), rnd + int(rounds.value), nation_name(from),
			" %s pays you %d points." % [nation_name(from), int(pay.value)] if int(pay.value) > 0 else ""]
		if same.call():
			note.text = "A counter must change the terms (the deal, the rounds or the payment)."
		send.disabled = same.call()
	deal.item_selected.connect(func(_i): upd.call())
	rounds.value_changed.connect(func(_v): upd.call())
	pay.value_changed.connect(func(_v): upd.call())
	upd.call()


## The host of the guest army whose access ended (`access_end`), or -1.
func _access_end_host() -> int:
	var d = prompt.get("diplomacy") if prompt != null else null
	var ae = d.get("access_end") if d != null else null
	return int(ae.host) if ae != null else -1


## `access_end` (rules round 3): the guest army's access ended; the window asks Leave or Stay
## regardless (with the odds of the fight and the breach's cost, and a confirmation).
func _prompt_access_end(p: Dictionary) -> void:
	var d = p.get("diplomacy")
	var ae = d.get("access_end") if d != null else null
	if ae == null:
		prompt_hint.text = "A guest army must leave or stay."
		return
	prompt_hint.text = "%s's access to %s has ended: choose in the window whether %s leaves or stays." % [
		nation_name(int(p.seat)), nation_name(int(ae.host)), marshal_name(int(ae.marshal))]
	_show_access_end(p, false)


func access_end_text(ae: Dictionary) -> String:
	return "%s (%d units) stands in %s, in %s's land, and its military access has ended." % [
		marshal_name(int(ae.marshal)), int(ae.units), data.territory_name(int(ae.territory)), nation_name(int(ae.host))]


func _show_access_end(p: Dictionary, confirming: bool) -> void:
	var ae = p.diplomacy.get("access_end") if p.get("diplomacy") != null else null
	if ae == null:
		respond_layer.visible = false
		return
	var id := int(ae.marshal)
	var host := nation_name(int(ae.host))
	var where := data.territory_name(int(ae.territory))
	var pct := roundi(float(ae.p_win) * 100)
	respond_title.text = ("%s: access ended" % nation_name(int(p.seat))) if not confirming else "Stay regardless?"
	respond_label.text = access_end_text(ae)
	var lines := PackedStringArray()
	var lt = ae.get("leave_to")
	if lt != null:
		lines.append("Leave: %s marches to %s (no fight, no cost)." % [marshal_name(id), data.territory_name(int(lt))])
	else:
		lines.append("Leave: none of your provinces can be reached, so the army disbands.")
	var cost := "Stay regardless: a breach of treaty. Your unrest rises by %d (to %d)%s, every other power likes you %.2f less, and every treaty with %s ends." % [
		int(ae.unrest), int(ae.unrest_after), " — a revolt!" if bool(ae.get("revolt", false)) else "", float(ae.friendliness_loss), host]
	if bool(ae.can_stay):
		lines.append(cost)
		lines.append("The army at once fights %s's %d units in %s to the end: %d%% to win and take %s; if it loses, the army is gone." % [
			host, int(ae.defenders), where, pct, where])
	else:
		lines.append("Staying isn't possible here (%s)." % ("the army has no units" if int(ae.units) == 0 else "%s is %s's last province" % [where, host]))
	respond_detail.text = "\n".join(lines)
	_clear(respond_box)
	_clear(respond_editor)
	respond_editor.visible = false
	if confirming:
		var yes := _button("Yes, stay and fight (%d%%)" % pct, func(): act({"kind": "access_end", "marshal": id, "stay": true}))
		yes.name = "ConfirmStay"
		yes.custom_minimum_size = Vector2(200, 38)
		respond_box.add_child(yes)
		var back := _button("Back", func(): _show_access_end(prompt, false))
		back.name = "Back"
		back.custom_minimum_size = Vector2(120, 38)
		respond_box.add_child(back)
	else:
		var go := _button("Leave", func(): act({"kind": "access_end", "marshal": id, "stay": false}))
		go.name = "Leave"
		go.custom_minimum_size = Vector2(140, 38)
		respond_box.add_child(go)
		if bool(ae.can_stay):
			var st := _button("Stay regardless… (%d%%)" % pct, func(): _show_access_end(prompt, true), cost)
			st.name = "Stay"
			st.custom_minimum_size = Vector2(200, 38)
			respond_box.add_child(st)
	respond_layer.visible = true


## A seat's nation name ("France"), without the player's name or AI label.
func nation_name(s: int) -> String:
	var ps: Array = _hd.get("players", [])
	var short := str(ps[s].get("short", "")) if s >= 0 and s < ps.size() else ""
	if short == "":
		short = names[s] if s >= 0 and s < names.size() else "?"
	if short.ends_with(")") and short.contains(" ("):
		short = short.substr(0, short.rfind(" ("))
	return short


func toggle_diplomacy() -> void:
	if diplo.visible:
		close_diplomacy()
	else:
		open_diplomacy()


func open_diplomacy() -> void:
	if not diplo_btn.visible:
		return
	diplo.open()


func close_diplomacy() -> void:
	diplo.visible = false
	diplo.editing = {}


# ------------------------------------------------------------------------- menu, save, load


func _build_menu_modal() -> void:
	var cl := CanvasLayer.new()
	cl.layer = 5
	add_child(cl)
	var dim := ColorRect.new()
	dim.color = Color(0.03, 0.05, 0.09, 0.6)
	dim.set_anchors_preset(Control.PRESET_FULL_RECT)
	dim.mouse_filter = Control.MOUSE_FILTER_STOP
	dim.visible = false
	cl.add_child(dim)
	menu_layer = dim
	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	dim.add_child(center)
	var box := PanelContainer.new()
	box.custom_minimum_size = Vector2(420, 0)
	box.add_theme_stylebox_override("panel", _flat(Color("#16202f"), Color("#d9b45a"), 2, 8))
	center.add_child(box)
	menu_box = VBoxContainer.new()
	menu_box.add_theme_constant_override("separation", 8)
	box.add_child(menu_box)


func _menu_page(title: String) -> void:
	_clear(menu_box)
	var t := Label.new()
	t.text = title
	t.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	t.add_theme_font_size_override("font_size", 24)
	t.add_theme_color_override("font_color", Color("#e8c66a"))
	menu_box.add_child(t)


func _menu_button(text: String, cb: Callable, tip := "") -> Button:
	var b := _button(text, cb, tip)
	b.custom_minimum_size = Vector2(0, 38)
	b.add_theme_font_size_override("font_size", 17)
	menu_box.add_child(b)
	return b


func _menu_note(text: String, colour := Color(0.8, 0.78, 0.7)) -> Label:
	var l := Label.new()
	l.text = text
	l.autowrap_mode = TextServer.AUTOWRAP_WORD
	l.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	l.add_theme_color_override("font_color", colour)
	menu_box.add_child(l)
	return l


## Unsaved progress: actions since the last save (or any, if never saved).
func is_unsaved() -> bool:
	return session != null and not finished and not watching and steps > 0 and steps != saved_steps


func open_menu() -> void:
	_menu_page("Menu")
	var can_save := session != null and not humans.is_empty() and not watching and steps > 0
	var sb := _menu_button("Save game", save_game, "Save this game to continue later")
	sb.disabled = not can_save
	_menu_button("Load game…", _menu_load_page)
	var sur := _menu_button("Surrender", func(): _confirm_then("Surrender and watch the AIs finish the game?", surrender),
		"Hand your seat to an AI and watch the rest of the game")
	sur.disabled = session == null or humans.is_empty() or watching or finished
	_menu_button("Main menu", func(): _confirm_then("Leave this game for the main menu?", go_main_menu))
	_menu_button("New game…", func(): _confirm_then("Abandon this game and set up a new one?", func():
		abandon()
		get_tree().change_scene_to_file("res://scenes/new_game.tscn")))
	_menu_button("Replays", func(): _confirm_then("Leave this game for the replay viewer?", func():
		abandon()
		get_tree().change_scene_to_file("res://scenes/replay.tscn")))
	_menu_button("Back to the game (Esc)", close_menu)
	if saved_steps >= 0 and saved_steps == steps:
		_menu_note("Saved.", Color("#9fd39b"))
	menu_layer.visible = true


func close_menu() -> void:
	menu_layer.visible = false


## Ask "Are you sure?" first when there is unsaved progress; otherwise go ahead.
func _confirm_then(question: String, cb: Callable) -> void:
	if not is_unsaved():
		cb.call()
		return
	_menu_page("Are you sure?")
	_menu_note(question + "\nThe game has unsaved progress.")
	_menu_button("Yes", cb)
	_menu_button("Save first", func():
		save_game()
		cb.call())
	_menu_button("No", open_menu)
	menu_layer.visible = true


func go_main_menu() -> void:
	abandon()
	menu_layer.visible = false
	get_tree().change_scene_to_file("res://scenes/main.tscn")


func saves_dir() -> String:
	return saves_dir_for(root_dir)


static func saves_dir_for(root: String) -> String:
	var d := OS.get_environment("STRATEGY_SAVES")
	return d if d != "" else root.path_join("runs/saves")


## Save: a copy of the game's log so far (the session writes it as the game goes) and a line in
## saves.cfg next to them (runs/saves/, or $STRATEGY_SAVES). Loading replays its actions with the log's seed (the Retry-from-here fork),
## so the board, the dice and the AIs' moves come back exactly. Returns the save path or "".
func save_game() -> String:
	if session == null or humans.is_empty() or watching:
		return ""
	var src := _log_path()
	DirAccess.make_dir_recursive_absolute(saves_dir())
	var stamp := Time.get_datetime_string_from_system(false, true).replace(":", "-").replace(" ", "_")
	var dst := saves_dir().path_join("save-%s-%d.jsonl" % [stamp, steps])
	var text := FileAccess.get_file_as_string(src)
	if text == "":
		error_label.text = "Could not read the log to save: " + src
		return ""
	var f := FileAccess.open(dst, FileAccess.WRITE)
	if f == null:
		error_label.text = "Could not write " + dst
		return ""
	f.store_string(text)
	f.close()
	var seat := humans[0]
	var cfg := ConfigFile.new()
	cfg.load(saves_cfg())
	var key := dst.get_file()
	cfg.set_value(key, "path", dst)
	cfg.set_value(key, "actions", steps)
	cfg.set_value(key, "seat", seat)
	cfg.set_value(key, "name", _human_name(seat))
	cfg.set_value(key, "label", "%s · %s · round %d" % [names[seat] if seat < names.size() else "?", data.get_name(), int(state.get("round", 0))])
	cfg.set_value(key, "when", Time.get_datetime_string_from_system(false, true))
	cfg.set_value(key, "unix", Time.get_unix_time_from_system())
	cfg.save(saves_cfg())
	saved_steps = steps
	if menu_layer.visible:
		open_menu()
	line_label.text = "Saved: " + dst.get_file()
	return dst


func saves_cfg() -> String:
	return saves_dir().path_join("saves.cfg")


func _human_name(seat: int) -> String:
	var hd := session.header()
	if seat < (hd.players as Array).size():
		var label := str(hd.players[seat].get("label", ""))
		var open := label.rfind("(")
		if open >= 0:
			return label.substr(open + 1).trim_suffix(")")
	return "You"


## Saves, newest first: [{key, path, actions, seat, name, label, when}] (missing files dropped).
func list_saves() -> Array:
	return list_saves_in(saves_dir())


static func list_saves_in(dir: String) -> Array:
	var cfg := ConfigFile.new()
	var out := []
	if cfg.load(dir.path_join("saves.cfg")) != OK:
		return out
	for key in cfg.get_sections():
		var path := str(cfg.get_value(key, "path", ""))
		if not FileAccess.file_exists(path):
			continue
		out.append({"key": key, "path": path, "actions": int(cfg.get_value(key, "actions", 0)), "seat": int(cfg.get_value(key, "seat", 0)),
			"name": str(cfg.get_value(key, "name", "You")), "label": str(cfg.get_value(key, "label", key)),
			"when": str(cfg.get_value(key, "when", "")), "unix": float(cfg.get_value(key, "unix", 0.0))})
	out.sort_custom(func(a, b): return a.unix > b.unix)
	return out


func _menu_load_page() -> void:
	_menu_page("Load game")
	var saves := list_saves()
	if saves.is_empty():
		_menu_note("No saved games yet.")
	for s in saves.slice(0, 8):
		var sv: Dictionary = s
		_menu_button("%s\n%s" % [sv.label, sv.when], func(): _confirm_then("Load this save? The current game ends.", func(): load_save(sv)))
	_menu_button("Back", open_menu)
	menu_layer.visible = true


## Load a save: replay its actions (shown at once) and play on from there.
func load_save(sv: Dictionary, runs_dir := "") -> String:
	menu_layer.visible = false
	var e := start_fork(str(sv.path), int(sv.actions), int(sv.seat), str(sv.get("name", "You")), runs_dir)
	if e != "":
		status.text = "Could not load: " + e
	else:
		saved_steps = int(sv.actions)
	return e


## Surrender: the human's seat goes to an AI (as every other seat), the game so far replays at
## once and the rest plays itself to watch.
func surrender(runs_dir := "") -> String:
	menu_layer.visible = false
	if session == null or humans.is_empty():
		return "no game"
	var seat := humans[0]
	var log := _log_path()
	var k := steps
	abandon()
	var s := GameSession.start_watch(log, k, seat, root_dir, runs_dir)
	var e := _begin(s)
	if e != "":
		status.text = "Could not hand over: " + e
	return e


# ------------------------------------------------------------------------- drag to move


## A territory a piece drag may start from in the current prompt: an army or garrison that can
## march or attack, or a fortify source.
func _drag_source(t: int) -> bool:
	if not can_act() or t < 0 or battle_layer.visible or menu_layer.visible:
		return false
	match str(prompt.phase):
		"attack":
			return _has_march_from(t) or not _attack_from(t).is_empty()
		"fortify":
			return not _fortify_from(t).is_empty()
	return false


## Press on a source: select it and start dragging its counter. Returns true if it did.
func drag_begin(t: int, screen_pos: Vector2) -> bool:
	if not _drag_source(t):
		return false
	# With an army selected, a press on one of its targets is a target click, not a new drag.
	if sel_army >= 0:
		for tt in _march(sel_army).get("to", []):
			if int(tt.to) == t:
				return false
	if sel_from >= 0 and str(prompt.phase) == "attack" and (_attack_from(sel_from).get("to", []) as Array).has(t):
		return false
	if sel_from >= 0 and str(prompt.phase) == "fortify" and (_fortify_from(sel_from).get("to", []) as Array).has(t):
		return false
	_drag_from = t
	_drag_start = screen_pos
	_drag_moved = false
	sel_army = -1
	sel_from = -1
	sel_to = -1
	sel_via = -1
	click_territory(t)
	if sel_army < 0 and sel_from < 0:
		# Several forces there: the panel asks which; no drag.
		_drag_from = -1
		return true
	drag_ghost.set_meta("pos", screen_pos)
	return true


func drag_motion(screen_pos: Vector2) -> void:
	if _drag_from < 0:
		return
	if not _drag_moved and screen_pos.distance_to(_drag_start) > 6.0:
		_drag_moved = true
	drag_ghost.visible = _drag_moved
	drag_ghost.set_meta("pos", screen_pos)
	drag_ghost.queue_redraw()


## Release: over another territory, the same as clicking it (march, attack target, fortify).
func drag_end(screen_pos: Vector2) -> void:
	if _drag_from < 0:
		return
	var from := _drag_from
	_drag_from = -1
	drag_ghost.visible = false
	if not _drag_moved or data == null:
		return
	var t := data.territory_at(camera.screen_to_map(screen_pos))
	if t >= 0 and t != from:
		click_territory(t)


func _draw_ghost() -> void:
	if _drag_from < 0 or state.is_empty():
		return
	var p: Vector2 = drag_ghost.get_meta("pos", Vector2.ZERO)
	var t := _drag_from
	var n := int(state.armies[t])
	var label := str(n)
	if sel_army >= 0:
		var m := _march(sel_army)
		label = str(int(m.get("units", n)))
	var col := seat_colour(int(state.owner[t]))
	var r := 16.0
	drag_ghost.draw_circle(p + Vector2(2, 3), r, Color(0, 0, 0, 0.35))
	drag_ghost.draw_circle(p, r, col)
	drag_ghost.draw_arc(p, r, 0, TAU, 32, Color("#e8c14a"), 3.0, true)
	var font := ThemeDB.fallback_font
	var sz := font.get_string_size(label, HORIZONTAL_ALIGNMENT_CENTER, -1, 16)
	var fg := Color.WHITE if col.get_luminance() < 0.62 else Color("#1d1d1b")
	drag_ghost.draw_string(font, p + Vector2(-sz.x * 0.5, (font.get_ascent(16) - font.get_descent(16)) * 0.5), label,
		HORIZONTAL_ALIGNMENT_LEFT, -1, 16, fg)
	if sel_army >= 0:
		var nm := marshal_name(sel_army)
		var ns := font.get_string_size(nm, HORIZONTAL_ALIGNMENT_CENTER, -1, 13)
		drag_ghost.draw_rect(Rect2(p + Vector2(-ns.x * 0.5 - 4, r + 2), Vector2(ns.x + 8, 18)), Color(0.08, 0.1, 0.16, 0.85))
		drag_ghost.draw_string(font, p + Vector2(-ns.x * 0.5, r + 16), nm, HORIZONTAL_ALIGNMENT_LEFT, -1, 13, Color("#f2e6c4"))
