## Live play (M4): a GameSession (Rust) with human and AI seats. The session runs the game on
## its own thread; this script polls it every frame, plays AI moves back at a readable pace
## (the replay viewer's pacing classes), and turns map clicks into actions from the prompt's
## ranges. All rules, odds, legal choices and the board come from Rust: the board is the event
## replay of the session's redacted lines, as in the replay viewer.
##
## Hot seat (two or more humans): after a human ends a turn, the AI moves that follow are held
## back; a cover ("Start Bea's turn") appears before the next human's prompt, and only after
## Start do those AI moves play, then the turn begins. No cover in setup.
##
## Keys: E end the phase, Esc cancel the selection, Enter confirm, S skip to my turn, T trail,
## F fit. Shift-click places one army.
##
## Naval maps (M5): click a sea to select your ships there as one group (untick ships to split
## it), then a ringed sea to sail the group, a green coast to load, or a coast to unload or land
## (with the odds). Build ships in the reinforce phase by clicking a ringed sea.
##
## Napoleonic rules (M6): click a territory with your army (gold ring) to select it, then a
## green territory to march or a red one to attack (odds and both sides' units shown first).
## Battles and joining get their own panel (press on, retreat, join with an army). With unit
## types, a placement click selects the territory and offers infantry, cavalry and artillery;
## occupy and fortify have a "By type" mix. G toggles the forage overlay, H the rules help.
## Scenario turns add reform, appeasing unrest and subsidies to the reinforce panel.
extends Node2D

const RecentLogsScript := preload("res://scripts/recent_logs.gd")
const ReplayScript := preload("res://scripts/replay.gd")
const SPEEDS := [["Slow", 1.0], ["Normal", 0.5], ["Fast", 0.15], ["Instant", 0.0]]
const PACE := {"marshal_battle": 2.5, "conquest": 1.8, "battle": 0.7, "move": 0.5, "other": 1.0}
const PANEL_W := 400.0
const TOP_H := 40.0
const BOTTOM_H := 56.0
const RING_SOURCE := Color("#e8c14a")
const RING_TARGET := Color("#e34948")
const RING_FRIEND := Color("#2a9d5c")
const RING_SELECTED := Color("#111111")
const PHASE_TITLES := {"setup_place": "Setup: place armies", "reinforce": "Reinforce", "forced_trade": "Trade cards",
	"place_after_trade": "Place armies", "attack": "Attack", "occupy": "Move in", "fortify": "Fortify",
	"battle": "Battle", "join": "Join the battle", "game_over": "Game over"}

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
var sel_ships: Array = []  # ship ids
var sel_land := -1  # unload / landing target awaiting confirmation
var sel_load := -1  # territory to load from, awaiting a count
var pending: Array = []
## Napoleonic (M6): the selected army (marshal id), the forage overlay, typed counts.
var sel_army := -1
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

# UI
var status: Label
var legend: GridContainer
var _legend_rows: Array = []
var prompt_title: Label
var prompt_hint: Label
var prompt_box: VBoxContainer
var hand_box: VBoxContainer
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
var tooltip: PanelContainer
var tooltip_text: Label
var place_count: SpinBox
var count_slider: HSlider
var count_label: Label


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
	log_list.clear()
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
	_build_legend()
	_draw_position(0)
	status.text = "%s · %s · %d players · log %s" % [data.get_name(), hd.ruleset, session.player_count(), session.log_file()]


# ------------------------------------------------------------------------- polling and pacing


func _process(delta: float) -> void:
	if session == null:
		return
	poll_once()
	if not _board:
		return
	advance(delta)
	_update_prompt_ui()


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
		if is_human(seat) and seat != last_human and str(prompt.phase) != "setup_place":
			show_cover(seat)
	if finished and shown == steps and not _result_shown:
		_show_result()


func show_line(k: int) -> void:
	var l := session.line(k)
	var icon: Texture2D = null
	var img := Image.create(10, 10, false, Image.FORMAT_RGBA8)
	img.fill(seat_colour(int(l.player)))
	icon = ImageTexture.create_from_image(img)
	log_list.add_item(str(l.text), icon)
	log_list.ensure_current_is_visible()
	log_list.select(log_list.item_count - 1)
	line_label.text = str(l.text)
	_draw_position(k)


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
	view.trail.set_marks(session.marks(p), seat_colours)
	view.ships.set_ships(state.ships, seat_colours)
	_update_legend()


## territory -> {names, colour, units} for the marshal markers and army pills.
func _marshal_markers() -> Dictionary:
	var out := {}
	for m in state.marshals:
		if m.get("territory") == null:
			continue
		var t := int(m.territory)
		if not out.has(t):
			out[t] = {"names": PackedStringArray(), "colour": seat_colour(int(m.get("owner", -1)))}
		out[t].names.append(marshal_name(int(m.id)))
		if m.get("units") != null and int(m.units) > 0:
			if not out[t].has("units"):
				out[t]["units"] = PackedInt32Array()
			out[t].units.append(int(m.units))
	return out


func marshal_name(id: int) -> String:
	if id >= 0 and id < _marshal_names.size() and _marshal_names[id] != "":
		return _marshal_names[id]
	return "Army %d" % id


func set_forage(on: bool) -> void:
	forage_on = on
	view.badges.set_forage(_forage if on else PackedInt32Array())


func show_cover(seat: int) -> void:
	cover_label.text = "%s's turn" % names[seat] if seat < names.size() else "Next player"
	cover_btn.text = "Start %s's turn" % (names[seat] if seat < names.size() else "")
	cover_btn.set_meta("seat", seat)
	cover.visible = true
	hand_box.visible = false


func start_turn() -> void:
	var seat := int(cover_btn.get_meta("seat", -1))
	cover.visible = false
	holding = false
	last_human = seat
	hand_box.visible = true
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
		if res.get("turns") != null:
			text += " after %d turns" % int(res.turns)
	result_label.text = text + "\nLog: " + session.log_file()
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
	return prompt != null and shown == steps and not cover.visible and not holding and not finished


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
	by_type = false
	if sel_army >= 0 and _march(sel_army).is_empty():
		sel_army = -1
	sel_land = -1
	sel_load = -1
	if _group_ships(sel_zone).is_empty() and _build_zone(sel_zone).is_empty():
		sel_zone = -1
		sel_ships = []
	else:
		var ids := []
		for sh in _group_ships(sel_zone):
			ids.append(int(sh.ship))
		sel_ships = sel_ships.filter(func(x): return ids.has(x))
		if sel_ships.is_empty():
			sel_zone = -1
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
	_clear(hand_box)
	place_count = null
	count_slider = null
	end_btn.visible = false
	error_label.text = ""
	if not can_act():
		view.badges.set_rings({})
		view.ships.set_rings({})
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
	var p: Dictionary = prompt
	var phase := str(p.phase)
	var who := names[int(p.seat)] if int(p.seat) < names.size() else "?"
	prompt_title.text = "%s · %s" % [who, PHASE_TITLES.get(phase, phase)]
	_fill_hand(p)
	if p.has("forage"):
		_forage = PackedInt32Array(p.forage)
		if forage_on:
			view.badges.set_forage(_forage)
	match phase:
		"setup_place", "reinforce", "place_after_trade", "forced_trade":
			if sel_zone >= 0 and _build_zone(sel_zone).size() > 0:
				_prompt_build(p)
			elif sel_from >= 0 and p.get("raise") != null:
				_prompt_recruit(p)
			else:
				_prompt_place(p)
			_prompt_nation(p)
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
		_:
			prompt_hint.text = "This phase (%s) is not playable here yet." % phase
	_prompt_level_ups(p)
	var ce = p.get("can_end")
	if ce != null:
		end_btn.text = "End attacks (E)" if ce == "end_attack" else "End turn (E)"
		end_btn.visible = true
	_update_rings()


func _fill_hand(p: Dictionary) -> void:
	var hand: Array = p.get("hand", [])
	if hand.is_empty() and p.get("trade") == null:
		return
	var h := Label.new()
	h.text = "Your cards (%d)" % hand.size()
	hand_box.add_child(h)
	var parts := PackedStringArray()
	for c in hand:
		var t = c.get("territory")
		parts.append("%s%s%s" % [str(c.kind).capitalize(), (" · " + data.territory_name(int(t))) if t != null else "",
			" ★" if c.get("owned", false) else ""])
	var l := Label.new()
	l.text = "\n".join(parts) if not parts.is_empty() else "(none)"
	l.add_theme_font_size_override("font_size", 13)
	hand_box.add_child(l)
	var tr = p.get("trade")
	if tr != null:
		var sets: Array = tr.sets
		if tr.get("forced", false):
			var f := Label.new()
			f.text = "You must trade a set first."
			f.add_theme_color_override("font_color", Color("#f2d16b"))
			hand_box.add_child(f)
		for st in sets:
			var b := Button.new()
			var kinds := PackedStringArray()
			for i in st.cards:
				kinds.append(str(hand[int(i)].kind).left(3))
			var bonus := ""
			if st.get("bonus_territory") != null and int(st.get("bonus", 0)) > 0:
				bonus = " (+%d on %s)" % [int(st.bonus), data.territory_name(int(st.bonus_territory))]
			b.text = "Trade %s → %d armies%s" % ["+".join(kinds), int(st.armies), bonus]
			b.pressed.connect(func(): act({"kind": "trade_cards", "cards": Array(st.cards)}))
			hand_box.add_child(b)


func _prompt_place(p: Dictionary) -> void:
	var pl = p.get("place")
	if pl == null:
		prompt_hint.text = "Trade a set of cards." if p.get("trade") != null else ""
		return
	prompt_hint.text = "%d armies to place. Click a territory with a ring (shift-click: 1)." % int(p.pool)
	if p.get("raise") != null:
		prompt_hint.text = "%d points to spend. Click a ringed territory to place infantry or raise cavalry (%d) and artillery (%d); shift-click places 1 infantry." % [
			int(p.pool), int(p.raise.cavalry_cost), int(p.raise.artillery_cost)]
	if p.get("build") != null and not (p.build.zones as Array).is_empty():
		prompt_hint.text += "\nShips: click a ringed sea to build (fleet %d, transport %d points)." % [int(p.build.fleet_cost), int(p.build.transport_cost)]
	if p.get("raise") != null:
		return
	var row := HBoxContainer.new()
	prompt_box.add_child(row)
	var l := Label.new()
	l.text = "Armies per click"
	row.add_child(l)
	place_count = SpinBox.new()
	place_count.min_value = 1
	place_count.max_value = maxi(1, int(pl.max))
	place_count.value = 1 if str(p.phase) == "setup_place" else int(pl.max)
	row.add_child(place_count)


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
	var att := int(state.armies[sel_from]) - 1
	var def := int(state.armies[sel_to])
	var o := GameSession.attack_odds(att, def)
	prompt_hint.text = "Attack %s (%d) from %s (%d)\nBlitz: %d%% to conquer, expect %.1f of yours to survive (%.1f of theirs)." % [
		data.territory_name(sel_to), def, data.territory_name(sel_from), att + 1,
		roundi(float(o.p_win) * 100.0), float(o.att_left), float(o.def_left)]
	var row := HBoxContainer.new()
	prompt_box.add_child(row)
	for d in range(1, int(a.max_dice) + 1):
		var b := Button.new()
		b.text = "%d %s" % [d, "die" if d == 1 else "dice"]
		b.pressed.connect(func(): act({"kind": "attack", "from": sel_from, "to": sel_to, "dice": d}))
		row.add_child(b)
	var bl := Button.new()
	bl.text = "Blitz (Enter)"
	bl.name = "Confirm"
	bl.pressed.connect(func(): act({"kind": "blitz", "from": sel_from, "to": sel_to}))
	row.add_child(bl)
	row.add_child(_cancel_button())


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
		return
	match str(prompt.phase):
		"setup_place", "reinforce", "place_after_trade":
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
			for t in m.get("to", []):
				r[int(t.to)] = RING_TARGET if t.attack else RING_FRIEND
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
	_update_sea_rings(r)


func _update_sea_rings(r: Dictionary) -> void:
	var sr := {}
	if can_act():
		var phase := str(prompt.phase)
		if phase in ["reinforce", "place_after_trade"] and prompt.get("build") != null:
			for z in prompt.build.zones:
				sr[int(z.zone)] = RING_FRIEND
		if phase == "attack":
			if sel_zone < 0:
				for z in _own_ship_zones():
					sr[z] = RING_SOURCE
			else:
				for sh in _selected():
					for m in sh.get("moves", []):
						sr[int(m.to)] = RING_TARGET if m.get("battle") != null or int(m.get("sinks", 0)) > 0 else RING_SOURCE
					for l in sh.get("load", []):
						r[int(l.from)] = RING_FRIEND
					for u in sh.get("unload", []):
						r[int(u.to)] = RING_TARGET if u.get("landing") != null else RING_FRIEND
				if sel_land >= 0:
					r[sel_land] = RING_SELECTED
				if sel_load >= 0:
					r[sel_load] = RING_SELECTED
				view.badges.set_rings(r)
		if sel_zone >= 0:
			sr[sel_zone] = RING_SELECTED
	view.ships.set_rings(sr)


# ------------------------------------------------------------------------- naval (M5)


## The prompted seat's ships in zone z (prompt.ships entries).
func _group_ships(z: int) -> Array:
	var out := []
	if prompt == null or z < 0:
		return out
	for sh in prompt.get("ships", []):
		if int(sh.zone) == z:
			out.append(sh)
	return out


func _selected() -> Array:
	return _group_ships(sel_zone).filter(func(sh): return sel_ships.has(int(sh.ship)))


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


## The selected group: a checkbox per ship (untick to split), then what the group can do.
func _prompt_group(p: Dictionary) -> void:
	var ships := _group_ships(sel_zone)
	prompt_hint.text = "Ships in %s: click a ringed sea to sail, a green coast to load, a coast to unload or land." % data.sea_name(sel_zone)
	for sh in ships:
		var cb := CheckBox.new()
		var id := int(sh.ship)
		var t := "#%d %s · %d move%s" % [id, sh.kind, int(sh.moves_left), "" if int(sh.moves_left) == 1 else "s"]
		if str(sh.kind) == "transport":
			t += " · %d/%d aboard" % [int(sh.cargo), int(sh.capacity)]
			if sh.get("loaded_this_turn", false):
				t += " (loaded this turn)"
		cb.text = t
		cb.button_pressed = sel_ships.has(id)
		cb.focus_mode = Control.FOCUS_NONE
		cb.toggled.connect(func(on: bool):
			if on and not sel_ships.has(id):
				sel_ships.append(id)
			elif not on:
				sel_ships.erase(id)
			sel_land = -1
			sel_load = -1
			_rebuild_prompt())
		prompt_box.add_child(cb)
	var sel := _selected()
	# Battle odds for the moves on offer.
	var odds := PackedStringArray()
	var seen := {}
	for sh in sel:
		for m in sh.get("moves", []):
			if m.get("battle") != null and not seen.has(int(m.to)):
				seen[int(m.to)] = true
				odds.append("%s: sea battle %d vs %d, %d%% to win" % [data.sea_name(int(m.to)), int(m.battle.attackers), int(m.battle.defenders), roundi(float(m.battle.p_win) * 100)])
			elif int(m.get("sinks", 0)) > 0 and not seen.has(int(m.to)):
				seen[int(m.to)] = true
				odds.append("%s: sinks %d transport(s)" % [data.sea_name(int(m.to)), int(m.sinks)])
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
		h.text = "Load from %s:" % data.territory_name(sel_load)
		prompt_box.add_child(h)
		_count_row(1, maxi(1, total), maxi(1, total), "Load", func(n): queue_load(sel_load, n))
	elif sel_land >= 0:
		var h := Label.new()
		var landing = null
		for sh in sel:
			for u in sh.get("unload", []):
				if int(u.to) == sel_land and u.get("landing") != null:
					landing = u.landing
		if landing != null:
			h.text = "Land on %s: %d vs %d, %d%% to conquer, expect %.1f to survive." % [data.territory_name(sel_land),
				int(landing.attackers), int(landing.defenders), roundi(float(landing.p_win) * 100), float(landing.expected_left)]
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
		sel_ships = []
		sel_land = -1
		sel_load = -1
		_rebuild_prompt()))


## Select own ships in a sea (or the build sea in reinforce). Also called by tests.
func click_sea(z: int) -> void:
	if not can_act() or z < 0:
		return
	var phase := str(prompt.phase)
	if phase in ["reinforce", "place_after_trade"]:
		if not _build_zone(z).is_empty():
			sel_zone = z
			_rebuild_prompt()
		return
	if phase != "attack":
		return
	if sel_zone >= 0 and z != sel_zone:
		# A move target for the group: every selected ship that can sail there.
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
	sel_ships = []
	for sh in ships:
		sel_ships.append(int(sh.ship))
	sel_from = -1
	sel_to = -1
	sel_land = -1
	sel_load = -1
	_rebuild_prompt()


## With a group selected, a territory click loads or unloads; returns true if it was naval.
func _group_click(t: int) -> bool:
	if sel_zone < 0:
		return false
	for sh in _selected():
		if (sh.get("load", []) as Array).any(func(l): return int(l.from) == t):
			sel_load = t
			sel_land = -1
			_rebuild_prompt()
			return true
		if (sh.get("unload", []) as Array).any(func(u): return int(u.to) == t):
			sel_land = t
			sel_load = -1
			_rebuild_prompt()
			return true
	return false


## Load n armies from t onto the selected transports, filling them in order.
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


## Unload (or land) every selected transport that can reach t.
func queue_unload(t: int) -> void:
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
				if tt.attack:
					sel_to = t
					_rebuild_prompt()
				else:
					act({"kind": "march_army", "marshal": sel_army, "to": t})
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
	sheet.autowrap_mode = TextServer.AUTOWRAP_WORD
	prompt_box.add_child(sheet)
	if sel_to < 0:
		prompt_hint.text = "Click a green territory to march, a red one to attack. Esc deselects."
		var lines := PackedStringArray()
		for t in m.to:
			if t.attack:
				lines.append("⚔ %s: %d%% (%d vs %d)" % [data.territory_name(int(t.to)), roundi(float(t.odds.p_win) * 100),
					_sum(t.odds.attackers), _sum(t.odds.defenders)])
			else:
				lines.append("→ %s%s" % [data.territory_name(int(t.to)), " (−%d attrition)" % int(t.attrition) if int(t.get("attrition", 0)) > 0 else ""])
		var l := Label.new()
		l.text = "\n".join(lines)
		l.add_theme_font_size_override("font_size", 13)
		prompt_box.add_child(l)
	else:
		var target := {}
		for t in m.to:
			if int(t.to) == sel_to:
				target = t
		var o: Dictionary = target.get("odds", {})
		prompt_hint.text = "Attack %s with %s: %d%% to win if every army in reach joins.\nYours %s vs theirs %s." % [
			data.territory_name(sel_to), marshal_name(sel_army), roundi(float(o.get("p_win", 0.0)) * 100),
			kinds_text(o.get("attackers")), kinds_text(o.get("defenders"))]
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
		_rebuild_prompt()))


static func _sum(k) -> int:
	return int(k[0]) + int(k[1]) + int(k[2]) if k != null else 0


## Battle and join phases: both sides, the odds, the last round's result, and the choices.
func _prompt_battle(p: Dictionary) -> void:
	var b = p.get("battle")
	if b == null:
		prompt_hint.text = "Waiting for the battle."
		return
	var att := PackedStringArray()
	for a in b.attackers:
		att.append("%s %d" % [marshal_name(int(a.marshal)), int(a.units)])
	var dfn := PackedStringArray()
	for d in b.defenders:
		dfn.append("%s %d" % [marshal_name(int(d.marshal)), int(d.units)])
	var who: String = names[int(b.defender)] if int(b.defender) < names.size() else "?"
	prompt_hint.text = "Battle for %s against %s%s.\nAttackers: %s (%s)\nDefenders: %s (%s)\nP(win if fought to the end): %d%%" % [
		data.territory_name(int(b.to)), who, " · round %d" % int(b.rounds) if int(b.rounds) > 0 else "",
		", ".join(att), kinds_text(b.attacker_kinds), ", ".join(dfn) if not dfn.is_empty() else "garrison",
		kinds_text(b.defender_kinds), roundi(float(b.p_win) * 100)]
	if shown > 0:
		var last := Label.new()
		last.text = "Last: " + str(session.line(shown).text)
		last.autowrap_mode = TextServer.AUTOWRAP_WORD
		last.add_theme_font_size_override("font_size", 13)
		last.add_theme_color_override("font_color", Color(0.75, 0.75, 0.72))
		prompt_box.add_child(last)
	if str(p.phase) == "join":
		for j in b.get("join", []):
			var jb := Button.new()
			var id := int(j.marshal)
			jb.text = "Join with %s (%d from %s)" % [marshal_name(id), int(j.units), data.territory_name(int(j.territory))]
			jb.pressed.connect(func(): act({"kind": "join_battle", "marshal": id}))
			prompt_box.add_child(jb)
		var go := Button.new()
		go.name = "Confirm"
		go.text = "Fight (Enter)"
		go.pressed.connect(func(): act({"kind": "continue_battle"}))
		prompt_box.add_child(go)
	else:
		var row := HBoxContainer.new()
		prompt_box.add_child(row)
		var on := Button.new()
		on.name = "Confirm"
		on.text = "Press on (Enter)"
		on.pressed.connect(func(): act({"kind": "continue_battle"}))
		row.add_child(on)
		if b.get("can_retreat", false):
			var rt := Button.new()
			rt.text = "Retreat"
			rt.pressed.connect(func(): act({"kind": "retreat_battle"}))
			row.add_child(rt)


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
			b.text = "%s (max %d)" % [kind.capitalize(), mx]
			b.pressed.connect(func(): act({"kind": "raise", "territory": sel_from, "unit": kind, "count": clampi(int(place_count.value), 1, mx)}))
			brow.add_child(b)
	brow.add_child(_cancel_button())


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
		rt.custom_minimum_size = Vector2(720, 520)
		rt.bbcode_enabled = false
		var text := ""
		for f in ["docs/rules-napoleonic.md", "docs/rules-naval.md"]:
			var t := FileAccess.get_file_as_string(root_dir.path_join(f))
			if t != "":
				text += t + "\n\n"
		rt.text = text if text != "" else "Rules files not found under " + root_dir
		rules_dialog.add_child(rt)
		add_child(rules_dialog)
	rules_dialog.popup_centered()


## A territory was clicked (also called by tests).
func click_territory(t: int, shift := false) -> void:
	if not can_act() or t < 0:
		return
	var phase := str(prompt.phase)
	if phase == "attack" and _group_click(t):
		return
	if phase in ["reinforce", "place_after_trade"] and sel_zone >= 0:
		sel_zone = -1
	if phase == "attack" and _army_click(t):
		return
	match phase:
		"setup_place", "reinforce", "place_after_trade":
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
			var n := 1 if shift or place_count == null else int(place_count.value)
			var cap := int(pl.max)
			if (pl.get("away", []) as Array).has(t):
				cap = int(pl.max) / maxi(1, int(pl.get("away_factor", 1)))
			act({"kind": "place", "territory": t, "count": clampi(n, 1, maxi(1, cap))})
		"attack":
			if sel_from >= 0 and (_attack_from(sel_from).get("to", []) as Array).has(t):
				sel_to = t
			elif not _attack_from(t).is_empty():
				sel_from = t
				sel_to = -1
				sel_zone = -1
			else:
				return
			_rebuild_prompt()
		"fortify":
			if sel_from >= 0 and (_fortify_from(sel_from).get("to", []) as Array).has(t):
				sel_to = t
			elif not _fortify_from(t).is_empty():
				sel_from = t
				sel_to = -1
			else:
				return
			_rebuild_prompt()


func cancel() -> void:
	if sel_army >= 0:
		if sel_to >= 0:
			sel_to = -1
		else:
			sel_army = -1
	elif sel_land >= 0 or sel_load >= 0:
		sel_land = -1
		sel_load = -1
	elif sel_zone >= 0:
		sel_zone = -1
		sel_ships = []
	elif sel_to >= 0:
		sel_to = -1
	else:
		sel_from = -1
	if can_act():
		_rebuild_prompt()


func end_phase() -> void:
	if not can_act():
		return
	var ce = prompt.get("can_end")
	if ce != null:
		act({"kind": ce})


func confirm() -> void:
	var b := prompt_box.find_child("Confirm", true, false)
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
		var z := data.sea_at(mp, 20.0 / camera.zoom.x)
		if z >= 0:
			click_sea(z)
			return
	var t := data.territory_at(mp)
	click_territory(t, Input.is_key_pressed(KEY_SHIFT))


func _unhandled_input(event: InputEvent) -> void:
	if not is_instance_valid(camera) or not camera.is_inside_tree() or is_queued_for_deletion():
		return
	if camera.handle(event):
		return
	if not (event is InputEventKey and event.pressed):
		return
	match (event as InputEventKey).keycode:
		KEY_E:
			end_phase()
		KEY_ESCAPE:
			cancel()
		KEY_ENTER, KEY_KP_ENTER:
			confirm()
		KEY_S:
			skipping = true
		KEY_T:
			view.trail.visible_trail = not view.trail.visible_trail
			view.trail.queue_redraw()
		KEY_G:
			set_forage(not forage_on)
		KEY_H:
			show_rules()
		KEY_F:
			camera.fit()
		_:
			return
	get_viewport().set_input_as_handled()


func _hover(screen_pos: Vector2) -> void:
	if data == null or state.is_empty():
		return
	var mp := camera.screen_to_map(screen_pos)
	var t := data.territory_at(mp)
	view.set_hovered(t)
	var z := data.sea_at(mp, 20.0 / camera.zoom.x) if data.sea_count() > 0 else -1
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
	var o: int = state.owner[t]
	var lines := PackedStringArray()
	lines.append(data.territory_name(t))
	lines.append("%s (+%d)" % [data.region_name(data.territory_region(t)), data.region_bonus(data.territory_region(t))])
	var army := "%d armies" % state.armies[t]
	var cav: PackedInt32Array = state.cavalry
	if not cav.is_empty():
		army += " (%di %dc %da)" % [state.armies[t] - cav[t] - state.artillery[t], cav[t], state.artillery[t]]
	lines.append("%s · %s" % [army, names[o] if o < names.size() else "?"])
	var mn := view.badges.marshal_names(t)
	if not mn.is_empty():
		lines.append(("Army: " if mn.size() == 1 else "Armies: ") + ", ".join(mn))
	if _cities.has(t):
		lines.append("Victory city: %s (1 VP)" % _cities[t])
	if forage_on and t < _forage.size():
		lines.append("Forage: feeds %d" % _forage[t])
	tooltip_text.text = "\n".join(lines)
	tooltip.reset_size()
	var p := screen_pos + Vector2(14, 14)
	var vs := get_viewport_rect().size
	p.x = minf(p.x, vs.x - PANEL_W - tooltip.size.x - 4)
	p.y = minf(p.y, vs.y - tooltip.size.y - 4)
	tooltip.position = p
	tooltip.visible = true


# ------------------------------------------------------------------------- UI


func _build_legend() -> void:
	_clear(legend)
	_legend_rows.clear()
	var heads := ["", "Player", "Terr", "Armies", "Cards"]
	if _has_vp:
		heads.append("VP")
	legend.columns = heads.size()
	for head in heads:
		var l := _cell(head, head != "Player" and head != "")
		l.add_theme_color_override("font_color", Color(0.7, 0.7, 0.68))
		legend.add_child(l)
	for s in session.player_count():
		var sw := ColorRect.new()
		sw.color = seat_colour(s)
		sw.custom_minimum_size = Vector2(14, 14)
		sw.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		legend.add_child(sw)
		var nl := _cell(names[s], false)
		nl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		nl.clip_text = true
		legend.add_child(nl)
		var row: Array[Control] = [sw, nl]
		for k in (4 if _has_vp else 3):
			var l := _cell("", true)
			legend.add_child(l)
			row.append(l)
		_legend_rows.append(row)


func _update_legend() -> void:
	for s in _legend_rows.size():
		var row: Array[Control] = _legend_rows[s]
		var alive: bool = (state.alive as Array)[s]
		var cur: bool = s == int(state.current) and not state.game_over
		(row[1] as Label).text = ("▶ " if cur else "") + (row[1] as Label).text.trim_prefix("▶ ")
		(row[2] as Label).text = str(state.territories[s])
		(row[3] as Label).text = str(state.army_totals[s])
		(row[4] as Label).text = str(state.cards[s])
		if row.size() > 5:
			(row[5] as Label).text = str(state.vp[s])
		# Seats with nothing on the board (scenario rebels before they rise) are hidden.
		var present: bool = int(state.territories[s]) > 0 or int(state.army_totals[s]) > 0 or is_human(s)
		for c in row:
			c.modulate = Color(1, 1, 1, 1.0 if alive else 0.4)
			c.visible = present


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
	row.add_child(_button("New game", func():
		abandon()
		get_tree().change_scene_to_file("res://scenes/new_game.tscn"), "Abandon this game and set up a new one"))
	row.add_child(_button("Replays", func():
		abandon()
		get_tree().change_scene_to_file("res://scenes/replay.tscn")))
	row.add_child(_button("Fit (F)", func(): camera.fit()))
	speed_pick = OptionButton.new()
	for sp in SPEEDS:
		speed_pick.add_item(sp[0])
	speed_pick.select(speed)
	speed_pick.focus_mode = Control.FOCUS_NONE
	speed_pick.tooltip_text = "How fast AI moves play back"
	speed_pick.item_selected.connect(set_speed)
	row.add_child(speed_pick)
	skip_btn = _button("Skip to my turn (S)", func(): skipping = true)
	row.add_child(skip_btn)
	row.add_child(_button("Forage (G)", func(): set_forage(not forage_on), "Armies each territory can feed (Napoleonic rules)"))
	row.add_child(_button("Rules (H)", show_rules))
	status = Label.new()
	status.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	status.clip_text = true
	row.add_child(status)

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
	legend = GridContainer.new()
	col.add_child(legend)
	col.add_child(HSeparator.new())
	prompt_title = Label.new()
	prompt_title.add_theme_font_size_override("font_size", 17)
	col.add_child(prompt_title)
	prompt_hint = Label.new()
	prompt_hint.autowrap_mode = TextServer.AUTOWRAP_WORD
	prompt_hint.add_theme_color_override("font_color", Color(0.82, 0.82, 0.8))
	col.add_child(prompt_hint)
	prompt_box = VBoxContainer.new()
	col.add_child(prompt_box)
	end_btn = Button.new()
	end_btn.visible = false
	end_btn.focus_mode = Control.FOCUS_NONE
	end_btn.pressed.connect(end_phase)
	col.add_child(end_btn)
	error_label = Label.new()
	error_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	error_label.add_theme_color_override("font_color", Color("#e86a5a"))
	col.add_child(error_label)
	hand_box = VBoxContainer.new()
	col.add_child(hand_box)
	col.add_child(HSeparator.new())
	log_list = ItemList.new()
	log_list.size_flags_vertical = Control.SIZE_EXPAND_FILL
	log_list.add_theme_font_size_override("font_size", 13)
	log_list.focus_mode = Control.FOCUS_NONE
	col.add_child(log_list)

	var bottom := PanelContainer.new()
	bottom.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_WIDE)
	bottom.offset_top = -BOTTOM_H
	ui.add_child(bottom)
	line_label = Label.new()
	line_label.clip_text = true
	bottom.add_child(line_label)

	result_box = PanelContainer.new()
	result_box.visible = false
	result_box.set_anchors_and_offsets_preset(Control.PRESET_CENTER_TOP)
	result_box.offset_top = TOP_H + 12
	ui.add_child(result_box)
	var rcol := VBoxContainer.new()
	result_box.add_child(rcol)
	result_label = Label.new()
	result_label.add_theme_font_size_override("font_size", 18)
	rcol.add_child(result_label)
	var rrow := HBoxContainer.new()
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
	(cover as ColorRect).color = Color("#232321")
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
	cover_btn = Button.new()
	cover_btn.pressed.connect(start_turn)
	ccol.add_child(cover_btn)
