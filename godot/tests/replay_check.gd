## Headless replay check (M2): ReplayLog against the engine's own re-simulation of fresh game
## logs (written with reference states by the `replay_fixtures` binary into $REPLAY_FIXTURES),
## then the replay scene: seeking, stepping, turn jumps and playback drive the map colours and
## badges to the same numbers. Finally every sample log in viewer/samples replays cleanly.
## Run: tools/godot_check.sh   (exit code 0 on success)
extends SceneTree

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
		print("ok  %-20s %5d actions, %3d turn ends, %d positions vs engine" % [name, r.step_count(), r.turn_ends_checked(), positions.size()])

	# 2. The replay scene.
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
		# Playback: at the fastest speed, 0.3 s of frames advance about ten positions.
		scene.seek(0)
		scene.set_speed(scene.SPEEDS.size() - 1)
		scene.play()
		for f in 10:
			scene._process(0.03)
		var moved: int = scene.pos
		scene.stop()
		scene._process(1.0)
		check(moved >= 9 and moved <= 11 and scene.pos == moved, "%s playback advanced %d" % [name, moved])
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
	var bad := ReplayLog.open(sdir.path_join("does-not-exist.jsonl"), repo)
	check(not bad.is_ok() and bad.get_error() != "" and bad.step_count() == 0 and bad.state(3).is_empty(), "missing log reports an error")

	print("%d checks, %d failures" % [checks, failures])
	quit(1 if failures else 0)
