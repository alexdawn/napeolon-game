## The diplomacy screen of the play scene (D): the major powers with their friendliness,
## treaties, military access and unrest, and per power the diplomacy actions the prompt allows
## now: propose peace or access (rounds, optional payment), pay a subsidy, break a treaty (with
## its cost and a confirmation). Driven by the prompt's `diplomacy` block (`play::prompt`), so
## it shows only what the rules offer; outside the human's turn (and when watching after a
## surrender) it shows that seat's block rebuilt from the game now
## (`GameSession.diplomacy_for`), read-only.
class_name DiplomacyView
extends ColorRect

const DEALS := {"peace": "Peace (no attacks)", "access": "Military access", "trade": "Trade"}
const DEAL_TIPS := {
	"peace": "Neither side may attack, march into or land on the other's land while it holds.",
	"access": "Peace, and each side's armies may march through the other's land (two marches; they don't stop there).",
	"trade": "Peace, and each side gains trade income every turn.",
}

var play: Node  ## the play scene
var panel: PanelContainer
var title: Label
var summary: Label
var body: VBoxContainer
var editor: VBoxContainer
var note: Label
## The action being prepared: {mode: "offer" | "subsidy" | "break", seat}; empty: none.
var editing := {}
var last_dip := {}  ## the last `diplomacy` block seen for a human seat
var last_seat := -1


func _init(scene: Node) -> void:
	play = scene
	color = Color(0.03, 0.05, 0.09, 0.6)
	set_anchors_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_STOP
	visible = false
	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(center)
	panel = PanelContainer.new()
	panel.custom_minimum_size = Vector2(760, 0)
	panel.add_theme_stylebox_override("panel", scene._flat(Color("#16202f"), Color("#d9b45a"), 2, 8))
	center.add_child(panel)
	var col := VBoxContainer.new()
	col.add_theme_constant_override("separation", 8)
	panel.add_child(col)
	title = Label.new()
	title.add_theme_font_size_override("font_size", 24)
	title.add_theme_color_override("font_color", Color("#e8c66a"))
	col.add_child(title)
	summary = Label.new()
	summary.autowrap_mode = TextServer.AUTOWRAP_WORD
	summary.add_theme_color_override("font_color", Color("#d9c08a"))
	col.add_child(summary)
	body = VBoxContainer.new()
	col.add_child(body)
	editor = VBoxContainer.new()
	editor.add_theme_constant_override("separation", 6)
	col.add_child(editor)
	note = Label.new()
	note.autowrap_mode = TextServer.AUTOWRAP_WORD
	note.add_theme_font_size_override("font_size", 12)
	note.add_theme_color_override("font_color", Color(0.75, 0.73, 0.66))
	col.add_child(note)
	var row := HBoxContainer.new()
	row.alignment = BoxContainer.ALIGNMENT_END
	col.add_child(row)
	var close := Button.new()
	close.name = "Close"
	close.text = "Close (D / Esc)"
	close.pressed.connect(func(): play.close_diplomacy())
	row.add_child(close)


## Remember the human seat's diplomacy block (called on every prompt).
func remember(prompt) -> void:
	if prompt == null or prompt.get("diplomacy") == null:
		return
	last_dip = prompt.diplomacy
	last_seat = int(prompt.seat)


func live() -> bool:
	return play.can_act() and play.prompt != null and play.prompt.get("diplomacy") != null and str(play.prompt.phase) != "respond"


func open() -> void:
	editing = {}
	visible = true
	refresh()


## Rebuild from the current prompt (or the last one seen, read-only).
func refresh() -> void:
	if not visible:
		return
	var on := live()
	var d: Dictionary = play.prompt.diplomacy if on else last_dip
	var seat := int(play.prompt.seat) if on else last_seat
	if not on and seat >= 0 and play.session != null:
		# Outside that seat's turn (and when watching after a surrender), the stored block is
		# stale: rebuild it from the game now (current friendliness, living powers only).
		var fresh = play.session.diplomacy_for(seat)
		if fresh is Dictionary:
			d = fresh
	var gone := seat >= 0 and seat < (play.state.get("alive", []) as Array).size() and not bool(play.state.alive[seat])
	play._clear(body)
	play._clear(editor)
	var rnd := int(play.state.get("round", 0))
	title.text = "Diplomacy · %s%s" % [play.nation_name(seat) if seat >= 0 else "", " · round %d" % rnd if rnd > 0 else ""]
	if gone:
		summary.text = "%s is out of the game." % play.nation_name(seat)
		note.text = ""
		return
	if d.is_empty():
		summary.text = "No diplomacy in this game (the diplomacy rules are off)."
		note.text = ""
		return
	var parts := PackedStringArray()
	var un = d.get("unrest")
	if un != null:
		parts.append("Your unrest %d (revolt at %d)" % [int(un.level), int(un.threshold)])
	if on and play.prompt.get("pool") != null:
		parts.append("%d points to spend" % int(play.prompt.pool))
	var acc := PackedStringArray()
	for q in d.get("access", []):
		acc.append(play.nation_name(int(q)))
	if not acc.is_empty():
		parts.append("Military access through " + ", ".join(acc))
	if int(d.get("trade_income", 0)) > 0:
		parts.append("Trade +%d a turn" % int(d.trade_income))
	summary.text = " · ".join(parts)
	var grid := GridContainer.new()
	grid.columns = 5
	grid.add_theme_constant_override("h_separation", 14)
	grid.add_theme_constant_override("v_separation", 6)
	body.add_child(grid)
	for h in ["Power", "Toward you", "Treaties with you", "Unrest", ""]:
		var l := _cell(h, 13)
		l.add_theme_color_override("font_color", Color("#b8b2a0"))
		grid.add_child(l)
	for w in d.get("powers", []):
		var q := int(w.seat)
		var nl := _cell(play.nation_name(q), 15)
		nl.add_theme_color_override("font_color", play.seat_colour(q).lightened(0.25))
		grid.add_child(nl)
		var f := float(w.toward_you)
		var rel := _cell(friendliness_text(f) + (" · broke %d" % int(w.betrayals) if int(w.get("betrayals", 0)) > 0 else ""), 13)
		rel.tooltip_text = ("How friendly %s is toward you (%+.2f): its historical relation, less %s for every treaty you broke. "
			+ "The AIs accept offers from about −0.10 up when the deal helps them (or when desperate). You toward them: %+.2f.") % [
			play.nation_name(q), f, "0.15", float(w.from_you)]
		rel.mouse_filter = Control.MOUSE_FILTER_PASS
		grid.add_child(rel)
		grid.add_child(_cell(treaties_text(d, q), 13))
		var wu = w.get("unrest")
		grid.add_child(_cell("%d / %d" % [int(wu.level), int(wu.threshold)] if wu != null else "—", 13))
		var acts := HBoxContainer.new()
		grid.add_child(acts)
		if not on:
			continue
		var opt := _offer_option(d, q)
		if not opt.is_empty():
			acts.add_child(_act_button("Propose…", "Propose", q, "offer", "Offer %s a treaty" % play.nation_name(q)))
		if d.get("subsidy") != null and (d.subsidy.targets as Array).has(q):
			acts.add_child(_act_button("Subsidy…", "Subsidy", q, "subsidy", "Pay %s points (it gets them at the start of its next turn)" % play.nation_name(q)))
		if not _break_option(d, q).is_empty():
			acts.add_child(_act_button("Break…", "Break", q, "break", "Break your treaties with %s (costs unrest and goodwill)" % play.nation_name(q)))
	_fill_editor(d, seat)
	note.text = _phase_note(d, on)


func _phase_note(d: Dictionary, on: bool) -> String:
	if not on:
		return "Offers, subsidies and breaking treaties are made during your turn."
	var phase := str(play.prompt.phase)
	var bits := PackedStringArray()
	if (d.get("offers", []) as Array).is_empty():
		bits.append("Offers: one per power a turn, in placement or the attack phase.")
	if d.get("subsidy") == null:
		bits.append("Subsidies: in placement, from your points.")
	if phase != "attack" and (d.get("treaties", []) as Array).size() > 0:
		bits.append("Treaties can be broken in the attack phase.")
	bits.append("An offer is answered at once; a payment is paid only if it is accepted.")
	return " ".join(bits)


static func friendliness_text(f: float) -> String:
	var word := "neutral"
	if f >= 0.25:
		word = "friendly"
	elif f >= 0.05:
		word = "cordial"
	elif f <= -0.25:
		word = "hostile"
	elif f <= -0.1:
		word = "cool"
	return "%s (%+.2f)" % [word, f]


## "the Peace of Basel: 3 rounds left (through round 6)" for each treaty with q, or "—".
static func treaties_text(d: Dictionary, q: int) -> String:
	var out := PackedStringArray()
	for t in d.get("treaties", []):
		if int(t.partner) != q:
			continue
		var what := str(t.get("name", ""))
		if what == "":
			what = DEALS.get(str(t.kind), str(t.kind)).split(" (")[0]
		var left := int(t.rounds_left)
		out.append("%s: %s (through round %d)" % [what, "last round" if left == 0 else "%d round%s left" % [left, "" if left == 1 else "s"], int(t.until)])
	return "\n".join(out) if not out.is_empty() else "—"


func _offer_option(d: Dictionary, q: int) -> Dictionary:
	for o in d.get("offers", []):
		if int(o.to) == q:
			return o
	return {}


func _break_option(d: Dictionary, q: int) -> Dictionary:
	for b in d.get("breakable", []):
		if int(b.with) == q:
			return b
	return {}


func _cell(text: String, size: int) -> Label:
	var l := Label.new()
	l.text = text
	l.add_theme_font_size_override("font_size", size)
	return l


func _act_button(text: String, node_name: String, q: int, mode: String, tip: String) -> Button:
	var b := Button.new()
	b.name = "%s%d" % [node_name, q]
	b.text = text
	b.tooltip_text = tip
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(func():
		editing = {"mode": mode, "seat": q}
		refresh())
	return b


## The editor for the chosen action, under the table.
func _fill_editor(d: Dictionary, seat: int) -> void:
	if editing.is_empty():
		return
	var q := int(editing.seat)
	var who: String = play.nation_name(q)
	editor.add_child(HSeparator.new())
	match str(editing.mode):
		"offer":
			var o := _offer_option(d, q)
			if o.is_empty():
				editing = {}
				return
			var head := _cell("Offer %s a treaty" % who, 17)
			editor.add_child(head)
			var row := HBoxContainer.new()
			row.add_theme_constant_override("separation", 8)
			editor.add_child(row)
			var deal := OptionButton.new()
			deal.name = "Deal"
			for k in o.deals:
				deal.add_item(DEALS.get(str(k), str(k)))
				deal.set_item_metadata(deal.item_count - 1, str(k))
			row.add_child(deal)
			row.add_child(_cell("for", 14))
			var rounds := SpinBox.new()
			rounds.name = "Rounds"
			rounds.min_value = 1
			rounds.max_value = int(o.max_rounds)
			rounds.value = clampi(int(o.default_rounds), 1, int(o.max_rounds))
			row.add_child(rounds)
			row.add_child(_cell("rounds, paying", 14))
			var pay := SpinBox.new()
			pay.name = "Payment"
			pay.min_value = 0
			pay.max_value = int(o.max_payment)
			pay.value = 0
			pay.editable = int(o.max_payment) > 0
			row.add_child(pay)
			row.add_child(_cell("points", 14))
			var explain := _cell("", 13)
			explain.autowrap_mode = TextServer.AUTOWRAP_WORD
			explain.add_theme_color_override("font_color", Color(0.8, 0.78, 0.7))
			editor.add_child(explain)
			var upd := func():
				var k := str(deal.get_item_metadata(deal.selected))
				var rnd := maxi(1, int(play.state.get("round", 0)))
				explain.text = "%s Through round %d if %s accepts.%s" % [DEAL_TIPS.get(k, ""), rnd + int(rounds.value), who,
					" The %d points (a sweetener) leave your pool only if it is accepted." % int(pay.value) if int(pay.value) > 0 else ""]
			deal.item_selected.connect(func(_i): upd.call())
			rounds.value_changed.connect(func(_v): upd.call())
			pay.value_changed.connect(func(_v): upd.call())
			upd.call()
			var brow := HBoxContainer.new()
			editor.add_child(brow)
			var send := Button.new()
			send.name = "SendOffer"
			send.text = "Send the offer"
			send.pressed.connect(func():
				var a := {"kind": "offer", "to": q, "deal": str(deal.get_item_metadata(deal.selected)), "rounds": int(rounds.value), "payment": int(pay.value)}
				_submit(a))
			brow.add_child(send)
			brow.add_child(_cancel())
		"subsidy":
			var sub = d.get("subsidy")
			if sub == null:
				editing = {}
				return
			editor.add_child(_cell("Pay %s a subsidy" % who, 17))
			var row := HBoxContainer.new()
			row.add_theme_constant_override("separation", 8)
			editor.add_child(row)
			var amt := SpinBox.new()
			amt.name = "Amount"
			amt.min_value = 1
			amt.max_value = int(sub.max)
			amt.value = maxi(1, floori(float(sub.max) / 4.0))
			row.add_child(amt)
			row.add_child(_cell("of %d points (it gets them at the start of its next turn)" % int(sub.max), 13))
			var brow := HBoxContainer.new()
			editor.add_child(brow)
			var b := Button.new()
			b.name = "PaySubsidy"
			b.text = "Pay"
			b.pressed.connect(func(): _submit({"kind": "subsidy", "to": q, "amount": int(amt.value)}))
			brow.add_child(b)
			brow.add_child(_cancel())
		"break":
			var br := _break_option(d, q)
			if br.is_empty():
				editing = {}
				return
			var kinds := PackedStringArray()
			for k in br.kinds:
				kinds.append(DEALS.get(str(k), str(k)).split(" (")[0].to_lower())
			editor.add_child(_cell("Break your treaties with %s?" % who, 17))
			var cost := _cell(break_cost_text(br, d, who, ", ".join(kinds)), 14)
			cost.name = "BreakCost"
			cost.autowrap_mode = TextServer.AUTOWRAP_WORD
			cost.add_theme_color_override("font_color", Color("#f2c46b") if not br.revolt else Color("#e86a5a"))
			editor.add_child(cost)
			var brow := HBoxContainer.new()
			editor.add_child(brow)
			var b := Button.new()
			b.name = "ConfirmBreak"
			b.text = "Break the treaty"
			b.pressed.connect(func(): _submit({"kind": "break_treaty", "with": q}))
			brow.add_child(b)
			var keep := Button.new()
			keep.name = "Keep"
			keep.text = "Keep it"
			keep.pressed.connect(func():
				editing = {}
				refresh())
			brow.add_child(keep)


## What breaking costs, from the prompt's `breakable` entry.
static func break_cost_text(br: Dictionary, d: Dictionary, who: String, kinds: String) -> String:
	var un = d.get("unrest")
	var th := int(un.threshold) if un != null else 0
	var lines := PackedStringArray()
	lines.append("Every treaty with %s ends now (%s); attacks on %s become legal." % [who, kinds, who])
	lines.append("Your unrest rises by %d to %d%s." % [int(br.unrest), int(br.unrest_after), " (revolt at %d)" % th if th > 0 else ""])
	if br.revolt:
		lines.append("That reaches the revolt threshold: a revolt breaks out at the end of this turn unless you appease it.")
	lines.append("All other powers will like you less: −%.2f friendliness each, for the rest of the game." % float(br.friendliness_loss))
	return "\n".join(lines)


func _cancel() -> Button:
	var c := Button.new()
	c.text = "Cancel"
	c.pressed.connect(func():
		editing = {}
		refresh())
	return c


func _submit(a: Dictionary) -> void:
	var e: String = play.act(a)
	if e != "":
		note.text = e
		return
	editing = {}
