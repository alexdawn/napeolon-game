## Screenshots of the play scene in a few states, for eyeballing the UI (needs a display):
##   $GODOT --path godot -s res://tools/play_shots.gd -- OUT_DIR [SEAT]
## Europe (naval preset) as France (or the seat given second) against greedy: an AI battle in the battle modal (watch
## mode, with the dice), the income layer, a ship group selected, the supply layer, the news
## stack and a story.
extends SceneTree

var out := "/tmp"
var human_seat := 0


func _initialize() -> void:
	var args := OS.get_cmdline_user_args()
	if not args.is_empty():
		out = args[0]
	if args.size() > 1:
		human_seat = int(args[1])
	_run.call_deferred()


func shot(name: String) -> void:
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	root.get_viewport().get_texture().get_image().save_png(out.path_join(name + ".png"))
	print("saved ", name)


func frames(n: int) -> void:
	for i in n:
		await process_frame


func _run() -> void:
	var scene: Node = load("res://scenes/play.tscn").instantiate()
	root.add_child(scene)
	await frames(2)
	var seats := []
	for i in 7:
		seats.append({"type": "human", "name": "Ann"} if i == human_seat else {"type": "ai", "spec": "greedy"})
	var e: String = scene.start({"map": "maps/europe-naval.json", "seed": 5, "rules": {"preset": "napoleonic-europe"}, "seats": seats})
	if e != "":
		print("start: ", e)
		quit(1)
		return
	scene.set_speed(2)
	var got_watch := false
	var got_group := false
	var got_income := false
	var got_battle := 0
	var got_news := false
	var attacked := false
	for i in 20000:
		await process_frame
		if scene.battle_layer.visible and scene.battle_layer.has_meta("watch") and not got_watch and scene.battle_view.dice.is_playing():
			await frames(6)
			await shot("watch_battle_dice")
			await frames(40)
			await shot("watch_battle")
			got_watch = true
		if not got_news and scene.news.box.get_child_count() > 0:
			await shot("news")
			scene.news.open_story(scene.news.items.size() - 1)
			await shot("news_story")
			scene.news.close_story()
			got_news = true
		if scene.can_act() and str(scene.prompt.phase) == "reinforce" and not got_income:
			scene.set_income(true)
			await frames(3)
			await shot("income")
			scene.set_forage(true)
			await frames(3)
			await shot("forage")
			scene.set_forage(false)
			got_income = true
		if scene.can_act() and str(scene.prompt.phase) == "attack" and not got_group:
			var zones: Array = scene._own_ship_zones()
			if not zones.is_empty():
				scene.click_sea(int(zones[0]))
				await frames(3)
				await shot("ship_group")
				scene.cancel()
				got_group = true
		if scene.levelup_layer.visible:
			await shot("level_up")
		if scene.can_act() and str(scene.prompt.phase) in ["battle", "join"] and scene.battle_layer.visible:
			got_battle += 1
			if got_battle in [1, 3]:
				await frames(60)
				await shot("human_battle_%d" % got_battle)
			scene.confirm()
			continue
		if scene.can_act() and scene.battle_layer.visible and scene.battle_layer.has_meta("result"):
			await frames(60)
			await shot("human_battle_result")
			scene.confirm()
			continue
		if scene.can_act() and str(scene.prompt.phase) == "attack" and got_group and not attacked:
			for m in scene.prompt.get("marches", []):
				for t in m.get("to", []):
					if t.attack and not attacked:
						scene.sel_army = int(m.marshal)
						scene.click_territory(int(t.to))
						scene.confirm()
						attacked = true
			if attacked:
				continue
		if scene.can_act() and got_watch and got_group and got_income and (got_battle > 0 or i > 15000):
			break
		if scene.can_act():
			# Play on quickly: end the phase.
			if scene.levelup_layer.visible:
				scene.levelup_layer.visible = false
			if scene.prompt.get("can_end") != null:
				scene.end_phase(true)
			elif scene.offers_kind("bank"):
				scene.act({"kind": "bank"})
			elif scene.prompt.get("battle") != null:
				scene.confirm()
	scene.abandon()
	quit()
