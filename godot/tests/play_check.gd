## Headless play check: the Europe 1805 new-game screen builds valid requests; a scripted
## human plays Europe games against AIs through the play scene's own click and button handlers; the board
## the scene draws matches the session; nothing seed-like reaches GDScript; the log lands in the
## runs directory and opens in the replay viewer with the same final board; hot seat shows the
## cover before each human's turn and holds the AI moves until Start; abandoning stops the game.
## Run: tools/godot_check.sh
extends SceneTree

const BadgeLayerScript := preload("res://scripts/badge_layer.gd")

var failures := 0
var checks := 0
var runs_dir := ""
var naval_acts := [0]
var nap_acts := {}


func check(ok: bool, what: String) -> void:
	checks += 1
	if not ok:
		failures += 1
		printerr("FAIL: ", what)


func has_seed(v: Variant) -> bool:
	if v is Dictionary:
		for k in v:
			if str(k) == "seed" or has_seed(v[k]):
				return true
	elif v is Array:
		for x in v:
			if has_seed(x):
				return true
	return false


## The first Button under `node` whose text starts with `prefix` (or null).
func find_button(node: Node, prefix: String) -> Button:
	for c in node.get_children():
		if c is Button and (c as Button).text.begins_with(prefix) and not (c is CheckBox):
			return c
		var b := find_button(c, prefix)
		if b != null:
			return b
	return null


## One frame of the play scene, without waiting for the renderer.
func tick(scene: Node, dt := 1.0) -> void:
	scene.poll_once()
	if scene._board:
		scene.advance(dt)
		scene._update_prompt_ui()


## A scripted human: acts through the scene's handlers. Returns false when it couldn't act.
func human_move(scene: Node, rng: RandomNumberGenerator, attacks: Dictionary) -> bool:
	var p: Dictionary = scene.prompt
	var phase := str(p.phase)
	# A battle result stays up until closed (the map is blocked meanwhile).
	if scene.battle_layer.visible and scene.battle_layer.has_meta("result"):
		nap_acts["result"] = nap_acts.get("result", 0) + 1
		scene.confirm()
		return true
	# Napoleonic (M6): level-ups, battles, joining, raising, marches.
	if not (p.get("level_ups", []) as Array).is_empty() and rng.randf() < 0.7:
		var lb := find_button(scene.prompt_box, "+")
		if lb != null:
			lb.pressed.emit()
			nap_acts["level_up"] = nap_acts.get("level_up", 0) + 1
			return true
	if phase == "join":
		check(scene.battle_layer.visible, "the join phase shows the battle modal")
		var jb := find_button(scene.battle_box, "Join with")
		if jb != null and rng.randf() < 0.6:
			var before: int = scene.steps
			jb.pressed.emit()
			nap_acts["join"] = nap_acts.get("join", 0) + 1
			# Marching to the guns shows: the line says so and the battle lists the joiner.
			for i in 3000:
				tick(scene, 0.0)
				if scene.shown > before:
					break
				OS.delay_msec(1)
			var jl: Dictionary = scene.session.line(before + 1)
			check(str(jl.text).contains("marches to the guns from") and not (scene.battle_track.joined as Array).is_empty(),
				"a join is visible: %s / %s" % [jl.text, scene.battle_track])
		else:
			scene.confirm()
		return true
	if phase == "respond":
		# Diplomacy: the offer modal names who is asked.
		var cb := find_button(scene.respond_box, "Counter")
		if cb != null and rng.randf() < 0.3:
			# Counter offers: other terms (here: one round less, or one more if at 1).
			cb.pressed.emit()
			var rs: SpinBox = scene.respond_editor.find_child("CounterRounds", true, false)
			rs.value = rs.value - 1 if rs.value > 1 else rs.value + 1
			var sc: Button = scene.respond_editor.find_child("SendCounter", true, false)
			check(sc != null and not sc.disabled, "the counter editor sends changed terms")
			sc.pressed.emit()
			if scene.prompt == null:
				nap_acts["counter"] = nap_acts.get("counter", 0) + 1
				return true
		var yes := rng.randf() < 0.5
		var b := find_button(scene.respond_box, "Accept" if yes else "Reject")
		check(b != null and scene.respond_layer.visible and str(scene.respond_title.text).begins_with(scene.nation_name(int(p.seat))),
			"an offer to a human shows the modal naming the asked seat (%s)" % scene.respond_title.text)
		if b == null:
			return false
		b.pressed.emit()
		nap_acts["respond"] = nap_acts.get("respond", 0) + 1
		return true
	if phase == "access_end":
		# Rules round 3: leave, or stay regardless after the confirmation.
		check(scene.respond_layer.visible and str(scene.respond_title.text).contains("access ended"),
			"access ending shows the leave-or-stay window (%s)" % scene.respond_title.text)
		var st := find_button(scene.respond_box, "Stay regardless")
		if st != null and rng.randf() < 0.3:
			st.pressed.emit()
			var cs: Button = scene.respond_box.find_child("ConfirmStay", true, false)
			check(cs != null and str(scene.respond_detail.text).contains("breach"), "staying asks for confirmation with its cost")
			if cs != null:
				cs.pressed.emit()
				nap_acts["stay_regardless"] = nap_acts.get("stay_regardless", 0) + 1
				return true
		var lv := find_button(scene.respond_box, "Leave")
		if lv == null:
			return false
		lv.pressed.emit()
		nap_acts["leave"] = nap_acts.get("leave", 0) + 1
		return true
	if phase == "battle":
		var rb := find_button(scene.battle_box, "Retreat")
		if rb != null and rng.randf() < 0.25:
			rb.pressed.emit()
			nap_acts["retreat"] = nap_acts.get("retreat", 0) + 1
		else:
			scene.confirm()
			nap_acts["press_on"] = nap_acts.get("press_on", 0) + 1
		return true
	if phase == "reinforce" and p.get("raise") != null:
		var sites: Array = p.raise.sites
		var site: int = int(sites[rng.randi() % sites.size()].territory)
		scene.click_territory(site)
		var before: int = scene.steps
		var pick := rng.randf()
		var b: Button = null
		if pick < 0.25:
			b = find_button(scene.prompt_box, "Cavalry")
		elif pick < 0.4:
			b = find_button(scene.prompt_box, "Artillery")
		if b != null:
			b.pressed.emit()
			nap_acts["raise"] = nap_acts.get("raise", 0) + 1
		else:
			scene.place_count.value = scene.place_count.max_value
			scene.confirm()
		if scene.prompt == null or scene.steps != before:
			return true
		scene.cancel()
		if p.get("place") != null:
			scene.click_territory(int(p.place.territories[0]), true)
			return true
	if phase == "attack" and not (p.get("marches", []) as Array).is_empty() and rng.randf() < 0.6 and attacks.get("m%d" % int(p.turn), 0) < 6:
		attacks["m%d" % int(p.turn)] = attacks.get("m%d" % int(p.turn), 0) + 1
		var m: Dictionary = p.marches[rng.randi() % (p.marches as Array).size()]
		scene.click_territory(int(m.from))
		if scene.sel_army < 0:
			var ab := find_button(scene.prompt_box, "Army: ")
			if ab != null:
				ab.pressed.emit()
		if scene.sel_army >= 0 and not scene._march(scene.sel_army).is_empty():
			var mm: Dictionary = scene._march(scene.sel_army)
			var tt: Dictionary = mm.to[rng.randi() % (mm.to as Array).size()]
			var before: int = scene.steps
			scene.click_territory(int(tt.to))
			if tt.attack:
				scene.confirm()
				nap_acts["march_attack"] = nap_acts.get("march_attack", 0) + 1
			else:
				nap_acts["march"] = nap_acts.get("march", 0) + 1
			if scene.prompt == null or scene.steps != before:
				return true
		scene.cancel()
		scene.cancel()
	if phase == "occupy" and p.occupy.get("kinds") != null and rng.randf() < 0.5:
		scene.by_type = true
		scene._rebuild_prompt()
		scene.confirm()
		if scene.prompt == null:
			nap_acts["occupy_units"] = nap_acts.get("occupy_units", 0) + 1
			return true
		scene.by_type = false
		scene._rebuild_prompt()
	# Naval: build sometimes; in attacks, select a ship group and sail, load or unload.
	if phase == "reinforce" and p.get("build") != null and not (p.build.zones as Array).is_empty() and rng.randf() < 0.3:
		var bz: Dictionary = p.build.zones[rng.randi() % (p.build.zones as Array).size()]
		scene.click_sea(int(bz.zone))
		var row: Node = scene.prompt_box.get_child(0)
		if row.get_child_count() > 1:
			(row.get_child(rng.randi() % (row.get_child_count() - 1)) as Button).pressed.emit()
			return true
	if phase == "attack" and not scene._own_ship_zones().is_empty() and rng.randf() < 0.6:
		var zones: Array = scene._own_ship_zones()
		scene.click_sea(int(zones[rng.randi() % zones.size()]))
		var sel: Array = scene._selected()
		var loads := []
		var unloads := []
		var moves := []
		for sh in sel:
			for l in sh.get("load", []):
				loads.append(int(l.from))
			for u in sh.get("unload", []):
				unloads.append(int(u.to))
			for m in sh.get("moves", []):
				moves.append(int(m.to))
		var before: int = scene.steps
		if not unloads.is_empty():
			scene.click_territory(unloads[0])
			scene.confirm()
		elif not loads.is_empty() and rng.randf() < 0.7:
			scene.click_territory(loads[0])
			scene.confirm()
		elif not moves.is_empty():
			scene.click_sea(moves[rng.randi() % moves.size()])
		if scene.prompt == null or scene.steps != before:
			naval_acts[0] += 1
			return true
		scene.cancel()
	match phase:
		"reinforce":
			var pl = p.get("place")
			if pl == null:
				return false
			var ts: Array = pl.territories
			var before: int = scene.steps
			scene.click_territory(int(ts[rng.randi() % ts.size()]), rng.randf() < 0.3)
			return scene.prompt == null or scene.steps != before
		"attack":
			var turn := int(p.turn)
			var n: int = attacks.get(turn, 0)
			var opts: Array = p.get("attack", [])
			if n >= 4 or opts.is_empty():
				scene.end_phase(true)
				return true
			attacks[turn] = n + 1
			var a: Dictionary = opts[rng.randi() % opts.size()]
			# Start from no selection (a selected army would take the click as a march).
			scene.sel_army = -1
			scene.sel_from = -1
			scene.sel_to = -1
			scene.sel_zone = -1
			scene.click_territory(int(a.from))
			# An army there too: the force chooser offers the garrison.
			var gb := find_button(scene.prompt_box, "Garrison attack")
			if gb != null:
				gb.pressed.emit()
			scene.click_territory(int((a.to as Array)[rng.randi() % (a.to as Array).size()]))
			if true:
				# Garrison battles (every garrison attack in Europe 1805): one button opens the
				# battle (no dice count, no blitz).
				check(find_button(scene.prompt_box, "1 die") == null and find_button(scene.prompt_box, "Blitz") == null
					and find_button(scene.prompt_box, "Attack: open the battle") != null, "a garrison attack offers only the battle")
				check(str(scene.prompt_hint.text).contains("% to win"), "garrison battle odds shown: %s" % scene.prompt_hint.text)
				scene.confirm()
				if scene.prompt == null:
					nap_acts["garrison_battle"] = nap_acts.get("garrison_battle", 0) + 1
				else:
					scene.cancel()
					scene.cancel()
					scene.end_phase(true)
				return true
		"occupy":
			scene.confirm()
			return true
		"fortify":
			var opts: Array = p.get("fortify", [])
			if not opts.is_empty() and rng.randf() < 0.5:
				var f: Dictionary = opts[0]
				scene.click_territory(int(f.from))
				scene.click_territory(int((f.to as Array)[0]))
				scene.confirm()
			else:
				scene.end_phase(true)
			return true
	return false


## The round-4 UI items on a Europe game in progress (France human): the log toggle, the
## simple and full score tables, the army footer bar, the icon top bar, the treasury.
func ui_round4_checks(scene: Node) -> void:
	# Get to the human's attack phase with an army able to march.
	var rng := RandomNumberGenerator.new()
	rng.seed = 77
	var at := {}
	for i in 60000:
		tick(scene)
		if scene.can_act() and str(scene.prompt.phase) == "attack" and not (scene.prompt.get("marches", []) as Array).is_empty():
			break
		if scene.finished and scene.shown == scene.steps:
			break
		if scene.can_act():
			if str(scene.prompt.phase) == "attack":
				scene.end_phase(true)
			else:
				human_move(scene, rng, at)
		else:
			OS.delay_msec(1)
	check(scene.can_act() and str(scene.prompt.phase) == "attack", "round 4 UI: the human's attack phase")
	# Log: hidden and shown by the button and by L.
	check(scene.log_visible and scene.log_box.visible, "the log shows by default")
	scene.log_btn.pressed.emit()
	check(not scene.log_box.visible and not scene.log_btn.button_pressed, "the log button hides the log")
	var key := InputEventKey.new()
	key.keycode = KEY_L
	key.pressed = true
	scene._unhandled_input(key)
	check(scene.log_box.visible and scene.log_btn.button_pressed, "L shows the log again")
	# Score table: simple (great powers: VP, provinces, treasury) and full.
	var shown_rows := func() -> Array:
		var out := []
		for s in scene._legend_rows.size():
			if (scene._legend_rows[s][1] as Control).visible:
				out.append(s)
		return out
	check(not scene.legend_full and scene.legend.columns == 5 and shown_rows.call().all(func(s): return not scene._minors.has(s)),
		"the simple table: 5 columns, great powers only (%s)" % [shown_rows.call()])
	scene.legend_btn.pressed.emit()
	check(scene.legend_full and scene.legend.columns == 6 and shown_rows.call().any(func(s): return scene._minors.has(s)) and scene.legend_btn.text == "Full table",
		"the full table: units and the minors (%d columns)" % scene.legend.columns)
	var units_cell: Label = scene._legend_rows[0][3]
	check(units_cell.text == str(scene.state.army_totals[0]), "full table units: %s" % units_cell.text)
	scene.set_legend_full(false)
	check(scene.legend.columns == 5, "back to the simple table")
	# Top bar: icons, with the shortcut in the tooltip and no text.
	var icons_ok := true
	for spec in [["menu", "(M"], ["fit", "(F)"], ["skip", "(S)"], ["supply", "(G)"], ["income", "(I)"], ["trail", "(T)"], ["diplomacy", "(D)"], ["log", "(L)"], ["rules", "(H)"]]:
		var b: Button = scene.find_child("Btn_" + spec[0], true, false)
		icons_ok = icons_ok and b != null and b.icon != null and b.text == "" and b.tooltip_text.contains(spec[1])
	check(icons_ok, "top bar: icon buttons with the keys in their tooltips")
	# Treasury: always in the top bar, the prompt's figure on the human's turn.
	check(scene.treasury_box.visible and scene.treasury_top.text == str(scene.treasury_of(0)) and scene.treasury_of(0) == int(scene.prompt.get("treasury", 0)),
		"treasury in the top bar: %s" % scene.treasury_top.text)
	scene.treasury[2] = 5
	check(scene.treasury_of(2) == 5, "another seat's treasury as banked")
	# Army bar: a card per French army; a click centres, zooms and selects it.
	var armies: Array = scene.army_list(0)
	var cards: Array = scene.army_bar.get_children().filter(func(c): return c is Button)
	check(not armies.is_empty() and cards.size() == armies.size(), "the footer lists the armies (%d cards, %d armies)" % [cards.size(), armies.size()])
	var m: Dictionary = scene.prompt.marches[0]
	var card: Button = scene.army_bar.find_child("Army_%d" % int(m.marshal), false, false)
	check(card != null and card.tooltip_text.contains("Marches left") and card.tooltip_text.contains("units"), "an army card with its stats: %s" % (card.tooltip_text if card else "none"))
	var z0: float = scene.camera.zoom.x
	scene.camera.fit()
	if card:
		card.pressed.emit()
	var want: Vector2 = scene.data.territory_label_point(int(m.from))
	var off: Vector2 = (scene.camera.margins.position - scene.camera.margins.size) * 0.5 / scene.camera.zoom.x
	check(scene.sel_army == int(m.marshal) and scene.camera.position.distance_to(want - off) < 1.0 and scene.camera.zoom.x > scene.camera.min_zoom / 0.6 * 2.0,
		"clicking the card selects the army and zooms to it (sel %d, zoom %.2f → %.2f)" % [scene.sel_army, z0, scene.camera.zoom.x])
	var sel_card: Button = scene.army_bar.find_child("Army_%d" % int(m.marshal), false, false)
	check(sel_card != null and sel_card.button_pressed, "the selected army's card is pressed")
	scene.cancel()
	await process_frame


## A Europe 1805 request (short game): `seats` for the first nations, greedy for the rest;
## `max_rounds` > 0 caps the game.
func europe_req(seats: Array, seed: int, max_rounds: int) -> Dictionary:
	var all := seats.duplicate()
	while all.size() < 7:
		all.append({"type": "ai", "spec": "greedy"})
	var req := Europe.request(all, 0, "", seed)
	if max_rounds > 0:
		req.rules["max_rounds"] = max_rounds
	return req


## Run the scene until the game ends (or a step limit); returns the number of human actions.
func drive(scene: Node, seed: int, max_frames := 200000) -> int:
	var rng := RandomNumberGenerator.new()
	rng.seed = seed
	var attacks := {}
	var acted := 0
	var frames := 0
	while frames < max_frames:
		frames += 1
		tick(scene)
		if scene.cover.visible:
			scene.start_turn()
			continue
		if scene.finished and scene.shown == scene.steps:
			break
		if scene.can_act():
			if human_move(scene, rng, attacks):
				acted += 1
		else:
			OS.delay_msec(1)
	return acted


## Tick until the human may act (or the game ends, or a cover shows when `stop_at_cover`).
func wait_act(scene: Node, stop_at_cover := false, max_frames := 60000) -> bool:
	for i in max_frames:
		tick(scene)
		if scene.cover.visible:
			if stop_at_cover:
				return false
			scene.start_turn()
			continue
		if scene.can_act():
			return true
		if scene.finished and scene.shown == scene.steps:
			return false
		OS.delay_msec(1)
	return false


## The log lines' texts from line `from` on.
func texts_since(scene: Node, from: int) -> String:
	var out := PackedStringArray()
	for k in range(from, scene.steps + 1):
		out.append(str(scene.session.line(k).text))
	return "\n".join(out)


## Diplomacy (the diplomacy screen and the offer modal) through the play scene.
func diplomacy_checks(scene: Node, europe: Dictionary, runs_dir: String) -> void:
	# D1. The human (France) proposes peace to an AI, with a payment as a sweetener.
	var seats := [{"type": "human", "name": "Ann"}]
	for i in int(europe.scenarios[0].majors) - 1:
		seats.append({"type": "ai", "spec": "greedy"})
	var err: String = scene.start({"map": europe.file, "seed": 41, "rules": {"preset": "napoleonic-europe"}, "seats": seats}, runs_dir)
	check(err == "", "diplomacy game starts: %s" % err)
	check(wait_act(scene), "France gets a prompt")
	var d = scene.prompt.get("diplomacy")
	check(d != null and scene.diplo_btn.visible, "the prompt has diplomacy and the Diplomacy button shows")
	check(d != null and (d.powers as Array).size() == int(europe.scenarios[0].majors) - 1, "the screen lists the other majors (%s)" % str(d.powers if d != null else []))
	var hd: Dictionary = scene.session.header()
	var trade_off := int(hd.rules.get("nations", {}).get("trade_income", 0)) == 0
	var q := -1
	for o in d.get("offers", []):
		check(not (trade_off and (o.deals as Array).has("trade")), "no trade offers when trade_income is 0")
		if q < 0 and (o.deals as Array).has("peace"):
			q = int(o.to)
	check(q >= 0, "some power can be offered peace")
	scene.toggle_diplomacy()
	check(scene.diplo.visible and str(scene.diplo.title.text).contains("France"), "D opens the diplomacy screen (%s)" % scene.diplo.title.text)
	var rows_text := ""
	for c in scene.diplo.body.get_child(0).get_children():
		if c is Label:
			rows_text += (c as Label).text + "|"
	check(rows_text.contains("Peace of Basel") and rows_text.contains("round"), "the screen shows the starting treaty by name with rounds left: %s" % rows_text)
	var pb: Button = scene.diplo.find_child("Propose%d" % q, true, false)
	check(pb != null, "a Propose button for %s" % scene.nation_name(q))
	pb.pressed.emit()
	var deal: OptionButton = scene.diplo.editor.find_child("Deal", true, false)
	var pay: SpinBox = scene.diplo.editor.find_child("Payment", true, false)
	var rounds: SpinBox = scene.diplo.editor.find_child("Rounds", true, false)
	check(deal != null and pay != null and rounds != null, "the offer editor has deal, rounds and payment")
	for i in deal.item_count:
		check(str(deal.get_item_metadata(i)) != "trade" or not trade_off, "trade is hidden in the deal list")
		if str(deal.get_item_metadata(i)) == "peace":
			deal.select(i)
	rounds.value = 4
	pay.value = pay.max_value
	var before: int = scene.steps
	(scene.diplo.editor.find_child("SendOffer", true, false) as Button).pressed.emit()
	check(wait_act(scene), "France's turn goes on after the answer")
	var t1 := texts_since(scene, before + 1)
	var qn: String = scene.nation_name(q)
	check(t1.contains("offers %s" % qn) or t1.contains("offers " + str(scene.names[q])), "the log has the offer: %s" % t1)
	var accepted := t1.contains("accepts")
	check(accepted or t1.contains("rejects"), "the log has the answer: %s" % t1)
	var in_state := false
	for tr in scene.state.get("treaties", []):
		var pl: PackedInt32Array = tr.players
		if pl.has(0) and pl.has(q) and str(tr.kind) == "peace" and int(tr.rounds) >= int(scene.state.round):
			in_state = true
	if accepted:
		check(in_state and scene.treaty_label.text.contains(qn), "an accepted treaty shows in the treaty panel: %s" % scene.treaty_label.text)
		check(scene.diplo.visible and DiplomacyView.treaties_text(scene.prompt.diplomacy, q).contains("Peace"), "and in the diplomacy screen")
	print("  (France's peace offer to %s: %s)" % [qn, "accepted" if accepted else "rejected"])
	# D2. A subsidy.
	var sub = scene.prompt.diplomacy.get("subsidy")
	check(sub != null, "France may pay a subsidy in placement")
	if sub != null:
		var to := int(sub.targets[0])
		var sbtn: Button = scene.diplo.find_child("Subsidy%d" % to, true, false)
		check(sbtn != null, "a Subsidy button")
		sbtn.pressed.emit()
		var amt: SpinBox = scene.diplo.editor.find_child("Amount", true, false)
		amt.value = 2
		before = scene.steps
		(scene.diplo.editor.find_child("PaySubsidy", true, false) as Button).pressed.emit()
		check(wait_act(scene), "France's turn goes on after the subsidy")
		var t2 := texts_since(scene, before + 1)
		check(t2.contains("subsidises") and t2.contains("2 points"), "the subsidy is logged: %s" % t2)
	scene.close_diplomacy()
	check(not scene.diplo.visible, "the screen closes")
	# D3. Breaking the Peace of Basel (France–Prussia) in the attack phase, with a confirmation.
	var rng := RandomNumberGenerator.new()
	rng.seed = 5
	var att := {"m1": 99}
	for i in 400:
		if str(scene.prompt.phase) == "attack":
			break
		human_move(scene, rng, att)
		if not wait_act(scene):
			break
	check(str(scene.prompt.phase) == "attack", "France reaches the attack phase")
	var br: Array = scene.prompt.diplomacy.get("breakable", [])
	var prussia := -1
	for b in br:
		if scene.nation_name(int(b.with)) == "Prussia":
			prussia = int(b.with)
	check(prussia >= 0, "the treaty with Prussia can be broken (%s)" % [br])
	if prussia >= 0:
		scene.toggle_diplomacy()
		(scene.diplo.find_child("Break%d" % prussia, true, false) as Button).pressed.emit()
		var cost: Label = scene.diplo.editor.find_child("BreakCost", true, false)
		check(cost != null and cost.text.contains("unrest rises by 3") and cost.text.contains("like you less") and cost.text.contains("attacks on Prussia"),
			"breaking shows its cost: %s" % (cost.text if cost != null else ""))
		(scene.diplo.editor.find_child("Keep", true, false) as Button).pressed.emit()
		check(scene.diplo.editor.find_child("ConfirmBreak", true, false) == null, "Keep it cancels")
		(scene.diplo.find_child("Break%d" % prussia, true, false) as Button).pressed.emit()
		before = scene.steps
		(scene.diplo.editor.find_child("ConfirmBreak", true, false) as Button).pressed.emit()
		check(wait_act(scene), "France's turn goes on after breaking")
		var t3 := texts_since(scene, before + 1)
		check(t3.contains("breaks its treaties with Prussia"), "the break is logged: %s" % t3)
		check(not scene.treaty_label.text.contains("Basel"), "the Peace of Basel leaves the treaty panel: %s" % scene.treaty_label.text)
		var att_prussia := false
		for a in scene.prompt.get("attack", []):
			for t in a.to:
				if int(scene.state.owner[int(t)]) == prussia:
					att_prussia = true
		for m in scene.prompt.get("marches", []):
			for t in m.to:
				if int(scene.state.owner[int(t.to)]) == prussia:
					att_prussia = true
		print("  (attacks on Prussia offered after the break: %s)" % att_prussia)
		scene.close_diplomacy()
	scene.abandon()

	# D4. Hot seat: France proposes peace to a human Austria. A cover hands the screen over,
	# the modal names who is asked, then a cover hands it back.
	seats = [{"type": "human", "name": "Ann"}]
	for i in int(europe.scenarios[0].majors) - 1:
		seats.append({"type": "human", "name": "Bob"} if i == 1 else {"type": "ai", "spec": "greedy"})
	err = scene.start({"map": europe.file, "seed": 41, "rules": {"preset": "napoleonic-europe"}, "seats": seats}, runs_dir)
	check(err == "", "hot-seat diplomacy game starts: %s" % err)
	var ok := false
	for tries in 50:
		if not wait_act(scene):
			break
		if int(scene.prompt.seat) == 0 and str(scene.prompt.phase) in ["reinforce", "attack"]:
			ok = true
			break
		human_move(scene, rng, att)
	check(ok, "France (human) to move in the hot-seat game")
	var aus := 2
	var opt := {}
	for o in scene.prompt.diplomacy.get("offers", []):
		if int(o.to) == aus:
			opt = o
	check(not opt.is_empty() and (opt.deals as Array).has("peace"), "France may offer Austria peace")
	scene.toggle_diplomacy()
	(scene.diplo.find_child("Propose%d" % aus, true, false) as Button).pressed.emit()
	(scene.diplo.editor.find_child("SendOffer", true, false) as Button).pressed.emit()
	wait_act(scene, true)
	check(scene.cover.visible and str(scene.cover_label.text) == "Pass to Austria" and str(scene.cover_btn.text).contains("Austria"),
		"a hand-over cover for the responder: %s / %s" % [scene.cover_label.text, scene.cover_btn.text])
	check(not scene.diplo.visible, "the diplomacy screen is closed for the responder")
	scene.start_turn()
	check(wait_act(scene, true) and str(scene.prompt.phase) == "respond" and int(scene.prompt.seat) == aus, "Austria is prompted to answer")
	check(scene.respond_layer.visible and str(scene.respond_title.text) == "Austria is asked"
		and str(scene.respond_label.text).begins_with("Austria: France offers you peace"), "the offer modal names who is asked: %s / %s" % [scene.respond_title.text, scene.respond_label.text])
	(scene.respond_box.find_child("Accept", true, false) as Button).pressed.emit()
	wait_act(scene, true)
	check(scene.cover.visible and str(scene.cover_label.text) == "Back to France", "a cover hands the screen back to France: %s" % scene.cover_label.text)
	scene.start_turn()
	check(wait_act(scene, true) and int(scene.prompt.seat) == 0, "France's turn goes on")
	check(scene.treaty_label.text.contains("Austria") and scene.treaty_label.text.contains("peace"), "the new treaty is in the panel: %s" % scene.treaty_label.text)
	scene.abandon()

	# D5. An AI's offer to a human (forked from a log where Austria offers Prussia military
	# access): the modal names Prussia; then marching through access land.
	var fx := OS.get_environment("REPLAY_FIXTURES")
	var mj = JSON.parse_string(FileAccess.get_file_as_string(fx.path_join("march_through.json"))) if fx != "" else null
	check(mj != null, "the march-through fixture exists")
	if mj == null:
		return
	err = scene.start_fork(str(mj.file), int(mj.offer_index), int(mj.partner), "Ann", runs_dir)
	check(err == "", "fork at the AI's offer: %s" % err)
	check(wait_act(scene) and str(scene.prompt.phase) == "respond", "the human (%s) must answer" % scene.nation_name(int(mj.partner)))
	var pn: String = scene.nation_name(int(mj.partner))
	check(scene.respond_layer.visible and str(scene.respond_label.text).begins_with("%s: %s offers you military access" % [pn, scene.nation_name(int(mj.seat))]),
		"the AI's offer shows in the modal: %s" % scene.respond_label.text)
	before = scene.steps
	(scene.respond_box.find_child("Reject", true, false) as Button).pressed.emit()
	for i in 3000:
		tick(scene, 0.0)
		if scene.steps > before:
			break
		OS.delay_msec(1)
	check(texts_since(scene, before + 1).contains("rejects"), "the answer is logged: %s" % texts_since(scene, before + 1))
	scene.abandon()
	err = scene.start_fork(str(mj.file), int(mj.action_index), int(mj.seat), "Ann", runs_dir)
	check(err == "", "fork at the march-through position: %s" % err)
	check(wait_act(scene) and str(scene.prompt.phase) == "attack", "the human (%s) is in the attack phase" % scene.nation_name(int(mj.seat)))
	var mts: Array = scene.prompt.diplomacy.get("marches_through", [])
	check(not mts.is_empty(), "march-through moves are offered")
	if mts.is_empty():
		return
	# A target only reachable through access land (a plain march there would win the click).
	var mt: Dictionary = mts[0]
	for x in mts:
		var plain := false
		for tt in scene._march(int(x.marshal)).get("to", []):
			plain = plain or int(tt.to) == int(x.to)
		if not plain:
			mt = x
			break
	scene.sel_army = int(mt.marshal)
	scene._rebuild_prompt()
	check(scene.view.badges.access.has(int(mt.via)), "access land is marked while an army is selected")
	check(scene.view.badges.rings.has(int(mt.to)), "the march-through target is ringed")
	var listed := false
	for c in scene.prompt_box.get_children():
		if c is Label and (c as Label).text.contains("through %s" % scene.data.territory_name(int(mt.via))):
			listed = true
	check(listed, "the army sheet lists the march through")
	before = scene.steps
	scene.click_territory(int(mt.to))
	if scene.prompt != null and scene.sel_via >= 0:
		scene.confirm()
	for i in 3000:
		tick(scene, 0.0)
		if scene.steps > before:
			break
		OS.delay_msec(1)
	var t5 := texts_since(scene, before + 1)
	check(t5.contains("marches through %s" % scene.data.territory_name(int(mt.via))), "the march through is logged: %s" % t5)
	scene.sel_army = -1
	scene._rebuild_prompt()
	check(scene.view.badges.access.is_empty(), "access marks go with the selection")
	scene.abandon()

	# D6. Counter offers (rules round 3): the human answers the AI's offer with a counter
	# (Counter… in the offer modal: deal, rounds, a payment); the AI proposer answers it.
	err = scene.start_fork(str(mj.file), int(mj.offer_index), int(mj.partner), "Ann", runs_dir)
	check(err == "" and wait_act(scene) and str(scene.prompt.phase) == "respond", "fork at the AI's offer again: %s" % err)
	var cbtn: Button = scene.respond_box.find_child("Counter", true, false)
	check(cbtn != null and scene.prompt.diplomacy.get("counter") != null, "the offer modal has Counter…")
	if cbtn != null:
		cbtn.pressed.emit()
		var cdeal: OptionButton = scene.respond_editor.find_child("CounterDeal", true, false)
		var crounds: SpinBox = scene.respond_editor.find_child("CounterRounds", true, false)
		var cpay: SpinBox = scene.respond_editor.find_child("CounterPayment", true, false)
		var csend: Button = scene.respond_editor.find_child("SendCounter", true, false)
		check(cdeal != null and crounds != null and cpay != null and csend != null and scene.respond_editor.visible,
			"the counter editor has deal, rounds and payment")
		check(csend.disabled, "the same terms can't be sent as a counter")
		crounds.value = maxf(1.0, crounds.value - 2.0) if crounds.value > 1 else 2.0
		if cpay.editable:
			cpay.value = 1
		check(not csend.disabled, "changed terms can be sent")
		before = scene.steps
		csend.pressed.emit()
		for i in 6000:
			tick(scene, 0.0)
			if texts_since(scene, before + 1).contains("'s counter"):
				break
			OS.delay_msec(1)
		var t6 := texts_since(scene, before + 1)
		check(t6.contains("counters %s's offer" % scene.nation_name(int(mj.seat))), "the counter is logged: %s" % t6)
		check(t6.contains("accepts %s's counter" % pn) or t6.contains("rejects %s's counter" % pn), "the proposer answers the counter: %s" % t6)
	scene.abandon()

	# D7. An AI's counter to the human's offer (forked where the proposer must answer one): the
	# modal shows the counter's terms; accepting is logged as accepting the counter.
	var fk = JSON.parse_string(FileAccess.get_file_as_string(fx.path_join("forks.json")))
	check(fk != null and fk.has("counter") and fk.has("access_end"), "the counter and access-end fixtures exist")
	if fk == null:
		return
	err = scene.start_fork(str(fk.counter.file), int(fk.counter.action_index), int(fk.counter.seat), "Ann", runs_dir)
	check(err == "" and wait_act(scene) and str(scene.prompt.phase) == "respond", "fork at a countered offer: %s" % err)
	var co = scene.prompt.diplomacy.get("respond")
	check(co != null and bool(co.counter) and scene.prompt.diplomacy.get("counter") == null, "the proposer sees a counter (no counter to a counter)")
	if co != null:
		var cn: String = scene.nation_name(int(co.to))
		check(scene.respond_layer.visible and str(scene.respond_title.text).contains("answers a counter offer")
			and str(scene.respond_label.text).contains("%s counters your offer with" % cn), "the counter modal: %s / %s" % [scene.respond_title.text, scene.respond_label.text])
		check(scene.respond_box.find_child("Counter", true, false) == null, "no Counter… button for a counter")
		before = scene.steps
		(scene.respond_box.find_child("Accept", true, false) as Button).pressed.emit()
		for i in 3000:
			tick(scene, 0.0)
			if scene.steps > before:
				break
			OS.delay_msec(1)
		check(texts_since(scene, before + 1).contains("accepts %s's counter" % cn), "accepting the counter is logged: %s" % texts_since(scene, before + 1))
	scene.abandon()

	# D8. Access ends (rules round 3): the guest chooses Leave or Stay regardless in a window
	# with the odds and the breach's cost; staying needs a confirmation.
	err = scene.start_fork(str(fk.access_end.file), int(fk.access_end.action_index), int(fk.access_end.seat), "Ann", runs_dir)
	check(err == "" and wait_act(scene) and str(scene.prompt.phase) == "access_end", "fork at an access end: %s" % err)
	var ae = scene.prompt.diplomacy.get("access_end")
	check(ae != null and bool(ae.can_stay), "the prompt carries the guest army's choice")
	if ae != null:
		var detail := str(scene.respond_detail.text)
		check(scene.respond_layer.visible and str(scene.respond_title.text).contains("access ended") and str(scene.respond_label.text).contains(scene.marshal_name(int(ae.marshal))),
			"the access-end window names the army: %s / %s" % [scene.respond_title.text, scene.respond_label.text])
		check(detail.contains("%d%% to win" % roundi(float(ae.p_win) * 100)) and detail.contains("unrest rises by %d" % int(ae.unrest)) and detail.contains("Leave:"),
			"it shows the odds, the breach cost and where leaving goes: %s" % detail)
		check(not scene.diplo.visible, "the diplomacy screen is closed for the choice")
		(scene.respond_box.find_child("Stay", true, false) as Button).pressed.emit()
		check(str(scene.respond_title.text) == "Stay regardless?" and scene.respond_box.find_child("ConfirmStay", true, false) != null, "Stay asks for confirmation")
		(scene.respond_box.find_child("Back", true, false) as Button).pressed.emit()
		check(scene.respond_box.find_child("Leave", true, false) != null, "Back returns to the choice")
		(scene.respond_box.find_child("Stay", true, false) as Button).pressed.emit()
		before = scene.steps
		(scene.respond_box.find_child("ConfirmStay", true, false) as Button).pressed.emit()
		for i in 3000:
			tick(scene, 0.0)
			if scene.steps > before:
				break
			OS.delay_msec(1)
		var t8 := texts_since(scene, before + 1)
		check(t8.contains("stays in %s regardless" % scene.data.territory_name(int(ae.territory))), "staying regardless is logged with the fight: %s" % t8)
	scene.abandon()


## Playtest 3: dice, guests, news, the log filter, layers, skulls, level-ups chosen at once,
## typed log text, watch mode after a surrender (fresh diplomacy, no turn buttons), and the
## replay viewer's layout and table.
func playtest3_checks(scene: Node, europe: Dictionary, runs_dir: String) -> void:
	# P1. The dice tray on its own: counts, faces within the rules, hits flying to casualties.
	var dt := DiceTray.new()
	root.add_child(dt)
	dt.size = Vector2(700, 104)
	var ph := [{"phase": "salvo", "attacker": {"dice": [0, 0, 3, 0], "hits": [0, 0, 2, 0], "lost": [1, 0, 0]},
			"defender": {"dice": [0, 0, 1, 0], "hits": [0, 0, 1, 0], "lost": [1, 0, 0], "walls": 1}},
		{"phase": "melee", "attacker": {"dice": [5, 2, 0, 1], "hits": [1, 2, 0, 1], "lost": [2, 0, 0]},
			"defender": {"dice": [4, 1, 0, 0], "hits": [2, 0, 0, 0], "lost": [3, 1, 0]}}]
	var fin := [false]
	dt.finished.connect(func(): fin[0] = true)
	dt.play(ph, 0.4, "t")
	check(dt.is_playing() and is_equal_approx(dt.duration(), 0.8) and dt.skip_btn.visible, "dice: two phases play for 0.8 s with a skip button")
	var faces_ok := true
	var counts_ok := true
	var targets_ok := true
	for i in 2:
		for sd in 2:
			var dice: Array = dt._dice[i][sd]
			var side: Dictionary = ph[i]["attacker" if sd == 0 else "defender"]
			var want := 0
			var hits := 0
			for k in 4:
				want += int(side.dice[k])
				hits += int(side.hits[k])
			var got_hits := 0
			for d in dice:
				var r := DiceTray.face_range(int(d.type), sd == 0, bool(d.hit))
				faces_ok = faces_ok and int(d.face) >= r.x and int(d.face) <= r.y
				got_hits += int(d.hit)
				if bool(d.hit):
					targets_ok = targets_ok and int(d.target) < (dt._cas[i][1 - sd] as Array).size()
			counts_ok = counts_ok and dice.size() == want and got_hits == hits
	check(counts_ok, "dice: a die per unit rolled, as many hits as logged")
	check(faces_ok, "dice: hit faces at or under the unit's value, misses above")
	check(targets_ok and (dt._cas[0][1] as Array) == [0, 3] and (dt._cas[1][1] as Array) == [0, 0, 0, 1], "dice: casualties in order (walls last), hits aimed at them")
	dt.skip()
	check(not dt.is_playing() and fin[0] and not dt.skip_btn.visible, "dice: skip ends at once")
	var syn := DiceTray.synth_round(5, 3, [1, 0, 0], 2)
	check(syn.size() == 1 and int(syn[0].attacker.dice[0]) == 5 and int(syn[0].attacker.hits[0]) == 2 and int(syn[0].defender.hits[0]) == 1,
		"dice without logged phases: consistent with the losses")
	dt.queue_free()
	check(BattleView.loss_text(3, [2, 1, 0]) == "2 infantry, 1 cavalry" and BattleView.loss_text(3, [1, 1, 1]) == "1 inf, 1 cav, 1 art"
		and BattleView.loss_text(2, null) == "2", "battle rounds name unit types")
	# P2. Guests: an army in another power's land keeps its colour and is marked.
	var mk := BadgeLayerScript.markers_from([{"id": 0, "territory": 5, "owner": 1, "units": 4}, {"id": 1, "territory": 5, "owner": 0, "units": 2}],
		func(i: int) -> String: return "M%d" % i, func(x: int) -> Color: return Color(float(x), 0, 0), PackedInt32Array([0, 0, 0, 0, 0, 0]))
	check((mk[5].guests as Array) == [true, false] and (mk[5].colours as PackedColorArray)[0] == Color(1, 0, 0), "a guest army is marked with its own colour")
	# P3. News from events.
	var ns := NewsStack.new()
	root.add_child(ns)
	ns.nation = func(x: int) -> String: return "N%d" % x
	ns.terr = func(t: int) -> String: return "T%d" % t
	ns.cities = {7: "Vienna"}
	ns.minors = {5: true}
	ns.reset([true, true, true, false, false, true])
	var lines := [
		{"round": 3, "player": 0, "events": [{"kind": "conquered", "player": 0, "to": 7, "previous_owner": 2}]},
		{"round": 3, "player": 1, "events": [{"kind": "revolt", "player": 1, "rebels": 3, "territory": 2}]},
		{"round": 3, "player": 1, "events": [{"kind": "revolt", "player": 1, "rebels": 3, "territory": 4}]},
		{"round": 3, "player": 1, "events": [{"kind": "uprising", "player": 1, "rebels": 4, "territory": 2, "taken": false}]},
		{"round": 4, "player": 1, "events": [{"kind": "offer_answered", "player": 1, "from": 0, "deal": "access", "accepted": true, "until": 9, "payment": 2}]},
		{"round": 4, "player": 1, "events": [{"kind": "offer_answered", "player": 1, "from": 0, "deal": "peace", "accepted": false}]},
		{"round": 5, "player": 1, "events": [{"kind": "treaty_broken", "player": 1, "with": 0}]},
		{"round": 5, "player": 1, "events": [{"kind": "reformed", "player": 1, "failed": true}, {"kind": "reformed", "player": 2, "reform": "decay"}]},
		{"round": 6, "player": 0, "events": [{"kind": "eliminated", "player": 5, "by": 0}, {"kind": "eliminated", "player": 2, "by": 0}]}]
	for k in lines.size():
		ns.feed(lines[k], k + 1)
	var kinds := []
	for it in ns.items:
		kinds.append(it.kind)
	check(kinds == ["city", "faction", "treaty", "broken", "reform", "defeated"], "news from the big events only: %s" % str(kinds))
	check(ns.box.get_child_count() == 6 and (ns.box.get_child(0) as Control).name == "News5", "the newest news on top of the stack")
	ns.open_story(1)
	check(ns.story_panel.visible and ns.story_text.text.contains("N3") and ns.story_title.text == "N3 rise in T2", "a click opens the story: %s" % ns.story_title.text)
	ns.close_story()
	var ev := InputEventMouseButton.new()
	ev.button_index = MOUSE_BUTTON_RIGHT
	ev.pressed = true
	(ns.box.get_child(0) as Control).gui_input.emit(ev)
	check(ns.shown_items().size() == 5 and ns.dismissed.size() == 1, "a right-click dismisses the news")
	ns.set_upto(3)
	check(ns.shown_items().size() == 2, "replay: only the news up to the position")
	ns.queue_free()
	# P4. Log categories.
	var lc = scene.line_cats
	check(lc.call({"events": [{"kind": "army_battle", "attacker": 1, "defender": 2}]}) == ["battles"]
		and lc.call({"events": [{"kind": "army_battle", "attacker": 1, "defender": null}]}) == []
		and lc.call({"events": [{"kind": "conquered"}, {"kind": "marshal_lost"}, {"kind": "eliminated"}]}) == ["territory", "marshals", "defeats"]
		and lc.call({"events": [{"kind": "offer_made"}]}) == ["diplomacy"] and lc.call({"events": [{"kind": "subsidy"}]}) == [],
		"log categories")

	# P5. A Europe game as France against greedy, at Fast speed (AI battles play in the modal).
	var seats := [{"type": "human", "name": "Ann"}]
	for i in int(europe.scenarios[0].majors) - 1:
		seats.append({"type": "ai", "spec": "greedy"})
	var err: String = scene.start({"map": europe.file, "seed": 5, "rules": {"preset": "napoleonic-europe"}, "seats": seats}, runs_dir)
	check(err == "", "playtest-3 game starts: %s" % err)
	scene.set_speed(2)
	var rng := RandomNumberGenerator.new()
	rng.seed = 3
	var attacks := {}
	var seen := {}
	for frame in 120000:
		tick(scene, 0.25)
		if scene.cover.visible:
			scene.start_turn()
		if frame % 500 == 0:
			check(scene.view.badges.skulls == scene.view.badges.warnings, "a skull wherever the attrition glow is")
		var bl: Control = scene.battle_layer
		if bl.visible and bl.has_meta("watch") and not seen.has("watch"):
			var ph2: Array = scene.battle_view.dice.phases
			if not ph2.is_empty():
				seen["watch"] = true
				var only_continue := true
				for b in scene.battle_box.get_children():
					only_continue = only_continue and b is Button and (b as Button).text.begins_with("Continue")
				check(only_continue, "an AI battle shows Continue only")
				check(not bool(ph2[0].get("synthetic", false)) and (ph2[0] as Dictionary).has("attacker"), "AI battle dice are the engine's phases")
		if scene.levelup_layer.visible and not seen.has("levelup"):
			seen["levelup"] = true
			check(find_button(scene.levelup_box, "Decide later") == null and scene.levelup_box.find_child("LevelUp_movement", true, false) != null,
				"the level-up window has no Decide later")
		if not scene.can_act():
			if scene.finished:
				break
			OS.delay_msec(1)
			continue
		var p: Dictionary = scene.prompt
		if str(p.phase) == "reinforce" and not seen.has("layers") and not scene._forage.is_empty():
			seen["layers"] = true
			scene.set_income(true)
			check(scene.view.badges.layer_values == scene._income and not scene.view.badges.layer_signed and scene.view.badges.layer_text(int(p.place.territories[0])) != "",
				"income layer: the numbers on the provinces")
			var r_on: float = scene.view.badges.radius(0)
			scene.set_forage(true)
			var sup: PackedInt32Array = scene.supply_values()
			var ok: bool = scene.view.badges.layer_signed and scene.view.badges.layer_values == sup and sup.size() == scene._forage.size()
			for t in sup.size():
				ok = ok and sup[t] == scene._forage[t] - int(scene.state.armies[t])
			check(ok, "supply layer: forage minus units, signed")
			var neg := -1
			for t in sup.size():
				if sup[t] < 0:
					neg = t
			check(neg < 0 or scene.view.badges.layer_text(neg).begins_with("−"), "a shortfall reads −N")
			scene.set_forage(false)
			check(scene.view.badges.layer_values.is_empty() and scene.view.badges.radius(0) > r_on, "counters shrink only while a layer is on")
		if str(p.phase) == "battle" and not (scene.battle_track.get("rounds", []) as Array).is_empty() and not seen.has("mine"):
			seen["mine"] = true
			var dl: Array = scene.battle_track.dice
			check(dl.size() == (scene.battle_track.rounds as Array).size() and scene.battle_view.dice.phases == dl[dl.size() - 1],
				"the battle modal shows the newest round's dice")
		if int(scene.state.get("round", 0)) >= 4 and seen.has("layers"):
			break
		human_move(scene, rng, attacks)
	check(seen.has("watch") and seen.has("layers"), "saw an AI battle with dice and the layers: %s" % str(seen))
	# The log: unit types named, the filter shows the important lines, All shows every one.
	var all_text := texts_since(scene, 1)
	check(all_text.contains(" infantry in ") and all_text.contains("; killed "), "the log names unit types")
	check(scene.log_line_count() == scene.shown, "the log keeps every line (%d of %d)" % [scene.log_line_count(), scene.shown])
	var important: int = scene.log_shown_count()
	scene.set_log_filter("all", true)
	var every: int = scene.log_shown_count()
	check(every == scene._entries.size() and important < every, "the filter shows %d important lines of %d" % [important, every])
	scene.set_log_filter("all", false)
	scene.set_log_filter("battles", false)
	check(scene.log_shown_count() <= important and not (scene.log_filter_box.get_node("Log_battles") as Button).button_pressed, "a category toggles off")
	scene.set_log_filter("battles", true)
	# News: the play scene's stack matches the lines shown.
	var ref := NewsStack.new()
	ref.cities = scene._cities
	ref.minors = scene._minors
	ref.reset(scene.session.state(0).alive)
	for k in range(1, scene.shown + 1):
		ref.feed(scene.session.line(k), k, false)
	check(ref.items.size() == scene.news.items.size() and scene.news.items.size() > 0, "news in play: %d items (%d expected)" % [scene.news.items.size(), ref.items.size()])
	ref.free()
	# P6. Surrender: watch mode.
	var dip_seat := 0
	err = scene.surrender(runs_dir)
	check(err == "" and scene.watching and not scene.skip_btn.visible, "after a surrender: no 'Skip to my turn'")
	for i in 30000:
		tick(scene, 0.25)
		if scene.battle_layer.visible and scene.battle_layer.has_meta("watch"):
			var sk = scene.battle_view.extra.get_node_or_null("SkipTurn")
			var bad := false
			for b in scene.battle_box.get_children():
				bad = bad or not (b as Button).text.begins_with("Continue")
			check(not bad and (sk == null or not sk.visible), "watching: the battle modal has Continue only")
			break
		OS.delay_msec(1)
	scene.open_diplomacy()
	var fresh = scene.session.diplomacy_for(dip_seat)
	check(scene.diplo.visible and fresh is Dictionary, "watching: the diplomacy screen opens with the game's current state")
	if fresh is Dictionary:
		var alive_ok := true
		for w in fresh.get("powers", []):
			alive_ok = alive_ok and bool(scene.state.alive[int(w.seat)]) or int(scene.shown) < int(scene.steps)
		check(alive_ok, "watching: only living powers are listed")
		var grid: GridContainer = scene.diplo.body.get_child(0) if scene.diplo.body.get_child_count() > 0 else null
		check(grid != null and grid.get_child_count() == 5 * (1 + (fresh.powers as Array).size()), "watching: one row per living power")
	scene.close_diplomacy()
	var log_path: String = scene._log_path()
	scene.abandon()
	# P7. The replay viewer: the side panel ends at the bottom bar, the chart is not hidden,
	# eliminated factions leave the table, news follows the position.
	# A desktop-sized window (headless defaults to a tiny one).
	var old_size := root.size
	root.size = Vector2i(1600, 900)
	var rv: Node = load("res://scenes/replay.tscn").instantiate()
	root.add_child(rv)
	await process_frame
	rv.open_log(log_path)
	rv.tabs.current_tab = rv.TAB_CHART
	for i in 4:
		await process_frame
	var sp: Control = rv.side_panel
	var bp: Control = rv.bottom_panel
	check(is_equal_approx(sp.offset_bottom, -maxf(rv.BOTTOM_H, bp.size.y)), "replay: the side panel ends at the bottom bar (%s vs %s)" % [sp.offset_bottom, bp.size.y])
	check(rv.chart_view.get_global_rect().end.y <= bp.get_global_rect().position.y + 1.0 and rv.chart_view.is_visible_in_tree(),
		"replay: the chart is above the playback bar (%s vs %s)" % [rv.chart_view.get_global_rect(), bp.get_global_rect()])
	rv.seek(rv.replay.step_count())
	var st: Dictionary = rv.state
	var rows_ok := true
	for s in rv._legend_rows.size():
		rows_ok = rows_ok and (rv._legend_rows[s][0] as Control).visible == bool(st.alive[s])
	check(rows_ok, "replay: eliminated factions (and unrisen rebels) leave the table")
	check(rv.news.items.size() > 0 and rv.news.shown_items().size() > 0, "replay: news")
	rv.seek(0)
	check(rv.news.shown_items().is_empty(), "replay: no news at the start")
	rv.queue_free()
	root.size = old_size
	await process_frame


func _initialize() -> void:
	if not ClassDB.class_exists("GameSession"):
		printerr("FAIL: GameSession class missing (tools/godot_build.sh)")
		quit(1)
		return
	var repo := ProjectSettings.globalize_path("res://").path_join("..").simplify_path()
	runs_dir = OS.get_environment("PLAY_RUNS")
	if runs_dir == "":
		runs_dir = OS.get_cache_dir().path_join("godot-play-check")
	DirAccess.make_dir_recursive_absolute(runs_dir)

	# 1. New-game screen: Napoleonic Europe 1805 only.
	var opts := GameSession.options(repo)
	var europe := Europe.map_options(opts)
	var nats: Array = Europe.nations(opts)
	check(not europe.is_empty() and nats.size() == 7 and int(europe.scenarios[0].majors) == 7 and str(nats[0].nation) == "France",
		"the Europe 1805 scenario is offered with 7 great powers (%s)" % [nats.map(func(n): return n.nation)])
	# The nations' difficulty and blurb (scenario data, preset round 4); tolerated when absent.
	var with_diff := nats.filter(func(n): return str(n.get("difficulty", "")) != "" and str(n.get("blurb", "")) != "")
	check(with_diff.size() == 7 and str(nats[0].difficulty_label) != "", "every nation has a difficulty label and a blurb: %s" % [nats.map(func(n): return n.get("difficulty_label", "-"))])
	var bare := {"maps": [{"file": Europe.MAP, "scenarios": [{"majors": 2, "nations": ["France", "Britain"]}]}]}
	var bn: Array = Europe.nations(bare)
	check(bn.size() == 2 and str(bn[1].nation) == "Britain" and not bn[1].has("difficulty"), "scenario data without difficulty still lists the nations: %s" % [bn])
	var bd := {"maps": [{"file": Europe.MAP, "scenarios": [{"majors": 1, "nations": ["France"], "nation_info": [{"nation": "France", "difficulty": "hard"}]}]}]}
	check(str(Europe.nations(bd)[0].difficulty_label) == "Hard", "a difficulty without a label gets one")
	check(GameSession.validate_spec("greedy") == "" and GameSession.validate_spec("nonsense:x=1") != "", "spec validation")
	var ng: Node = load("res://scenes/new_game.tscn").instantiate()
	root.add_child(ng)
	await process_frame
	check(ng.seat_rows.size() == 7 and ng.start_btn.disabled == false and ng.human_count() == 1, "new-game defaults are valid (France human, 6 AIs)")
	var req: Dictionary = ng.request()
	check(str(req.map).ends_with("europe-naval.json") and str(req.rules.preset) == "napoleonic-europe-middle" and (req.seats as Array).size() == 7
		and req.seats[0].type == "human" and req.seats[1].type == "ai" and str(req.seats[1].spec) == "mcts:time_ms=300" and str(req.get("difficulty", "")) == "normal"
		and not req.has("seed"), "new-game request %s" % req)
	check(ng.seat_rows[0].difficulty != null and ng.seat_rows[0].difficulty.text == str(nats[0].difficulty_label)
		and ng.seat_rows[1].blurb != null and ng.seat_rows[1].blurb.text == str(nats[1].blurb), "nation rows show the difficulty and the blurb")
	ng.play_as(1)
	req = ng.request()
	check(req.seats[1].type == "human" and req.seats[0].type == "ai" and ng.human_count() == 1 and ng.nation_pick.selected == 1, "play as Britain")
	ng.seat_rows[3].type_pick.select(0)
	ng._seat_kind_changed(ng.seat_rows[3])
	check(ng.human_count() == 2 and ng.hot_seat_label.text.contains("2 human"), "two humans: hot seat (%s)" % ng.hot_seat_label.text)
	ng.length_pick.select(0)
	ng._length_changed()
	check(str(ng.request().rules.preset) == "napoleonic-europe-short" and ng.length_info.text.contains("7"), "short game: %s" % ng.length_info.text)
	ng.length_pick.select(2)
	check(str(ng.request().rules.preset) == "napoleonic-europe-total", "total domination")
	ng.seed_edit.text = "x1"
	ng.seed_edit.text_changed.emit("x1")
	check(ng.start_btn.disabled and ng.error_label.text.contains("Seed"), "a bad seed disables Start")
	ng.seed_edit.text = "42"
	ng.seed_edit.text_changed.emit("42")
	check(not ng.start_btn.disabled and int(ng.request().seed) == 42, "a seed")
	ng.queue_free()
	await process_frame

	# 2. One human (France) against MCTS (fast) and greedy in a short Europe game, through the scene.
	var scene: Node = load("res://scenes/play.tscn").instantiate()
	root.add_child(scene)
	await process_frame
	scene.set_speed(scene.SPEEDS.size() - 1)
	# PLAY_ONLY=diplomacy: only the diplomacy checks (quicker while working on them).
	if OS.get_environment("PLAY_ONLY") == "diplomacy":
		diplomacy_checks(scene, europe, runs_dir)
		scene.queue_free()
		await process_frame
		print("%d checks, %d failures" % [checks, failures])
		quit(1 if failures else 0)
		return
	# PLAY_ONLY=playtest3: only the playtest-3 checks.
	if OS.get_environment("PLAY_ONLY") == "playtest3":
		await playtest3_checks(scene, europe, runs_dir)
		if is_instance_valid(scene):
			scene.queue_free()
		await process_frame
		print("%d checks, %d failures" % [checks, failures])
		quit(1 if failures else 0)
		return
	var err: String = scene.start(europe_req([{"type": "human", "name": "Ann"}, {"type": "ai", "spec": "mcts:time_ms=20"}], 11, 6), runs_dir)
	check(err == "", "game starts: %s" % err)
	var acted := drive(scene, 1)
	var s: GameSession = scene.session
	check(scene.finished and scene.shown == s.step_count() and acted > 10, "solo game finished (%d human actions, %d lines, error '%s')" % [acted, s.step_count(), scene.game_error])
	check(scene.game_error == "", "no game error: %s" % scene.game_error)
	check(not has_seed(s.header()) and not has_seed(s.line(1)) and not has_seed(s.state(0)) and not has_seed(s.poll()), "no seed reaches GDScript")
	var hd := s.header()
	check(hd.players[0].agent == "human" and str(hd.players[0].label).contains("Ann"), "human seat labelled")
	# The scene's board is the session's.
	var st := s.state(s.step_count())
	check(scene.view.badges.counts == st.armies and scene.log_line_count() == s.step_count(), "scene shows the final board and every line")
	check(scene.result_box.visible and scene.result_log.text.contains("Log:") and scene.result_label.text.contains("round"),
		"result shown with rounds: %s" % scene.result_label.text)
	# Centred on the map view (left of the side panel), not on the window.
	await process_frame
	var area: Control = scene.result_box.get_parent()
	var rc: Vector2 = scene.result_box.get_global_rect().get_center()
	check(area is CenterContainer and area.offset_right == -scene.PANEL_W and area.offset_top == scene.TOP_H
		and area.offset_bottom == -scene.BOTTOM_H and rc.distance_to(area.get_global_rect().get_center()) < 4.0,
		"result centred on the map view: %s vs %s" % [rc, area.get_global_rect().get_center()])
	# The log file replays in the viewer with the same final board, and has the seed on disk.
	var log_path: String = scene._log_path()
	check(log_path.begins_with(runs_dir) and FileAccess.file_exists(log_path), "log written to the runs dir: %s" % log_path)
	var rl := ReplayLog.open(log_path, repo)
	check(rl.is_ok() and rl.step_count() == s.step_count() and rl.turn_ends_mismatched() == 0, "the log replays: %s" % rl.get_error())
	check(rl.state(rl.step_count()).owner == st.owner and rl.state(rl.step_count()).armies == st.armies, "viewer and play agree on the final board")
	check(FileAccess.get_file_as_string(log_path).contains("\"seed\":11"), "the log on disk keeps the seed")
	# 3. Hot seat: two humans and an AI. The cover comes before each human turn (not in setup),
	# the next human's prompt is not actionable under it, and AI moves wait for Start.
	scene.set_speed(1)
	err = scene.start(europe_req([{"type": "human", "name": "Ann"}, {"type": "ai", "spec": "greedy"}, {"type": "human", "name": "Bea"}], 12, 3), runs_dir)
	check(err == "", "hot-seat game starts: %s" % err)
	var rng := RandomNumberGenerator.new()
	rng.seed = 5
	var covers := 0
	var cover_ok := true
	var held_ok := true
	var attacks := {}
	var frames := 0
	var last_cover_seat := -1
	while frames < 200000:
		frames += 1
		tick(scene, 0.05)
		if scene.cover.visible:
			covers += 1
			var seat: int = scene.cover_btn.get_meta("seat")
			cover_ok = cover_ok and not scene.can_act() and seat != last_cover_seat
			# Under the cover, lines are held: nothing new is shown.
			var before: int = scene.shown
			for i in 3:
				tick(scene, 5.0)
			held_ok = held_ok and scene.shown == before
			last_cover_seat = seat
			scene.start_turn()
			continue
		if scene.finished and scene.shown == scene.steps:
			break
		if scene.can_act():
			if int(scene.prompt.seat) != last_cover_seat:
				cover_ok = false
			human_move(scene, rng, attacks)
		else:
			OS.delay_msec(1)
	check(scene.finished, "hot-seat game finished (%s)" % scene.game_error)
	check(covers >= 4 and cover_ok, "a cover before each human turn (%d covers, alternating)" % covers)
	check(held_ok, "AI moves are held while the cover is up")

	# 3c. Europe 1805: armies, battles, joining, unit types, forage, through the scene.
	scene.set_speed(scene.SPEEDS.size() - 1)
	nap_acts = {}
	for seed in [31, 32]:
		err = scene.start(europe_req([{"type": "human", "name": "Ann"}], seed, 8), runs_dir)
		check(err == "", "Napoleonic game starts: %s" % err)
		acted = drive(scene, seed)
		check(scene.finished and scene.game_error == "", "Napoleonic game %d finished (%s, %d human actions)" % [seed, scene.game_error, acted])
		var nrl2 := ReplayLog.open(scene._log_path(), repo)
		check(nrl2.is_ok() and nrl2.turn_ends_mismatched() == 0, "Napoleonic log replays: %s" % nrl2.get_error())
	print("Napoleonic human actions: ", nap_acts)
	for k in ["march", "march_attack", "press_on", "raise"]:
		check(nap_acts.get(k, 0) > 0, "human Napoleonic actions through the scene include %s: %s" % [k, nap_acts])
	# The forage overlay takes the prompt's limits.
	scene.set_forage(true)
	check(scene.view.badges.forage.size() == scene.data.territory_count(), "forage overlay has a limit per territory")
	scene.set_forage(false)
	check(scene.view.badges.forage.is_empty(), "forage overlay off")
	scene.show_rules()
	check(scene.rules_dialog != null and scene.rules_dialog.visible, "rules help opens")
	scene.rules_dialog.hide()

	# 3d. The Europe 1805 preset: the human plays France; VP column, nations, battles.
	var eseats := [{"type": "human", "name": "Ann"}]
	for i in int(europe.scenarios[0].majors) - 1:
		eseats.append({"type": "ai", "spec": "greedy"})
	err = scene.start({"map": europe.file, "seed": 41, "rules": {"preset": "napoleonic-europe-short"}, "seats": eseats}, runs_dir)
	check(err == "", "Europe game starts: %s" % err)
	var eframes := 0
	var erng := RandomNumberGenerator.new()
	erng.seed = 4
	var eacts := 0
	var eatt := {}
	while eframes < 200000 and eacts < 60 and not (scene.finished and scene.shown == scene.steps):
		eframes += 1
		tick(scene)
		if scene.can_act():
			if human_move(scene, erng, eatt):
				eacts += 1
		else:
			OS.delay_msec(1)
	check(eacts >= 20 and scene.game_error == "", "Europe: the human made %d moves (%s)" % [eacts, scene.game_error])
	check(scene._has_vp and scene.legend.columns == 5 and str(scene.names[0]).begins_with("France"), "Europe: VP column and nation names (%s)" % scene.names[0])
	await ui_round4_checks(scene)
	scene.abandon()

	# 3g. Phase 4 (naval play under the Napoleonic rules) on the full Europe preset: the human
	# plays Britain; banking, embarking an army, sailing its group and landing (a battle in
	# the modal) go through the scene. Then an all-AI game: AI Britain lands armies.
	var bseats := []
	for i in int(europe.scenarios[0].majors):
		bseats.append({"type": "human", "name": "Ann"} if i == 1 else {"type": "ai", "spec": "greedy"})
	err = scene.start({"map": europe.file, "seed": 5, "rules": {"preset": "napoleonic-europe"}, "seats": bseats}, runs_dir)
	check(err == "", "Europe (naval) game as Britain starts: %s" % err)
	var p4 := {"bank": 0, "embark": 0, "sail": 0, "land": 0, "landing_modal": 0, "treasury": 0, "sea_army": 0}
	var brng := RandomNumberGenerator.new()
	brng.seed = 12
	var batt := {}
	var bframes := 0
	var embarked_turn := -1
	var landing_fork := {}
	# The landing comes from a fixed position (a greedy game where Britain may land an army now,
	# found by replay_fixtures), so the check doesn't depend on a random game reaching one.
	for stage in ["game", "fork"]:
		if stage == "fork":
			check(p4.embark > 0 and p4.sail > 0 and p4.treasury > 0, "phase 4 through the scene: embark and sail (%s)" % p4)
			check(p4.bank > 0 or not scene.finished, "banking: %s" % p4)
			scene.abandon()
			var fxs := OS.get_environment("REPLAY_FIXTURES")
			var fk = JSON.parse_string(FileAccess.get_file_as_string(fxs.path_join("forks.json"))) if fxs != "" else null
			check(fk != null and fk.has("landing"), "the landing fixture exists")
			if fk == null:
				break
			landing_fork = fk.landing
			err = scene.start_fork(str(fk.landing.file), int(fk.landing.action_index), int(fk.landing.seat), "Ann", runs_dir)
			check(err == "" and scene.nation_name(int(fk.landing.seat)) == "Britain", "fork at Britain's landing position: %s" % err)
			embarked_turn = -1
		bframes = 0
		while bframes < 300000 and not (p4.land > 0 if stage == "fork" else (p4.embark > 0 and p4.sail > 0)) and not (scene.finished and scene.shown == scene.steps):
			bframes += 1
			tick(scene)
			if not scene.can_act():
				OS.delay_msec(1)
				continue
			var p: Dictionary = scene.prompt
			var ph := str(p.phase)
			if p.get("treasury") != null:
				p4.treasury += 1
			if scene.battle_layer.visible and scene.battle_layer.has_meta("result"):
				scene.confirm()
				continue
			if ph in ["join", "battle"]:
				if p.get("battle") != null and p.battle.get("landing") != null and scene.battle_layer.visible:
					p4.landing_modal += 1
				scene.confirm()
				continue
			if ph == "reinforce" and scene.offers_kind("bank") and int(p.pool) <= 2 and p4.bank < 2:
				var bk := find_button(scene.prompt_box, "Bank the rest")
				if bk != null:
					bk.pressed.emit()
					p4.bank += 1
					continue
			if ph == "attack":
				# Land first: a group with an unload target.
				var p4_acted := false
				for g in p.get("groups", []):
					if not (g.get("marshals", []) as Array).is_empty():
						p4.sea_army += 1
					if not (g.get("unload", []) as Array).is_empty() and not (g.get("marshals", []) as Array).is_empty():
						scene.click_sea(int(g.zone))
						scene._select_group(int(g.group))
						scene._rebuild_prompt()
						var u: Dictionary = g.unload[0]
						scene.click_territory(int(u.to))
						var before: int = scene.steps
						scene.confirm()
						if scene.prompt == null or scene.steps != before:
							p4.land += 1
							p4_acted = true
						break
				if p4_acted:
					continue
				# Sail a group with an army aboard.
				for g in p.get("groups", []):
					if not (g.get("marshals", []) as Array).is_empty() and not (g.get("moves", []) as Array).is_empty() and brng.randf() < 0.7:
						scene.click_sea(int(g.zone))
						scene._select_group(int(g.group))
						var before: int = scene.steps
						scene.click_sea(int(g.moves[brng.randi() % (g.moves as Array).size()].to))
						if scene.prompt == null or scene.steps != before:
							p4.sail += 1
							p4_acted = true
						break
				if p4_acted:
					continue
				# Embark an army (once a turn).
				if embarked_turn != int(p.turn):
					for m in p.get("marches", []):
						if not (m.get("embark", []) as Array).is_empty():
							scene.click_territory(int(m.from))
							if scene.sel_army != int(m.marshal):
								scene.sel_army = int(m.marshal)
								scene._rebuild_prompt()
							var eb := find_button(scene.prompt_box, "⛵ Embark")
							if eb != null:
								eb.pressed.emit()
								if scene.prompt == null:
									p4.embark += 1
									embarked_turn = int(p.turn)
									p4_acted = true
							break
				if p4_acted:
					continue
			human_move(scene, brng, batt)
	check(p4.land > 0, "phase 4 through the scene: Britain lands an army from the fixture position (%s, %s)" % [p4, landing_fork])
	scene.abandon()
	var aseats := []
	for i in int(europe.scenarios[0].majors):
		aseats.append({"type": "ai", "spec": "greedy"})
	err = scene.start({"map": europe.file, "seed": 3, "rules": {"preset": "napoleonic-europe"}, "seats": aseats}, runs_dir)
	scene.set_speed(scene.SPEEDS.size() - 1)
	var ai_landings := {}
	var aframes := 0
	var seen_lines := 0
	while aframes < 400000 and ai_landings.get(1, 0) == 0 and not scene.finished:
		aframes += 1
		tick(scene)
		while seen_lines < scene.steps:
			seen_lines += 1
			var ln: Dictionary = scene.session.line(seen_lines)
			for e in ln.get("events", []):
				if str(e.kind) == "landing_started":
					ai_landings[int(ln.player)] = ai_landings.get(int(ln.player), 0) + 1
		OS.delay_msec(1)
	check(ai_landings.get(1, 0) > 0, "AI Britain lands armies in play (landings by seat: %s, %d lines)" % [ai_landings, seen_lines])
	scene.abandon()

	# 3h. A Europe preset game (balance round: fortresses, treaties, scaled income, the nation
	# mechanics; rules round 3: counters, access ending) with France and Britain human (hot
	# seat) against AIs, to the end.
	var hseats := []
	for i in int(europe.scenarios[0].majors):
		hseats.append({"type": "human", "name": ["Ann", "Bob"][i]} if i < 2 else {"type": "ai", "spec": "greedy"})
	# A 14-round limit: the game always reaches its end (by the turn limit if no one wins first),
	# whatever trajectory the rules give it, within the frame budget.
	err = scene.start({"map": europe.file, "seed": 17, "rules": {"preset": "napoleonic-europe", "max_rounds": 14}, "seats": hseats}, runs_dir)
	check(err == "", "Europe hot seat (France, Britain) starts: %s" % err)
	scene.set_speed(scene.SPEEDS.size() - 1)
	var SI = load("res://scripts/scenario_info.gd")
	for i in 3000:
		tick(scene, 0.0)
		if not scene._hd.is_empty():
			break
		OS.delay_msec(1)
	var hd3: Dictionary = scene._hd
	check((hd3.fortresses as Array).size() >= 5 and (hd3.treaties as Array).size() >= 4 and int(hd3.income_scale) == 5,
		"header: %d fortresses, %d treaties, income scale %d" % [(hd3.fortresses as Array).size(), (hd3.treaties as Array).size(), int(hd3.income_scale)])
	var alps := -1
	var magdeburg := -1
	for f in hd3.fortresses:
		if str(f.name) == "the Alps":
			alps = int(f.territory)
		elif str(f.name) == "Magdeburg":
			magdeburg = int(f.territory)
	check(alps >= 0 and SI.walls(hd3, alps, 0) > 0 and SI.walls(hd3, alps, 3) > 0, "the Alps' walls count for any holder")
	check(magdeburg >= 0 and SI.walls(hd3, magdeburg, int(hd3.home_of[magdeburg])) > 0 and SI.walls(hd3, magdeburg, 0) == 0,
		"Magdeburg's walls only for its home nation")
	var hs := {"fort_marks": false, "treaty_panel": false, "income_text": "", "refusal": "", "fort_tip": false,
		"treaty_end": false, "walls_odds": false, "covers": 0, "acts": [0, 0], "points_layer": false}
	var hrng := RandomNumberGenerator.new()
	hrng.seed = 21
	var hatt := {}
	var hframes := 0
	var hseen := 0
	while hframes < 800000 and not (scene.finished and scene.shown == scene.steps):
		hframes += 1
		tick(scene)
		while hseen < scene.shown:
			hseen += 1
			var tx := str(scene.session.line(hseen).text)
			hs.treaty_end = hs.treaty_end or tx.contains("Treaty ended") or tx.contains("Treaties ended")
		if scene.cover.visible:
			hs.covers += 1
			scene.start_turn()
			continue
		if not scene.can_act():
			OS.delay_msec(1)
			continue
		var hp: Dictionary = scene.prompt
		var seat := int(hp.seat)
		if not hs.fort_marks:
			hs.fort_marks = scene.view.badges.fortresses.size() >= 5
			hs.fort_tip = "\n".join(scene.province_lines(alps)).contains("Fortress: the Alps")
		if int(scene.state.get("round", 0)) <= 4 and scene.treaty_label.visible and scene.treaty_label.text.contains("Peace of Basel"):
			hs.treaty_panel = true
		if str(hp.phase) == "reinforce" and hs.income_text == "":
			hs.income_text = scene.income_label.text if scene.income_label.visible else ""
			# The carry it announces is the engine's (the board's latest carry).
			var ic: PackedInt32Array = scene.state.get("income_carry", PackedInt32Array())
			var want_c: int = ic[seat] if seat < ic.size() else int(scene.state.points[seat]) % int(hd3.income_scale)
			check(hs.income_text.ends_with("%d carried to next turn." % want_c),
				"income line carry matches the engine: '%s' vs %d" % [hs.income_text, want_c])
		if not hs.points_layer:
			scene.set_income(true)
			var hv: PackedInt32Array = scene._income
			hs.points_layer = hv.size() == scene.data.territory_count() and hv[int(hd3.home_of.find(0))] >= 1 and scene.value_legend.visible
			scene.set_income(false)
		if str(hp.phase) == "attack" and hs.refusal == "" and seat == 0:
			# France next to Prussia in the first rounds: the treaty says why nothing is offered.
			for t in scene.data.territory_count():
				if int(scene.state.owner[t]) != 3:
					continue
				var near := false
				for n in scene.data.territory_neighbours(t):
					near = near or int(scene.state.owner[n]) == 0
				if near and not SI.treaty_between(hd3, 0, 3, int(scene.state.round)).is_empty():
					scene.sel_army = -1
					scene.sel_from = -1
					scene.click_territory(t)
					hs.refusal = scene.error_label.text
					scene.error_label.text = ""
					break
		if str(hp.phase) == "attack":
			for m in hp.get("marches", []):
				for tt in m.to:
					if tt.get("odds") != null and int(tt.odds.get("walls", 0)) > 0:
						hs.walls_odds = true
		if human_move(scene, hrng, hatt):
			hs.acts[seat] += 1
	check(scene.finished and scene.game_error == "" and hs.acts[0] > 20 and hs.acts[1] > 20,
		"Europe hot seat plays to the end (%d frames, moves %s, error '%s', %s)" % [hframes, hs.acts, scene.game_error, scene.result_label.text])
	check(hs.covers > 2, "hot-seat covers between France and Britain (%d)" % hs.covers)
	check(hs.fort_marks and hs.fort_tip, "fortress icons and the Alps tooltip")
	check(hs.treaty_panel, "treaties listed under the score table")
	check(hs.refusal.contains("At peace with") and hs.refusal.contains("through round"), "a treaty refusal explains itself: '%s'" % hs.refusal)
	check(hs.income_text.contains("pts") and hs.income_text.contains("carried"), "income label shows points and carry: '%s'" % hs.income_text)
	check(hs.points_layer, "the income layer shows province points")
	check(hs.treaty_end, "a log line says when a treaty ends")
	# (Britain, the subsidiser, is human here; the subsidy text is checked in the Rust tests.)
	print("  (walls in march odds seen: %s)" % hs.walls_odds)
	# Rules round 3 in the UI: garrison attacks open battles; Britain's third marshal; the
	# army sheet's level line; rookies in the news.
	check(int(nap_acts.get("garrison_battle", 0)) > 0, "garrison attacks open battles through the scene (%s)" % nap_acts)
	check((hd3.marshal_names as Array).has("Stuart"), "Britain's third marshal, Stuart, is in the game: %s" % hd3.marshal_names)
	var lt: String = scene.level_text({"earned": 1, "wins_to_level": 1})
	check(lt.contains("a level won this turn") and lt.contains("next turn") and lt.contains("1 more victory to the next level"), "level line: %s" % lt)
	check(scene.level_text({"wins_to_level": 2}).contains("2 more victories") and not scene.level_text({"wins_to_level": 2}).contains("won this turn"), "level line without a level won")
	var rk: Array = scene.news.news_from_line({"round": 5, "events": [{"kind": "marshal_rookie", "player": 1, "marshal": 4, "name": "Beresford"}]}, 1)
	check(rk.size() == 1 and str(rk[0].headline) == "Beresford returns as a rookie", "a rookie makes the news: %s" % [rk])
	scene.abandon()

	# 3i. Diplomacy (the diplomacy round): the screen, offers both ways, hot seat, breaking,
	# subsidies, marching through.
	diplomacy_checks(scene, europe, runs_dir)

	# 3f. Playtest quick wins: rules as BBCode, the points label, end-button labels, saves,
	# loading, surrender (watch), drag to march, the battle modal.
	var bb: String = scene.md_to_bbcode("# Rules\n**Forage** and `x` [a](b.md)\n- one\n1. first\n| a | b |\n|---|---|")
	check(bb.contains("[b]Forage[/b]") and bb.contains("[code]x[/code]") and bb.contains("•  one") and bb.contains("font_size")
		and bb.contains("1.  first") and not bb.contains("|---") and not bb.contains("(b.md)"), "markdown becomes BBCode: %s" % bb)
	check(scene.end_label("end_attack", "attack").begins_with("Finish attacking") and scene.end_label("end_turn", "fortify").begins_with("End turn"),
		"end-phase labels say what they do")
	OS.set_environment("STRATEGY_SAVES", runs_dir.path_join("saves"))
	err = scene.start(europe_req([{"type": "human", "name": "Ann"}], 33, 10), runs_dir)
	check(err == "", "quick-wins game starts: %s" % err)
	var qrng := RandomNumberGenerator.new()
	qrng.seed = 9
	var saw_pool := false
	var dragged := false
	var saw_battle_modal := false
	var qatt := {}
	for i in 60000:
		tick(scene)
		if scene.can_act():
			var ph := str(scene.prompt.phase)
			if ph in ["reinforce", "setup_place"] and scene.pool_label.visible and scene.pool_label.text.contains("left"):
				saw_pool = true
			if ph == "battle" and scene.battle_layer.visible and scene.battle_box.find_child("Confirm", true, false) != null:
				saw_battle_modal = true
			if ph == "attack" and not dragged and not scene.battle_layer.visible:
				# Drag an army onto a friendly territory: one march.
				for m in scene.prompt.get("marches", []):
					var friendly = (m.to as Array).filter(func(x): return not x.attack)
					if friendly.is_empty() or (m.to as Array).size() == 0:
						continue
					var cam: MapCamera = scene.camera
					var vs: Vector2 = scene.get_viewport_rect().size
					var to_screen := func(t: int) -> Vector2:
						return (scene.data.territory_label_point(t) - cam.position) * cam.zoom.x + vs * 0.5
					var before: int = scene.steps
					if scene.drag_begin(int(m.from), to_screen.call(int(m.from))) and scene.sel_army >= 0:
						scene.drag_motion(to_screen.call(int(m.from)) + Vector2(40, 0))
						scene.drag_end(to_screen.call(int(friendly[0].to)))
						dragged = scene.steps > before or scene.prompt == null
					break
				if dragged:
					continue
			if saw_pool and dragged and scene.steps > 60 and ph == "attack":
				break
			human_move(scene, qrng, qatt)
		else:
			OS.delay_msec(1)
	check(saw_pool, "the points left show in the large label")
	check(dragged, "dragging an army onto a friendly territory marches it")
	if not saw_battle_modal:
		print("note: no battle phase reached in the quick-wins game")
	# Menu, save, load.
	for i in 3000:
		tick(scene)
		if scene.can_act():
			break
		OS.delay_msec(1)
	scene.open_menu()
	check(scene.menu_layer.visible and find_button(scene.menu_box, "Save game") != null and find_button(scene.menu_box, "Surrender") != null
		and find_button(scene.menu_box, "Main menu") != null and find_button(scene.menu_box, "Load game") != null, "the menu offers save, load, surrender, main menu")
	check(scene.is_unsaved(), "a fresh game counts as unsaved")
	find_button(scene.menu_box, "Main menu").pressed.emit()
	check(scene.menu_layer.visible and find_button(scene.menu_box, "Yes") != null, "leaving unsaved asks first")
	find_button(scene.menu_box, "No").pressed.emit()
	scene.close_menu()
	var save_steps: int = scene.steps
	var save_state: Dictionary = scene.session.state(save_steps)
	var save_path: String = scene.save_game()
	check(save_path != "" and FileAccess.file_exists(save_path) and not scene.is_unsaved(), "save writes %s" % save_path)
	var saves: Array = scene.list_saves()
	check(not saves.is_empty() and saves[0].path == save_path and int(saves[0].actions) == save_steps, "the save is listed first")
	err = scene.load_save(saves[0], runs_dir)
	check(err == "", "load starts: %s" % err)
	for i in 5000:
		tick(scene, 0.0)
		if scene.can_act():
			break
		OS.delay_msec(1)
	check(scene.can_act() and scene.shown >= save_steps and scene.session.state(save_steps).owner == save_state.owner
		and scene.session.state(save_steps).armies == save_state.armies, "loading restores the board (shown %d of %d)" % [scene.shown, save_steps])
	check(not scene.is_unsaved() or scene.steps != save_steps, "a just-loaded game is not unsaved")
	# Surrender: every seat an AI; the game plays on to watch.
	var wsteps: int = scene.steps
	err = scene.surrender(runs_dir)
	check(err == "" and scene.watching and scene.humans.is_empty(), "surrender hands the seat to an AI: %s" % err)
	for i in 20000:
		tick(scene)
		if scene.finished or scene.steps > wsteps + 30:
			break
		OS.delay_msec(1)
	check(scene.steps > wsteps and not scene.can_act(), "after a surrender the AIs play on (%d -> %d)" % [wsteps, scene.steps])
	scene.abandon()

	# 3e. Retry from a replay position: fork the solo game's log at a position where seat 1 (an
	# AI then) is to move; the replayed lines show at once, and the human gets seat 1's prompt.
	var solo := ReplayLog.open(log_path, repo)
	check(solo.can_retry(), "a fresh log can be retried")
	var k := -1
	for i in range(40, solo.step_count()):
		if int(solo.line(i + 1).player) == 1:
			k = i
			break
	err = scene.start_fork(log_path, k, 1, "Bea", runs_dir)
	check(err == "", "fork starts: %s" % err)
	for i in 5000:
		tick(scene, 0.0)
		if scene.can_act():
			break
		OS.delay_msec(1)
	check(scene.can_act() and int(scene.prompt.seat) == 1 and scene.shown == k, "fork: replayed %d actions at once, Bea (seat 1) to move (shown %d)" % [k, scene.shown])
	var same := true
	for p in [0, k / 2, k]:
		same = same and scene.session.state(p).owner == solo.state(p).owner and scene.session.state(p).armies == solo.state(p).armies
	check(same, "fork: the replayed prefix matches the original log")
	check(FileAccess.get_file_as_string(scene._log_path()).contains("forked_from"), "fork log records forked_from")
	scene.abandon()
	# The replay viewer's button opens the play scene on the fork.
	var rv: Node = load("res://scenes/replay.tscn").instantiate()
	root.add_child(rv)
	await process_frame
	rv.open_log(log_path)
	rv.seek(k)
	rv.retry_seat.select(1)
	check(not rv.retry_btn.disabled, "retry button enabled for a played log")
	rv.request_retry()
	await process_frame
	await process_frame
	var ps: Node = current_scene
	check(ps != null and ps.get("session") != null and ps.session.fork_prefix() == k, "the retry button opens the play scene on the fork")
	if ps:
		ps.abandon()
	scene = load("res://scenes/play.tscn").instantiate()
	root.add_child(scene)
	await process_frame

	# 3f. Playtest 3 (dice, news, log filter, layers, watch mode, replay layout).
	await playtest3_checks(scene, europe, runs_dir)

	# 4. Abandon: the game thread stops, the session says so, the log stays.
	err = scene.start(europe_req([{"type": "human", "name": "Ann"}], 13, 0), runs_dir)
	check(err == "", "third game starts")
	for i in 2000:
		tick(scene)
		if scene.can_act():
			break
		OS.delay_msec(1)
	check(scene.can_act(), "human prompted")
	var rejected: String = scene.act({"kind": "attack", "from": 0, "to": 1, "dice": 3})
	check(rejected != "" and scene.error_label.text == rejected, "an illegal action is rejected and shown: %s" % rejected)
	var abandoned: GameSession = scene.session
	scene.abandon()
	var stopped := false
	for i in 3000:
		var r := abandoned.poll()
		if r.finished:
			stopped = r.error == "abandoned"
			break
		OS.delay_msec(1)
	check(stopped, "abandon stops the game thread")
	check(abandoned.submit({"kind": "end_turn"}, -1) != "", "no actions after abandoning")
	var bad := GameSession.start({"map": "maps/nope.json", "seats": []}, repo, runs_dir)
	check(not bad.is_ok() and bad.get_error() != "", "a bad request is an error: %s" % bad.get_error())
	var bad2 := GameSession.start(europe_req([{"type": "ai", "spec": "bogus"}], 1, 0), repo, runs_dir)
	check(not bad2.is_ok() and bad2.get_error().contains("seat 1"), "a bad seat is an error: %s" % bad2.get_error())
	scene.queue_free()
	await process_frame

	print("%d checks, %d failures" % [checks, failures])
	quit(1 if failures else 0)
