## Big news, Total War style (playtest 3): a faction defeated, a new rebel faction risen (a
## revolt or an uprising), a treaty signed or broken, a reform, a great city fallen. Each pushes
## an item onto a stack at the left edge of the map; a click opens the full story (a short
## period-flavoured dispatch), a right-click dismisses it. Used by the play scene and the replay
## viewer: the play scene `feed(line, k)`s each line shown (in order); the viewer feeds them all
## when a log opens and moves `set_upto(position)`.
class_name NewsStack
extends Control

const MAX_SHOWN := 6
const ITEM_W := 250.0
const GLYPHS := {"defeated": "☠", "faction": "⚑", "treaty": "✒", "broken": "✂", "reform": "⚙", "city": "♜", "rookie": "★"}
const DEALS := {"peace": "peace and friendship: neither shall attack the other",
	"access": "military access: their armies may cross each other's lands", "trade": "commerce"}

## Names and colours: nation(seat) -> String, terr(t) -> String, colour(seat) -> Color.
var nation: Callable
var terr: Callable
var colour: Callable
var cities := {}  ## territory -> victory city name
var minors := {}  ## seat -> true
var alive := {}  ## seat -> true, kept from the events fed (for "new faction")
var items: Array = []  ## every news item so far: {key, kind, headline, story, round, seat, k}
var dismissed := {}  ## key -> true
## Replay: only items of lines up to this position show (-1: all). The viewer feeds every line
## once when a log opens, then moves this with the position.
var upto := -1
var box: VBoxContainer
var story_panel: PanelContainer
var story_title: Label
var story_meta: Label
var story_text: Label
var story_index := -1


func _init() -> void:
	set_anchors_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	box = VBoxContainer.new()
	box.position = Vector2(10, 52)
	box.add_theme_constant_override("separation", 6)
	box.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(box)
	# Story window, centred.
	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	center.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(center)
	story_panel = PanelContainer.new()
	story_panel.visible = false
	story_panel.custom_minimum_size = Vector2(520, 0)
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color("#efe4c8")
	sb.border_color = Color("#6b4a1b")
	sb.set_border_width_all(3)
	sb.set_corner_radius_all(6)
	sb.set_content_margin_all(18)
	story_panel.add_theme_stylebox_override("panel", sb)
	center.add_child(story_panel)
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 8)
	story_panel.add_child(col)
	story_meta = Label.new()
	story_meta.add_theme_font_size_override("font_size", 12)
	story_meta.add_theme_color_override("font_color", Color("#6b4a1b"))
	col.add_child(story_meta)
	story_title = Label.new()
	story_title.add_theme_font_size_override("font_size", 24)
	story_title.add_theme_color_override("font_color", Color("#2b1d0e"))
	story_title.autowrap_mode = TextServer.AUTOWRAP_WORD
	col.add_child(story_title)
	var rule := ColorRect.new()
	rule.color = Color("#6b4a1b")
	rule.custom_minimum_size = Vector2(0, 2)
	col.add_child(rule)
	story_text = Label.new()
	story_text.add_theme_font_size_override("font_size", 15)
	story_text.add_theme_color_override("font_color", Color("#2b1d0e"))
	story_text.autowrap_mode = TextServer.AUTOWRAP_WORD
	story_text.custom_minimum_size = Vector2(480, 0)
	col.add_child(story_text)
	var row := HBoxContainer.new()
	row.alignment = BoxContainer.ALIGNMENT_END
	col.add_child(row)
	var dismiss := Button.new()
	dismiss.text = "Dismiss"
	dismiss.name = "Dismiss"
	dismiss.pressed.connect(func():
		if story_index >= 0:
			dismiss_item(story_index)
		close_story())
	row.add_child(dismiss)
	var close := Button.new()
	close.text = "Close"
	close.name = "Close"
	close.pressed.connect(close_story)
	row.add_child(close)


## Seats alive at the start (the setup position's `alive`).
func reset(alive_at_start) -> void:
	items = []
	dismissed = {}
	alive = {}
	for s in (alive_at_start as Array).size():
		if bool(alive_at_start[s]):
			alive[s] = true
	close_story()
	_refresh()


## News from one line (and keep `alive` in step). Returns the items added.
func feed(l: Dictionary, k: int, show := true) -> Array:
	var added := news_from_line(l, k)
	items.append_array(added)
	if show and not added.is_empty():
		_refresh()
	return added


func _name(s) -> String:
	return str(nation.call(int(s))) if nation.is_valid() else "Player %d" % int(s)


func _terr(t) -> String:
	return str(terr.call(int(t))) if terr.is_valid() else "#%d" % int(t)


func news_from_line(l: Dictionary, k: int) -> Array:
	var out := []
	var rnd := int(l.get("round", 0))
	for e in l.get("events", []):
		var kind := str(e.get("kind", ""))
		match kind:
			"eliminated":
				var v := int(e.player)
				alive.erase(v)
				if minors.has(v):
					continue
				var by := _name(e.get("by", -1)) if e.get("by") != null else "its enemies"
				out.append(_item("defeated", "%s is defeated" % _name(v),
					"Couriers bring word that the last strongholds of %s have fallen to %s. Its ministers have fled, its regiments are scattered, and the chancelleries of Europe hasten to redraw their maps." % [_name(v), by],
					rnd, int(e.get("by", v)) if e.get("by") != null else v, k))
			"revolt", "uprising":
				if kind == "uprising" and not bool(e.get("taken", false)):
					continue
				var reb := int(e.rebels)
				var fresh := not alive.has(reb)
				alive[reb] = true
				if fresh:
					out.append(_item("faction", "%s rise in %s" % [_name(reb), _terr(e.territory)],
						"Unrest has boiled over in %s. Townsmen and peasants have taken up arms against %s, driven out its garrison and proclaimed themselves %s. Whether this new power endures will depend on who comes to its aid, or to crush it." % [_terr(e.territory), _name(e.player), _name(reb)],
						rnd, reb, k))
			"marshal_rookie":
				# Rules round 3: a killed marshal's army gets a new commander (no levels).
				var who := str(e.get("name", "A new marshal"))
				out.append(_item("rookie", "%s returns as a rookie" % who,
					"With its marshal fallen, %s has given the command of his army to %s, a young officer of promise but no great battles behind him. Time will tell whether he is equal to it." % [_name(e.player), who],
					rnd, int(e.player), k))
			"liberated":
				alive[int(e.player)] = true
			"offer_answered":
				if not bool(e.get("accepted", false)):
					continue
				var a := _name(e.from)
				var b := _name(e.player)
				var deal := str(e.get("deal", "peace"))
				var pay := int(e.get("payment", 0))
				out.append(_item("treaty", "%s and %s sign a treaty" % [a, b],
					"Before the assembled ambassadors, the plenipotentiaries of %s and %s have set their seals to a treaty of %s, to hold through round %d.%s Observers wonder against whom it is aimed." % [a, b, DEALS.get(deal, deal),
						int(e.get("until", rnd)), (" %s pays %d to seal the bargain." % [a, pay]) if pay > 0 else ""],
					rnd, int(e.from), k))
			"treaty_broken":
				var p := _name(e.player)
				var w := _name(e.with)
				out.append(_item("broken", "%s breaks its treaty with %s" % [p, w],
					"To the dismay of every court in Europe, %s has torn up its treaty with %s. Its word will be worth less from now on, and at home the people grow restless." % [p, w],
					rnd, int(e.player), k))
			"reformed":
				if bool(e.get("failed", false)):
					continue
				var p := _name(e.player)
				var r := str(e.get("reform", ""))
				var story := "After long debate, %s has carried a sweeping reform of its administration and its army." % p
				if r == "decay":
					story = "%s has at last reformed its tired institutions, ending years of decline. Its rivals take note." % p
				elif r == "defeat":
					story = "In the shadow of defeat, %s reorganises its army from top to bottom and calls out the militia%s." % [p,
						" (%d new units)" % int(e.militia) if int(e.get("militia", 0)) > 0 else ""]
				out.append(_item("reform", "%s reforms" % p, story, rnd, int(e.player), k))
			"conquered", "landed":
				if kind == "landed" and not bool(e.get("conquered", false)):
					continue
				var t := int(e.get("to", -1))
				var prev := int(e.get("previous_owner", -1))
				if not cities.has(t) or prev < 0 or minors.has(prev):
					continue
				var p := int(e.get("player", l.get("player", -1)))
				out.append(_item("city", "%s falls to %s" % [cities[t], _name(p)],
					"The colours of %s now fly over %s. The loss of %s's great city is felt across the continent, and %s gains a victory point." % [_name(p), cities[t], _name(prev), _name(p)],
					rnd, p, k))
	return out


func _item(kind: String, headline: String, story: String, rnd: int, seat: int, k: int) -> Dictionary:
	return {"key": "%d:%s:%s" % [k, kind, headline], "kind": kind, "headline": headline, "story": story, "round": rnd, "seat": seat, "k": k}


## Items on the stack (newest first), without the dismissed ones.
func shown_items() -> Array:
	var out := []
	for i in range(items.size() - 1, -1, -1):
		if not dismissed.has(items[i].key) and (upto < 0 or int(items[i].k) <= upto):
			out.append(i)
	return out


func set_upto(p: int) -> void:
	if p == upto:
		return
	upto = p
	if story_index >= 0 and int(items[story_index].k) > p:
		close_story()
	_refresh()


func dismiss_item(i: int) -> void:
	if i >= 0 and i < items.size():
		dismissed[items[i].key] = true
	_refresh()


func open_story(i: int) -> void:
	if i < 0 or i >= items.size():
		return
	var it: Dictionary = items[i]
	story_index = i
	story_meta.text = "%s  DISPATCH%s" % [GLYPHS.get(it.kind, "•"), "  ·  Round %d" % int(it.round) if int(it.round) > 0 else ""]
	story_title.text = str(it.headline)
	story_text.text = str(it.story)
	story_panel.visible = true


func close_story() -> void:
	story_panel.visible = false
	story_index = -1


func _refresh() -> void:
	for c in box.get_children():
		box.remove_child(c)
		c.queue_free()
	var idx := shown_items()
	for n in mini(idx.size(), MAX_SHOWN):
		box.add_child(_card(idx[n]))
	if idx.size() > MAX_SHOWN:
		var more := Label.new()
		more.text = "+%d older" % (idx.size() - MAX_SHOWN)
		more.add_theme_font_size_override("font_size", 11)
		more.add_theme_color_override("font_color", Color(0.85, 0.82, 0.72))
		box.add_child(more)


func _card(i: int) -> Control:
	var it: Dictionary = items[i]
	var p := PanelContainer.new()
	p.name = "News%d" % i
	p.custom_minimum_size = Vector2(ITEM_W, 0)
	p.mouse_filter = Control.MOUSE_FILTER_STOP
	p.tooltip_text = "Click for the story · right-click to dismiss"
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color("#efe4c8")
	var c: Color = colour.call(int(it.seat)) if colour.is_valid() and int(it.seat) >= 0 else Color("#6b4a1b")
	sb.border_color = c
	sb.border_width_left = 6
	sb.border_width_top = 1
	sb.border_width_bottom = 1
	sb.border_width_right = 1
	sb.set_corner_radius_all(3)
	sb.content_margin_left = 10
	sb.content_margin_right = 8
	sb.content_margin_top = 4
	sb.content_margin_bottom = 4
	p.add_theme_stylebox_override("panel", sb)
	var row := HBoxContainer.new()
	row.mouse_filter = Control.MOUSE_FILTER_IGNORE
	p.add_child(row)
	var g := Label.new()
	g.text = GLYPHS.get(it.kind, "•")
	g.add_theme_font_size_override("font_size", 20)
	g.add_theme_color_override("font_color", Color("#4a3312"))
	g.mouse_filter = Control.MOUSE_FILTER_IGNORE
	row.add_child(g)
	var l := Label.new()
	l.text = str(it.headline) + ("\nRound %d" % int(it.round) if int(it.round) > 0 else "")
	l.autowrap_mode = TextServer.AUTOWRAP_WORD
	l.custom_minimum_size = Vector2(ITEM_W - 50, 0)
	l.add_theme_font_size_override("font_size", 13)
	l.add_theme_color_override("font_color", Color("#2b1d0e"))
	l.mouse_filter = Control.MOUSE_FILTER_IGNORE
	row.add_child(l)
	p.gui_input.connect(func(ev: InputEvent):
		if ev is InputEventMouseButton and ev.pressed:
			if ev.button_index == MOUSE_BUTTON_LEFT:
				open_story(i)
			elif ev.button_index == MOUSE_BUTTON_RIGHT:
				dismiss_item(i)
			p.accept_event())
	return p
