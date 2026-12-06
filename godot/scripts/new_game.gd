## New-game screen: Napoleonic Europe 1805. Game length (short, middle, total domination), the
## nation you play, each other major's AI (or a second human for hot seat), the AI difficulty
## and an optional seed. Nations show their scenario difficulty and blurb when the scenario
## data has them (`difficulty`, `blurb`; absent: nothing shown). Starts the play scene with a
## GameSession request (`Europe.request`). Command line (after `--`): --new-game.
extends Control

const PlayScript := preload("res://scripts/play.gd")
## The AI presets offered (GameSession.options().presets ids), in this order; the first is the
## default opponent. The rest of the arena's agents stay available from the command line.
const AI_PRESETS := ["mcts-fast", "greedy", "wolf", "mcts"]
const DIFFICULTY_NAMES := {"off": "Off (plain agents)", "easy": "Easy", "normal": "Normal", "hard": "Hard (unbiased)", "expert": "Expert"}
const DEFAULT_DIFFICULTY := "normal"

var root_dir := ""
var options := {}
var nations: Array = []
var presets: Array = []
var difficulties: Array = []
var length_pick: OptionButton
var length_info: Label
var nation_pick: OptionButton
var difficulty_pick: OptionButton
var seed_edit: LineEdit
var seats_box: VBoxContainer
var error_label: Label
var hot_seat_label: Label
var start_btn: Button
## Per nation: {nation, type_pick, name_edit, preset_pick, difficulty (Label or null), blurb (Label or null)}
var seat_rows: Array = []


func _ready() -> void:
	root_dir = Paths.repo_root()
	options = GameSession.options(root_dir)
	nations = Europe.nations(options)
	var all: Array = options.get("presets", [])
	for id in AI_PRESETS:
		for p in all:
			if str(p.id) == id:
				presets.append(p)
	if presets.is_empty():
		presets = all
	difficulties = options.get("difficulties", ["off"])
	_build()
	_rebuild_seats()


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
	col.custom_minimum_size = Vector2(860, 0)
	pad.add_child(col)
	var title := Label.new()
	title.text = "New game: Napoleonic Europe 1805"
	title.add_theme_font_size_override("font_size", 26)
	title.add_theme_color_override("font_color", Color("#f2c46b"))
	col.add_child(title)

	var grid := GridContainer.new()
	grid.columns = 2
	grid.add_theme_constant_override("h_separation", 12)
	col.add_child(grid)
	length_pick = OptionButton.new()
	for l in Europe.LENGTHS:
		length_pick.add_item(l[0])
	length_pick.select(Europe.DEFAULT_LENGTH)
	length_pick.item_selected.connect(func(_i): _length_changed())
	_field(grid, "Game length", length_pick)
	length_info = Label.new()
	length_info.add_theme_color_override("font_color", Color(0.7, 0.7, 0.68))
	_field(grid, "", length_info)
	nation_pick = OptionButton.new()
	for n in nations:
		nation_pick.add_item(str(n.nation))
	nation_pick.tooltip_text = "Your nation; every other major is an AI (make more nations Human below for hot seat)"
	nation_pick.item_selected.connect(play_as)
	_field(grid, "Play as", nation_pick)
	difficulty_pick = OptionButton.new()
	for d in difficulties:
		difficulty_pick.add_item(DIFFICULTY_NAMES.get(str(d), str(d)))
		if str(d) == DEFAULT_DIFFICULTY:
			difficulty_pick.select(difficulty_pick.item_count - 1)
	difficulty_pick.tooltip_text = "How the AIs treat human players (attitudes and mercy). Hard: unbiased; Expert: they gang up on you; Off: plain agents"
	_field(grid, "AI difficulty", difficulty_pick)
	seed_edit = LineEdit.new()
	seed_edit.placeholder_text = "random"
	seed_edit.tooltip_text = "The same seed and choices give the same game"
	seed_edit.text_changed.connect(func(_t): _validate())
	_field(grid, "Seed", seed_edit)
	_length_changed()

	var sh := Label.new()
	sh.text = "The great powers"
	sh.add_theme_font_size_override("font_size", 18)
	col.add_child(sh)
	seats_box = VBoxContainer.new()
	seats_box.add_theme_constant_override("separation", 6)
	col.add_child(seats_box)
	hot_seat_label = Label.new()
	hot_seat_label.add_theme_color_override("font_color", Color(0.7, 0.7, 0.68))
	hot_seat_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	col.add_child(hot_seat_label)

	error_label = Label.new()
	error_label.add_theme_color_override("font_color", Color("#e86a5a"))
	error_label.autowrap_mode = TextServer.AUTOWRAP_WORD
	col.add_child(error_label)
	var row := HBoxContainer.new()
	col.add_child(row)
	start_btn = Button.new()
	start_btn.text = "Start game"
	start_btn.add_theme_font_size_override("font_size", 18)
	start_btn.pressed.connect(start_game)
	row.add_child(start_btn)
	var back := Button.new()
	back.text = "Main menu"
	back.pressed.connect(func(): get_tree().change_scene_to_file("res://scenes/main.tscn"))
	row.add_child(back)


func _field(grid: GridContainer, label: String, c: Control) -> void:
	var l := Label.new()
	l.text = label
	grid.add_child(l)
	c.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	grid.add_child(c)


func _length_changed() -> void:
	length_info.text = str(Europe.LENGTHS[length_pick.selected][2])


func _nation_colour(i: int) -> Color:
	var c := str(nations[i].get("colour", "")) if i < nations.size() else ""
	return Color.html(c) if Color.html_is_valid(c) else MapView.seat_colour(i)


func _rebuild_seats() -> void:
	for c in seats_box.get_children():
		seats_box.remove_child(c)
		c.queue_free()
	seat_rows.clear()
	for i in nations.size():
		var n: Dictionary = nations[i]
		var box := VBoxContainer.new()
		box.add_theme_constant_override("separation", 0)
		seats_box.add_child(box)
		var row := HBoxContainer.new()
		row.add_theme_constant_override("separation", 8)
		box.add_child(row)
		var sw := ColorRect.new()
		sw.color = _nation_colour(i)
		sw.custom_minimum_size = Vector2(14, 14)
		sw.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		row.add_child(sw)
		var lab := Label.new()
		lab.custom_minimum_size = Vector2(130, 0)
		lab.text = str(n.nation)
		lab.add_theme_font_size_override("font_size", 17)
		lab.add_theme_color_override("font_color", _nation_colour(i).lightened(0.35))
		row.add_child(lab)
		# The scenario's difficulty label, if the data has one (preset round 4).
		var dl: Label = null
		var d := str(n.get("difficulty", ""))
		if d != "":
			dl = Label.new()
			dl.name = "Difficulty"
			dl.text = str(n.get("difficulty_label", d))
			dl.custom_minimum_size = Vector2(80, 0)
			dl.add_theme_color_override("font_color", Europe.DIFFICULTY_COLOURS.get(d, Color(0.8, 0.8, 0.75)))
			dl.tooltip_text = "How hard this nation is to win with"
			dl.mouse_filter = Control.MOUSE_FILTER_PASS
			row.add_child(dl)
		var tp := OptionButton.new()
		tp.add_item("Human")
		tp.add_item("AI")
		row.add_child(tp)
		var ne := LineEdit.new()
		ne.placeholder_text = "Player name"
		ne.custom_minimum_size = Vector2(170, 0)
		row.add_child(ne)
		var pp := OptionButton.new()
		for p in presets:
			pp.add_item(str(p.label))
		pp.custom_minimum_size = Vector2(170, 0)
		row.add_child(pp)
		var bl: Label = null
		if str(n.get("blurb", "")) != "":
			bl = Label.new()
			bl.name = "Blurb"
			bl.text = str(n.blurb)
			bl.autowrap_mode = TextServer.AUTOWRAP_WORD
			bl.custom_minimum_size = Vector2(700, 0)
			bl.add_theme_font_size_override("font_size", 13)
			bl.add_theme_color_override("font_color", Color(0.72, 0.7, 0.64))
			var m := MarginContainer.new()
			m.add_theme_constant_override("margin_left", 22)
			m.add_child(bl)
			box.add_child(m)
			lab.tooltip_text = str(n.blurb)
			lab.mouse_filter = Control.MOUSE_FILTER_PASS
		var r := {"nation": str(n.nation), "type_pick": tp, "name_edit": ne, "preset_pick": pp, "difficulty": dl, "blurb": bl}
		seat_rows.append(r)
		tp.select(0 if i == 0 else 1)
		tp.item_selected.connect(func(_x): _seat_kind_changed(r))
		pp.item_selected.connect(func(_x): _validate())
		_seat_kind_changed(r)
	_validate()


## Play `nation` (an index): that nation human, every other one an AI.
func play_as(nation: int) -> void:
	for i in seat_rows.size():
		var r: Dictionary = seat_rows[i]
		r.type_pick.select(0 if i == nation else 1)
		_seat_kind_changed(r)
	if nation_pick.selected != nation:
		nation_pick.select(nation)


func _seat_kind_changed(r: Dictionary) -> void:
	var human: bool = r.type_pick.selected == 0
	r.name_edit.visible = human
	r.preset_pick.visible = not human
	_validate()


func human_count() -> int:
	var n := 0
	for r in seat_rows:
		if r.type_pick.selected == 0:
			n += 1
	return n


func game_length() -> int:
	return length_pick.selected


## The request for GameSession.start() (Europe.request).
func request() -> Dictionary:
	var seats := []
	for r in seat_rows:
		if r.type_pick.selected == 0:
			seats.append({"type": "human", "name": r.name_edit.text.strip_edges()})
		else:
			var i: int = r.preset_pick.selected
			seats.append({"type": "ai", "spec": str(presets[i].spec) if i >= 0 and i < presets.size() else "greedy"})
	var d := str(difficulties[difficulty_pick.selected]) if difficulty_pick.selected >= 0 and difficulty_pick.selected < difficulties.size() else "off"
	var t := seed_edit.text.strip_edges()
	return Europe.request(seats, game_length(), d, int(t) if t.is_valid_int() else null)


func _validate() -> bool:
	var ok := true
	var problems := PackedStringArray()
	if nations.size() < 2:
		problems.append("The Europe 1805 scenario was not found (%s)." % Europe.MAP)
		ok = false
	if seed_edit and seed_edit.text.strip_edges() != "" and not seed_edit.text.strip_edges().is_valid_int():
		problems.append("Seed: a whole number, or empty for a random one")
		ok = false
	var h := human_count()
	if hot_seat_label:
		if h == 0:
			hot_seat_label.text = "No human player: you will watch the AIs play."
		elif h == 1:
			hot_seat_label.text = "Hot seat: make two or more nations Human to share this screen."
		else:
			hot_seat_label.text = "Hot seat: %d human players take turns at this screen; a cover hides the board between turns." % h
	if error_label:
		error_label.text = "\n".join(problems)
	if start_btn:
		start_btn.disabled = not ok
	return ok


func start_game() -> void:
	if not _validate():
		return
	PlayScript.pending_request = request()
	get_tree().change_scene_to_file("res://scenes/play.tscn")
