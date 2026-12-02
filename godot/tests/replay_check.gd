## Headless replay check (M2): ReplayLog against the engine's own re-simulation of fresh game
## logs (written with reference states by the `replay_fixtures` binary into $REPLAY_FIXTURES),
## then the replay scene: seeking, stepping, turn jumps and playback drive the map colours and
## badges to the same numbers. Finally every sample log in viewer/samples replays cleanly.
## Run: tools/godot_check.sh   (exit code 0 on success)
extends SceneTree

const RecentLogsScript := preload("res://scripts/recent_logs.gd")
const PACES := ["marshal_battle", "conquest", "battle", "move", "other"]

var failures := 0
var checks := 0


func check(ok: bool, what: String) -> void:
	checks += 1
	if not ok:
		failures += 1
		printerr("FAIL: ", what)


## True if a "seed" key appears anywhere in a value (the client must never get one).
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


func _initialize() -> void:
	if not ClassDB.class_exists("ReplayLog"):
		printerr("FAIL: ReplayLog class missing: is godot/bin/libstrategy_godot.so built? (tools/godot_build.sh)")
		quit(1)
		return
	var repo := ProjectSettings.globalize_path("res://").path_join("..").simplify_path()
	var fx := OS.get_environment("REPLAY_FIXTURES")
	var ref_text := FileAccess.get_file_as_string(fx.path_join("reference.json")) if fx != "" else ""
	check(ref_text != "", "reference.json in REPLAY_FIXTURES=%s (run via tools/godot_check.sh)" % fx)
	var logs: Array = JSON.parse_string(ref_text).logs if ref_text != "" else []
	check(logs.size() >= 4, "%d fixture logs" % logs.size())

	# 1. ReplayLog against the engine.
	for lg in logs:
		var name: String = lg.name
		var r := ReplayLog.open(lg.file, repo)
		check(r.is_ok(), "%s opens: %s" % [name, r.get_error()])
		if not r.is_ok():
			continue
		check(r.get_warnings().is_empty(), "%s warnings: %s" % [name, r.get_warnings()])
		check(r.step_count() == int(lg.steps), "%s steps %d == %d" % [name, r.step_count(), lg.steps])
		check(r.turn_ends_checked() > 0 and r.turn_ends_mismatched() == 0,
			"%s turn_end checks %d, mismatched %d" % [name, r.turn_ends_checked(), r.turn_ends_mismatched()])
		check(r.map_path().ends_with(lg.map_file), "%s map %s" % [name, r.map_path()])
		check(not has_seed(r.header()) and not has_seed(r.line(1)) and not has_seed(r.state(0)), "%s: no seed exposed" % name)
		var texts := r.texts()
		check(texts.size() == r.step_count() and r.line(1).text == texts[0]
			and r.line(r.step_count()).text == texts[texts.size() - 1], "%s texts" % name)
		var good := 0
		var positions: Array = lg.positions
		for i in positions.size():
			var p := int(positions[i])
			var want_o := PackedInt32Array(lg.owner[i])
			var want_a := PackedInt32Array(lg.armies[i])
			var st := r.state(p)
			if r.owners_at(p) == want_o and r.armies_at(p) == want_a and st.owner == want_o and st.armies == want_a:
				good += 1
			else:
				printerr("  %s position %d differs from the engine" % [name, p])
		check(good == positions.size(), "%s: %d/%d positions match the engine" % [name, good, positions.size()])
		# changed(p) is exactly the territories that differ between p - 1 and p.
		var ok_changed := true
		for p in [1, 2, 33, r.step_count() / 2, r.step_count()]:
			var a := r.state(p - 1)
			var b := r.state(p)
			var want := PackedInt32Array()
			for t in (a.owner as PackedInt32Array).size():
				if a.owner[t] != b.owner[t] or a.armies[t] != b.armies[t]:
					want.append(t)
			ok_changed = ok_changed and r.changed(p) == want
		check(ok_changed, "%s changed()" % name)
		# Per-seat totals agree with the per-territory arrays.
		var st_end := r.state(r.step_count())
		var terr := PackedInt32Array()
		terr.resize(r.player_count())
		for o in (st_end.owner as PackedInt32Array):
			terr[o] += 1
		check(st_end.territories == terr and st_end.game_over, "%s final totals" % name)
		var ts := r.turn_starts()
		check(ts.size() > 1 and ts[0] == 0, "%s turn starts (%d)" % [name, ts.size()])
		# Friendly labels, the full spec for tooltips, pacing classes.
		var labels_ok := true
		var scen := not (r.header().nations as Array).is_empty()
		for pl in r.header().players:
			labels_ok = labels_ok and (scen or str(pl.label).begins_with("Player %d — " % (int(pl.seat) + 1))) \
				and str(pl.spec).begins_with(str(pl.name)) and not texts[0].contains("#")
		check(labels_ok, "%s player labels %s" % [name, r.header().players.map(func(x): return x.label)])
		var paces := r.line_paces()
		var paces_ok := paces.size() == r.step_count()
		for pc in paces:
			paces_ok = paces_ok and PACES.has(pc)
		check(paces_ok, "%s pacing classes" % name)
		if name.contains("napoleonic"):
			check(paces.has("marshal_battle") and paces.has("conquest"), "%s has marshal battles and conquests" % name)
		# Unit types and marshal positions against the engine.
		var units_ok := 0
		for i in positions.size():
			var st := r.state(int(positions[i]))
			var mt := PackedInt32Array()
			mt.resize((lg.marshals[i] as Array).size())
			mt.fill(-1)
			for m in st.marshals:
				mt[int(m.id)] = -1 if m.get("territory") == null else int(m.territory)
			if st.cavalry == PackedInt32Array(lg.cavalry[i]) and st.artillery == PackedInt32Array(lg.artillery[i]) \
					and mt == PackedInt32Array(lg.marshals[i]):
				units_ok += 1
			else:
				printerr("  %s position %s: units or marshals differ from the engine" % [name, positions[i]])
		check(units_ok == positions.size(), "%s: unit types and marshals at %d/%d positions" % [name, units_ok, positions.size()])
		print("ok  %-20s %5d actions, %3d turn ends, %d positions vs engine" % [name, r.step_count(), r.turn_ends_checked(), positions.size()])

	# 2. The replay scene (with a scratch recent-files list).
	RecentLogsScript.file = "user://test_recent_logs.cfg"
	RecentLogsScript.clear()
	var scene: Node = load("res://scenes/replay.tscn").instantiate()
	root.add_child(scene)
	await process_frame
	check(scene.replay != null, "replay scene opens the default sample")
	for lg in logs:
		var name: String = lg.name
		check(scene.open_log(lg.file) == "", "%s opens in the scene" % name)
		var view: MapView = scene.view
		var n: int = view.data.territory_count()
		var positions: Array = lg.positions
		var good := 0
		for i in positions.size():
			var p := int(positions[i])
			scene.seek(p)
			var owner := PackedInt32Array(lg.owner[i])
			var ok: bool = scene.pos == p and view.badges.counts == PackedInt32Array(lg.armies[i])
			for t in n:
				ok = ok and view.territory_fill(t) == MapView.owner_fill(scene.seat_colour(owner[t]))
			ok = ok and int(scene.slider.value) == p
			# Unit bars and marshal markers as the engine has them.
			var badges = view.badges
			ok = ok and badges.cavalry == PackedInt32Array(lg.cavalry[i]) and badges.artillery == PackedInt32Array(lg.artillery[i])
			var want_m := {}
			var placed := 0
			for t in lg.marshals[i]:
				if int(t) >= 0:
					want_m[int(t)] = true
					placed += 1
			var have := 0
			for t in badges.marshals:
				have += badges.marshal_names(t).size()
			ok = ok and badges.marshals.size() == want_m.size() and have == placed
			for t in want_m:
				ok = ok and badges.marshals.has(t)
			if not (lg.cavalry[i] as Array).is_empty():
				for t in n:
					var mix: PackedInt32Array = badges.unit_mix(t)
					ok = ok and mix[0] + mix[1] + mix[2] == int(lg.armies[i][t]) and mix[0] >= 0
			ok = ok and (p == 0 or (scene.log_list.is_selected(p - 1) and scene.line_label.text == scene.replay.line(p).text))
			if ok:
				good += 1
			else:
				printerr("  %s: scene at position %d differs" % [name, p])
		check(good == positions.size(), "%s: scene shows %d/%d positions as the engine" % [name, good, positions.size()])
		# Stepping and turn jumps.
		scene.seek(10)
		scene.step(1)
		var a: bool = scene.pos == 11
		scene.step(-2)
		a = a and scene.pos == 9
		scene.jump_turn(1)
		var ts: PackedInt32Array = scene.replay.turn_starts()
		var next_start := -1
		for s in ts:
			if s > 9:
				next_start = s
				break
		a = a and scene.pos == next_start
		scene.jump_turn(-1)
		a = a and scene.pos < next_start and ts.has(scene.pos)
		scene.seek(-5)
		a = a and scene.pos == 0
		scene.seek(1 << 30)
		a = a and scene.pos == scene.replay.step_count()
		check(a, "%s step / turn jumps / clamping" % name)
		# Playback: at the fastest speed, 0.3 s of frames advance as far as the per-line delays
		# (speed base times PACE of each line's class) add up to.
		scene.seek(0)
		scene.set_speed(scene.SPEEDS.size() - 1)
		var expect := 0
		var acc := 0.0
		while expect < scene.replay.step_count() and acc + scene.step_delay(expect + 1) <= 0.3 + 1e-6:
			acc += scene.step_delay(expect + 1)
			expect += 1
		scene.play()
		for f in 30:
			scene._process(0.01)
		var moved: int = scene.pos
		scene.stop()
		scene._process(1.0)
		check(absi(moved - expect) <= 1 and moved >= 3 and scene.pos == moved, "%s paced playback advanced %d (expected %d)" % [name, moved, expect])
		var base: float = scene.SPEEDS[scene.speed][1]
		var pace_ok := true
		for k in range(1, scene.replay.step_count() + 1, 7):
			pace_ok = pace_ok and is_equal_approx(scene.step_delay(k), base * scene.PACE[scene._paces[k - 1]])
		check(pace_ok and scene.PACE.marshal_battle > scene.PACE.conquest and scene.PACE.conquest > scene.PACE.other
			and scene.PACE.other > scene.PACE.battle and scene.PACE.battle > scene.PACE.move, "%s pace durations" % name)
		scene.set_speed(0)
		var slow: float = scene.step_delay(1)
		scene.set_speed(scene.SPEEDS.size() - 1)
		check(slow > scene.step_delay(1), "%s speed scales the pace" % name)
		# Retry: enabled for fresh logs (they have a seed); the request carries log, position, seat.
		scene.retry_opens_play = false
		check(scene.retry_btn.visible and not scene.retry_btn.disabled and scene.replay.can_retry()
			and scene.retry_seat.item_count == scene.replay.player_count(), "%s retry button enabled" % name)
		scene.seek(37)
		scene.retry_seat.select(1)
		var req: Dictionary = scene.retry_request()
		check(req.log_path == lg.file and req.action_index == 37 and req.seat == 1 and req.label == scene.replay.header().players[1].label,
			"%s retry_request %s" % [name, req])
		var got := []
		var cb := func(lp: String, ai: int, seat: int): got.append([lp, ai, seat])
		scene.retry_requested.connect(cb)
		scene.request_retry()
		scene.retry_requested.disconnect(cb)
		check(got == [[lg.file, 37, 1]], "%s retry_requested signal %s" % [name, got])
		# Recent files: the log just opened is first.
		check(RecentLogsScript.list().size() >= 1 and RecentLogsScript.list()[0] == lg.file, "%s is first in the recent logs" % name)
		# Playing at the end stops there.
		scene.seek(scene.replay.step_count() - 1)
		scene.playing = true
		scene._process(1.0)
		check(not scene.playing and scene.pos == scene.replay.step_count(), "%s playback stops at the end" % name)
		# Hover tooltip over territory 0.
		scene.camera.position = view.data.territory_label_point(0)
		# (The headless viewport is 64 px wide, under the side panel, so only the hover is checked.)
		scene._hover(scene.get_viewport().get_visible_rect().size * 0.5)
		check(view.hovered == 0, "%s hover resolves territory 0" % name)

	# 3. Every sample log replays from its events and agrees with all its turn_end lines.
	var sdir := repo.path_join("viewer/samples")
	var samples := 0
	for f in DirAccess.get_files_at(sdir):
		if not (f.ends_with(".jsonl") or f.ends_with(".jsonl.gz")):
			continue
		samples += 1
		var r := ReplayLog.open(sdir.path_join(f), repo)
		check(r.is_ok() and r.turn_ends_mismatched() == 0 and r.turn_ends_checked() > 0
			and r.texts().size() == r.step_count(), "sample %s: %s %s" % [f, r.get_error(), r.get_warnings()])
		check(scene.open_log(sdir.path_join(f)) == "", "sample %s opens in the scene" % f)
		print("ok  sample %-36s %5d actions, %3d turn ends%s" % [f, r.step_count(), r.turn_ends_checked(),
			"" if r.get_warnings().is_empty() else "  (warnings: %d)" % r.get_warnings().size()])
	check(samples >= 5, "%d sample logs" % samples)

	# 4. Scenario log: nation labels, VP column, VP per seat from the victory cities.
	check(scene.open_log(sdir.path_join("europe-1805-s5.jsonl")) == "", "Europe sample opens")
	var eu: ReplayLog = scene.replay
	check(eu.get_warnings().is_empty(), "Europe sample: every event kind known: %s" % eu.get_warnings())
	var eh := eu.header()
	check(eh.players[0].label == "France" and str(eh.players[7].label).ends_with("(minor)")
		and scene.legend.columns == 6 and int(eh.victory_vp) > 0, "Europe labels and VP column")
	var vp_ok := true
	for p in [0, eu.step_count() / 2, eu.step_count()]:
		var st := eu.state(p)
		var want := PackedInt32Array()
		want.resize(eu.player_count())
		for vc in eh.victory_cities:
			want[st.owner[int(vc.territory)]] += 1
		vp_ok = vp_ok and st.vp == want
		scene.seek(p)
		vp_ok = vp_ok and (scene._legend_rows[0][5] as Label).text == str(st.vp[0])
	check(vp_ok, "Europe VP per seat (state and table)")
	var trade_text := false
	for t in eu.texts():
		trade_text = trade_text or t.contains("trade from")
	check(trade_text and eu.texts()[0].begins_with("Round 1 · France"), "Europe action text names nations and trade income")
	check((scene._legend_rows[0][1] as Label).tooltip_text.contains("greedy"), "player spec tooltip")

	# 4b. M3 viewer set: trail, ships, army pills, decision, chart, attitudes, result banner.
	for f in ["sample-game.jsonl", "naval-sea-battles-s65.jsonl", "marshals-twin-seas-s3.jsonl", "attitudes-twin-seas-s4.jsonl"]:
		check(scene.open_log(sdir.path_join(f)) == "", "M3 %s opens" % f)
		var rr: ReplayLog = scene.replay
		var mv: MapView = scene.view
		var trail_ok := true
		var ships_ok := true
		var kinds := {}
		for p in range(0, rr.step_count() + 1, 13):
			scene.seek(p)
			var ms: Array = rr.marks(p)
			trail_ok = trail_ok and mv.trail.marks.size() == ms.size() and (p > 0 or ms.is_empty())
			for m in ms:
				kinds[m.kind] = true
				trail_ok = trail_ok and m.lines.size() > 0 and int(m.lines[m.lines.size() - 1]) <= p
			var n := 0
			for z in mv.ships.groups:
				for g in mv.ships.groups[z]:
					n += g.fleets + g.transports
			ships_ok = ships_ok and n == (scene.state.ships as Array).size()
		check(trail_ok and not kinds.is_empty(), "%s trail marks drawn as ReplayLog.marks (%s)" % [f, kinds.keys()])
		check(ships_ok, "%s ship badges count every ship" % f)
		if f.begins_with("naval"):
			check(kinds.has("sail") and kinds.has("build"), "%s naval marks" % f)
		scene.set_trail(false)
		check(not mv.trail.visible_trail and not scene.trail_check.button_pressed, "%s trail toggles off" % f)
		scene.set_trail(true)
		# Chart: a point per turn_end, click seeks to its position.
		var c := rr.chart()
		check(scene.chart_view.point_count() == (c.turns as PackedInt32Array).size() and scene.chart_view.point_count() > 0
			and scene.metric_pick.item_count == (c.metrics as PackedStringArray).size(), "%s chart points and metrics" % f)
		scene.chart_view.seek_requested.emit(int((c.positions as PackedInt32Array)[0]))
		check(scene.pos == int((c.positions as PackedInt32Array)[0]), "%s chart click seeks" % f)
		# Decision tab.
		scene.tabs.current_tab = scene.TAB_DECISION
		scene.seek(5)
		var root_item: TreeItem = scene.decision_panel.get_root()
		check(root_item != null and root_item.get_child_count() >= 2 and root_item.get_child(0).get_text(0) == rr.line(5).text,
			"%s decision panel headline" % f)
		if f == "sample-game.jsonl":
			var found := false
			for k in range(1, 60):
				var d := rr.decision(k)
				if d.get("has_decision", false) and not (d.candidates as Array).is_empty():
					scene.seek(k)
					found = true
					var txt := ""
					for it in scene.decision_panel.get_root().get_children():
						txt += it.get_text(0) + "|"
					check(txt.contains("Candidates") and txt.contains("Decision"), "decision panel lists candidates: %s" % txt)
					break
			check(found, "sample-game has a decision with candidates")
		# Attitudes tab: only for logs with attitudes.
		check(scene.tabs.is_tab_hidden(scene.TAB_ATTITUDES) == not rr.has_attitudes(), "%s attitudes tab visibility" % f)
		if rr.has_attitudes():
			scene.tabs.current_tab = scene.TAB_ATTITUDES
			scene.seek(rr.step_count())
			var at := rr.attitudes(rr.step_count())
			check(scene.attitude_tree.get_root().get_child_count() == (at.rows as Array).size() + 1 and (at.rows as Array).size() > 0,
				"%s attitude rows %d" % [f, (at.rows as Array).size()])
		scene.tabs.current_tab = scene.TAB_LOG
		# Result banner at the end only.
		scene.seek(rr.step_count())
		check(scene.result_label.visible == (rr.header().result != null) and (not scene.result_label.visible or scene.result_label.text.contains("turns")),
			"%s result banner: %s" % [f, scene.result_label.text])
		scene.seek(1)
		check(not scene.result_label.visible, "%s no banner mid-game" % f)
	# Army pills on the marshal sample: each pill lists the armies standing there.
	scene.open_log(sdir.path_join("marshals-twin-seas-s3.jsonl"))
	scene.seek(150)
	var pills := 0
	for t in scene.view.badges.marshals:
		if scene.view.badges.marshals[t].has("units"):
			pills += 1
	check(pills > 0, "army pills at position 150 (%d)" % pills)

	# 5. Recent logs: dedupe, newest first, capped, missing files dropped, menu filled.
	RecentLogsScript.clear()
	var files: Array = []
	for f in DirAccess.get_files_at(sdir):
		if f.ends_with(".jsonl"):
			files.append(sdir.path_join(f))
	for f in files:
		RecentLogsScript.add(f)
	RecentLogsScript.add(files[0])
	var rl: PackedStringArray = RecentLogsScript.list()
	check(rl[0] == files[0] and rl.count(files[0]) == 1 and rl.size() == mini(files.size(), RecentLogsScript.MAX), "recent list order and dedupe")
	for i in 12:
		RecentLogsScript.add(files[i % files.size()])
	check(RecentLogsScript.list().size() <= RecentLogsScript.MAX, "recent list capped")
	RecentLogsScript.add(sdir.path_join("gone.jsonl"))
	check(not RecentLogsScript.list().has(sdir.path_join("gone.jsonl")), "missing files dropped")
	var menu := PopupMenu.new()
	RecentLogsScript.fill_menu(menu)
	check(menu.item_count == RecentLogsScript.list().size() and menu.get_item_metadata(0) == RecentLogsScript.list()[0], "recent menu")
	menu.free()
	# The map browser's recent list opens the replay on that log.
	scene.queue_free()
	await process_frame
	var main_scene: Node = load("res://scenes/main.tscn").instantiate()
	root.add_child(main_scene)
	await process_frame
	check(main_scene.find_child("Recent", true, false) is MenuButton, "map browser has a recent-logs menu")
	main_scene.open_replay(files[1])
	await process_frame
	await process_frame
	var rs: Node = current_scene
	check(rs != null and rs.get("log_path") == files[1], "map browser opens the replay on a recent log (%s)" % (rs.get("log_path") if rs else null))

	# 6. Input during start-up or shutdown: neither scene touches a missing or freed camera.
	var motion := InputEventMouseMotion.new()
	var bare_main: Node = load("res://scripts/main.gd").new()
	bare_main._unhandled_input(motion)  # no _ready yet: no camera
	bare_main.free()
	var bare_replay: Node = load("res://scripts/replay.gd").new()
	bare_replay._unhandled_input(motion)
	bare_replay.free()
	if rs:
		rs.camera.queue_free()
		rs._unhandled_input(motion)  # the camera is being freed
		Input.parse_input_event(motion)
		rs.queue_free()
		await process_frame
	check(true, "input during start-up and shutdown is ignored (an error above would have hung the test)")
	RecentLogsScript.clear()
	var bad := ReplayLog.open(sdir.path_join("does-not-exist.jsonl"), repo)
	check(not bad.is_ok() and bad.get_error() != "" and bad.step_count() == 0 and bad.state(3).is_empty(), "missing log reports an error")

	print("%d checks, %d failures" % [checks, failures])
	quit(1 if failures else 0)
