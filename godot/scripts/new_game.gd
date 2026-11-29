## New-game screen (M4): map, rules preset, seats (human with a name, or AI from a preset or a
## free arena spec checked live), difficulty, seed. Starts the play scene with the request, in
## the play server's `POST /api/new` shape. Options come from GameSession.options() (Rust).
## Command line (after `--`): --new-game opens this screen.
extends Control

const PlayScript := preload("res://scripts/play.gd")
const RULES := [
	["Standard (fixed card values)", null],
	["Escalating cards (classic)", {"card_bonus": "escalating"}],
	["Napoleonic Europe 1805 (scenario maps)", {"preset": "napoleonic-europe"}],
	["Napoleonic Europe 1805, short", {"preset": "napoleonic-europe-short"}],
	["Custom JSON…", "custom"],
]
const MAX_SEATS := 8

var root_dir := ""
var options := {}
var maps: Array = []
var map_pick: OptionButton
var rules_pick: OptionButton
var rules_text: LineEdit
var difficulty_pick: OptionButton
var seed_edit: LineEdit
var seats_box: VBoxContainer
var seat_count: SpinBox
var error_label: Label
var start_btn: Button
var map_info: Label
## Per seat: {type_pick, name_edit, preset_pick, spec_edit, msg}
var seat_rows: Array = []


func _ready() -> void:
	root_dir = Paths.repo_root()
	options = GameSession.options(root_dir)
	maps = options.get("maps", [])
	_build()
	var pick := 0
	for i in maps.size():
		if str(maps[i].file).ends_with("twin-seas.json"):
			pick = i
	map_pick.select(pick)
	_map_changed(pick)


func _build() -> void:
	var bg := ColorRect.new()
	bg.color = Color("#121a26")
	bg.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(bg)
	var scroll := ScrollContainer.new()
	scroll.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(scroll)
	var pad := MarginContainer.new()
	pad.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	for side in ["left", "right", "top", "bottom"]:
		pad.add_theme_constant_override("margin_" + side, 24)
	scroll.add_child(pad)
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 10)
	col.custom_minimum_size = Vector2(760, 0)
	pad.add_child(col)
	var title := Label.new()
	title.text = "New game"
	title.add_theme_font_size_override("font_size", 26)
	col.add_child(title)

	var grid := GridContainer.new()
	grid.columns = 2
	grid.add_theme_constant_override("h_separation", 12)
	col.add_child(grid)
	map_pick = OptionButton.new()
	for m in maps:
		map_pick.add_item("%s  (%d territories%s)" % [m.name, m.territories, ", seas" if m.naval else ""])
	map_pick.item_selected.connect(_map_changed)
	_field(grid, "Map", map_pick)
	map_info = Label.new()
	map_info.add_theme_color_override("font_color", Color(0.7, 0.7, 0.68))
	_field(grid, "", map_info)
	rules_pick = OptionButton.new()
	for r in RULES:
		rules_pick.add_item(r[0])
	rules_pick.item_selected.connect(func(_i): _rules_changed())
	_field(grid, "Rules", rules_pick)
	rules_text = LineEdit.new()
	rules_text.placeholder_text = '{"max_rounds": 40, "card_bonus": "escalating"}'
	rules_text.visible = false
	rules_text.text_changed.connect(func(_t): _validate())
	_field(grid, "", rules_text)
	difficulty_pick = OptionButton.new()
	for d in options.get("difficulties", ["off"]):
		difficulty_pick.add_item(d)
	difficulty_pick.tooltip_text = "How AIs treat human players (attitudes); off: plain agents"
	_field(grid, "Difficulty", difficulty_pick)
	seed_edit = LineEdit.new()
	seed_edit.placeholder_text = "random"
	_field(grid, "Seed", seed_edit)
	seat_count = SpinBox.new()
	seat_count.min_value = 2
	seat_count.max_value = MAX_SEATS
	seat_count.value = 3
	seat_count.value_changed.connect(func(_v): _rebuild_seats())
	_field(grid, "Players", seat_count)

	var sh := Label.new()
	sh.text = "Seats"
	sh.add_theme_font_size_override("font_size", 18)
	col.add_child(sh)
	seats_box = VBoxContainer.new()
	col.add_child(seats_box)

	error_label = Label.new()
	error_label.add_theme_color_override("font_color", Color("#e86a5a"))
	error_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	col.add_child(error_label)
	var row := HBoxContainer.new()
	col.add_child(row)
	start_btn = Button.new()
	start_btn.text = "Start game"
	start_btn.pressed.connect(start_game)
	row.add_child(start_btn)
	var back := Button.new()
	back.text = "Back to maps"
	back.pressed.connect(func(): get_tree().change_scene_to_file("res://scenes/main.tscn"))
	row.add_child(back)
	var rp := Button.new()
	rp.text = "Replays"
	rp.pressed.connect(func(): get_tree().change_scene_to_file("res://scenes/replay.tscn"))
	row.add_child(rp)


func _field(grid: GridContainer, label: String, c: Control) -> void:
	var l := Label.new()
	l.text = label
	grid.add_child(l)
	c.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	grid.add_child(c)


func selected_map() -> Dictionary:
	return maps[map_pick.selected] if map_pick.selected >= 0 and map_pick.selected < maps.size() else {}


func _scenario() -> Dictionary:
	var m := selected_map()
	var r = RULES[rules_pick.selected][1]
	if r is Dictionary and r.has("preset") and not (m.get("scenarios", []) as Array).is_empty():
		return m.scenarios[0]
	return {}


## The map a scenario preset plays on: Europe with seas if present, else the first scenario map.
func scenario_map_index() -> int:
	var first := -1
	for i in maps.size():
		if not (maps[i].get("scenarios", []) as Array).is_empty():
			if str(maps[i].file).ends_with("europe-naval.json"):
				return i
			if first < 0:
				first = i
	return first


func _map_changed(_i: int) -> void:
	var m := selected_map()
	var sc: Array = m.get("scenarios", [])
	map_info.text = "%d regions%s%s" % [m.get("regions", 0), " · sea zones (naval rules)" if m.get("naval", false) else "",
		" · scenario: " + str(sc[0].name) if not sc.is_empty() else ""]
	# Scenario maps default to their preset; others to the standard rules.
	rules_pick.select(2 if not sc.is_empty() else 0)
	_rules_changed()


func _rules_changed() -> void:
	var r = RULES[rules_pick.selected][1]
	if r is Dictionary and r.has("preset") and (selected_map().get("scenarios", []) as Array).is_empty():
		# A scenario preset picks its map (playtest: Napoleonic rules should select Europe).
		var pick := scenario_map_index()
		if pick >= 0:
			var keep := rules_pick.selected
			map_pick.select(pick)
			_map_changed(pick)
			rules_pick.select(keep)
	rules_text.visible = RULES[rules_pick.selected][1] is String
	var sc := _scenario()
	seat_count.editable = sc.is_empty()
	if not sc.is_empty():
		seat_count.set_value_no_signal(int(sc.majors))
	_rebuild_seats()


func _rebuild_seats() -> void:
	var keep := []
	for r in seat_rows:
		keep.append({"type": r.type_pick.selected, "name": r.name_edit.text, "preset": r.preset_pick.selected, "spec": r.spec_edit.text})
	for c in seats_box.get_children():
		seats_box.remove_child(c)
		c.queue_free()
	seat_rows.clear()
	var sc := _scenario()
	var presets: Array = options.get("presets", [])
	for i in int(seat_count.value):
		var row := HBoxContainer.new()
		seats_box.add_child(row)
		var lab := Label.new()
		lab.custom_minimum_size = Vector2(130, 0)
		lab.text = str(sc.nations[i]) if not sc.is_empty() and i < (sc.nations as Array).size() else "Seat %d" % (i + 1)
		lab.add_theme_color_override("font_color", MapView.seat_colour(i).lightened(0.3))
		row.add_child(lab)
		var tp := OptionButton.new()
		tp.add_item("Human")
		tp.add_item("AI")
		row.add_child(tp)
		var ne := LineEdit.new()
		ne.placeholder_text = "Player %d" % (i + 1)
		ne.custom_minimum_size = Vector2(150, 0)
		row.add_child(ne)
		var pp := OptionButton.new()
		for p in presets:
			pp.add_item(p.label)
		pp.add_item("Custom spec")
		row.add_child(pp)
		var se := LineEdit.new()
		se.custom_minimum_size = Vector2(220, 0)
		se.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		se.placeholder_text = "kind:key=value,…"
		row.add_child(se)
		var msg := Label.new()
		msg.add_theme_color_override("font_color", Color("#e86a5a"))
		row.add_child(msg)
		var r := {"type_pick": tp, "name_edit": ne, "preset_pick": pp, "spec_edit": se, "msg": msg}
		seat_rows.append(r)
		var k: Dictionary = keep[i] if i < keep.size() else {"type": 0 if i == 0 else 1, "name": "", "preset": 0, "spec": ""}
		tp.select(k.type)
		ne.text = k.name
		pp.select(k.preset)
		se.text = k.spec if k.spec != "" else (str(presets[k.preset].spec) if k.preset < presets.size() else "")
		tp.item_selected.connect(func(_x): _seat_kind_changed(r))
		pp.item_selected.connect(func(x):
			if x < presets.size():
				r.spec_edit.text = presets[x].spec
			_validate())
		se.text_changed.connect(func(_t):
			r.preset_pick.select(_preset_of(r.spec_edit.text))
			_validate())
		_seat_kind_changed(r)
	_validate()


func _preset_of(spec: String) -> int:
	var presets: Array = options.get("presets", [])
	for i in presets.size():
		if presets[i].spec == spec.strip_edges():
			return i
	return presets.size()


func _seat_kind_changed(r: Dictionary) -> void:
	var human: bool = r.type_pick.selected == 0
	r.name_edit.visible = human
	r.preset_pick.visible = not human
	r.spec_edit.visible = not human
	_validate()


## The request for GameSession.start(), or {} with the problem in error_label.
func request() -> Dictionary:
	var seats := []
	for i in seat_rows.size():
		var r: Dictionary = seat_rows[i]
		if r.type_pick.selected == 0:
			seats.append({"type": "human", "name": r.name_edit.text.strip_edges()})
		else:
			seats.append({"type": "ai", "spec": r.spec_edit.text.strip_edges()})
	var req := {"map": selected_map().get("file", ""), "seats": seats}
	var rules = RULES[rules_pick.selected][1]
	if rules is String:
		var t := rules_text.text.strip_edges()
		if t != "":
			var parsed = JSON.parse_string(t)
			if not parsed is Dictionary:
				return {}
			req["rules"] = parsed
	elif rules is Dictionary:
		req["rules"] = rules
	var d := difficulty_pick.get_item_text(difficulty_pick.selected) if difficulty_pick.selected >= 0 else "off"
	if d != "off":
		req["difficulty"] = d
	if seed_edit.text.strip_edges().is_valid_int():
		req["seed"] = int(seed_edit.text.strip_edges())
	return req


func _validate() -> bool:
	var ok := true
	var problems := PackedStringArray()
	for i in seat_rows.size():
		var r: Dictionary = seat_rows[i]
		r.msg.text = ""
		if r.type_pick.selected == 1:
			var e := GameSession.validate_spec(r.spec_edit.text.strip_edges())
			if e != "":
				r.msg.text = "✗"
				r.msg.tooltip_text = e
				problems.append("Seat %d: %s" % [i + 1, e])
				ok = false
	var rules = RULES[rules_pick.selected][1]
	if rules is String and rules_text.text.strip_edges() != "":
		var parsed = JSON.parse_string(rules_text.text)
		if not parsed is Dictionary:
			problems.append("Rules: not a JSON object")
			ok = false
		else:
			var e := GameSession.validate_rules(parsed)
			if e != "":
				problems.append("Rules: " + e)
				ok = false
	elif rules is Dictionary:
		var e := GameSession.validate_rules(rules)
		if e != "":
			problems.append("Rules: " + e)
			ok = false
		if rules.has("preset") and _scenario().is_empty():
			problems.append("This preset needs a scenario map (Europe).")
			ok = false
	if seed_edit and seed_edit.text.strip_edges() != "" and not seed_edit.text.strip_edges().is_valid_int():
		problems.append("Seed: a whole number, or empty for a random one")
		ok = false
	if error_label:
		error_label.text = "\n".join(problems)
	if start_btn:
		start_btn.disabled = not ok
	return ok


func start_game() -> void:
	if not _validate():
		return
	var req := request()
	if req.is_empty():
		error_label.text = "Rules: not a JSON object"
		return
	PlayScript.pending_request = req
	get_tree().change_scene_to_file("res://scenes/play.tscn")
