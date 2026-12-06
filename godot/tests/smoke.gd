## Headless smoke test: the main menu (Napoleonic Europe 1805 over its map), then every map
## through MapData (Rust) and MapView, with node counts checked against the map JSON (parsed
## here independently) and MapData. Every map, not just Europe: the replay viewer still opens
## any log, so MapView must draw them all.
## Run: tools/godot_check.sh   (exit code 0 on success)
extends SceneTree

var failures := 0
var checks := 0


func check(ok: bool, what: String) -> void:
	checks += 1
	if not ok:
		failures += 1
		printerr("FAIL: ", what)


func _initialize() -> void:
	if not ClassDB.class_exists("MapData"):
		printerr("FAIL: MapData class missing: is godot/bin/libstrategy_godot.so built? (tools/godot_build.sh)")
		quit(1)
		return
	var dir := ProjectSettings.globalize_path("res://").path_join("../maps").simplify_path()
	var paths := MapData.list_maps(dir)
	check(paths.size() >= 13, "found %d maps in %s" % [paths.size(), dir])

	var main: Node = load("res://scenes/main.tscn").instantiate()
	root.add_child(main)
	await process_frame  # main._ready runs once the loop starts; it loads the Europe map
	check(main.view != null and main.data != null and main.data.is_ok() and main.data.get_name().contains("Europe"), "main menu over the Europe map")
	var labels := []
	for b in main.menu_box.get_children():
		if b is Button:
			labels.append(b.text)
	check(labels.has("New game") and labels.has("Load game") and labels.has("Replays") and main.find_child("Recent", true, false) is MenuButton,
		"main menu buttons: %s" % [labels])
	main.show_saves(true)
	check(main.load_box.visible and not main.menu_box.visible, "Load game lists the saves")
	main.show_saves(false)
	# The quick start: -- --play --nation britain --length short --ai greedy
	var qr: Dictionary = main.quick_request({"play": "", "nation": "brit", "length": "short", "ai": "greedy", "seed": "4"}, GameSession.options(dir.get_base_dir()))
	check(str(qr.map).ends_with("europe-naval.json") and str(qr.rules.preset) == "napoleonic-europe-short" and (qr.seats as Array).size() == 7
		and qr.seats[1].type == "human" and qr.seats[0].type == "ai" and int(qr.seed) == 4, "quick start request: %s" % qr)
	main.queue_free()
	var view_root := Node2D.new()
	root.add_child(view_root)
	var cam := MapCamera.new()
	view_root.add_child(cam)

	for i in paths.size():
		var path := paths[i]
		var fname := path.get_file()
		var json: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(path))
		var md := MapData.load(path, "")
		check(md.is_ok(), "%s loads: %s" % [fname, md.get_error()])
		if not md.is_ok():
			continue
		var n: int = json.territories.size()
		var nseas: int = json.get("seas", []).size()
		var shapes_file := FileAccess.file_exists(path.get_basename() + ".shapes.json")
		check(md.territory_count() == n, "%s territories %d == %d" % [fname, md.territory_count(), n])
		check(md.region_count() == json.regions.size(), "%s regions" % fname)
		check(md.sea_count() == nseas, "%s seas" % fname)
		check(md.adjacency().size() == json.adjacency.size(), "%s adjacency" % fname)
		check(md.coasts().size() == json.get("coasts", []).size(), "%s coasts" % fname)
		check(md.has_shapes() == shapes_file, "%s has_shapes" % fname)
		check(md.get_warnings().is_empty(), "%s warnings: %s" % [fname, md.get_warnings()])

		var pieces := 0
		var rings := 0
		var hits := 0
		for t in n:
			pieces += md.territory_piece_count(t)
			rings += md.territory_rings(t).size()
			if md.territory_at(md.territory_label_point(t)) == t:
				hits += 1
		check(hits == n, "%s: %d/%d label points hit their own territory" % [fname, hits, n])
		if shapes_file:
			check(pieces >= n and rings >= pieces, "%s pieces %d rings %d" % [fname, pieces, rings])
			check(md.land_edges().size() + md.sea_lanes().size() == json.adjacency.size(), "%s land + sea edges" % fname)
			check(not md.coast_lines().is_empty() and not md.region_border_lines().is_empty(), "%s border lines" % fname)

		# Build a MapView (as the play and replay scenes do) and count nodes.
		var view := MapView.new()
		view_root.add_child(view)
		view.build(md)
		cam.view = view
		cam.fit()
		check(view.territory_nodes.size() == n, "%s territory nodes" % fname)
		check(view.count_polygons() == pieces, "%s Polygon2D %d == pieces %d" % [fname, view.count_polygons(), pieces])
		# Sea zone shapes (maps with shapes and seas): one outline per cell, a polygon each.
		var cells := nseas if md.has_sea_cells() else 0
		var want_lines := rings + md.coast_lines().size() + md.region_border_lines().size() + cells
		if md.has_shapes() and nseas > 0:
			check(md.has_sea_cells() and view.sea_polys.size() == nseas, "%s sea cells %d" % [fname, view.sea_polys.size()])
			var ok_cells := 0
			for z in nseas:
				var zp := md.sea_position(z)
				if view.sea_at(zp, 1.0) == z:
					ok_cells += 1
			check(ok_cells == nseas, "%s: each sea point picks its sea (%d/%d)" % [fname, ok_cells, nseas])
		check(view.get_node("Outlines").get_child_count() == rings, "%s outline Line2D" % fname)
		check(view.lines.size() == want_lines, "%s Line2D %d == %d" % [fname, view.lines.size(), want_lines])
		check(view.territory_labels.size() == n and view.sea_labels.size() == nseas
			and view.region_labels.size() == md.region_count(), "%s labels" % fname)
		check(view.get_node("Labels").get_child_count() == n + nseas + md.region_count(), "%s label nodes" % fname)
		# Clicks: the label point of territory 0 resolves to 0 through the camera.
		cam.position = md.territory_label_point(0)
		var at := md.territory_at(cam.screen_to_map(cam.get_viewport_rect().size * 0.5))
		check(at == 0, "%s click at centre -> %d" % [fname, at])
		view.queue_free()
		print("ok  %-32s %3d territories %3d pieces %4d lines %2d seas%s" % [
			fname, n, pieces, view.lines.size(), nseas, "" if shapes_file else "  (nodes)"])

	print("%d checks, %d failures" % [checks, failures])
	quit(1 if failures else 0)
