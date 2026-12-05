## Screenshot of the replay viewer on a log at its end, Chart tab (needs a display):
##   $GODOT --path godot -s res://tools/replay_shot.gd -- LOG OUT.png
extends SceneTree


func _initialize() -> void:
	_run.call_deferred()


func _run() -> void:
	var args := OS.get_cmdline_user_args()
	var rv: Node = load("res://scenes/replay.tscn").instantiate()
	root.add_child(rv)
	await process_frame
	rv.open_log(args[0])
	rv.seek(rv.replay.step_count())
	rv.tabs.current_tab = rv.TAB_CHART
	for i in 6:
		await process_frame
	await RenderingServer.frame_post_draw
	root.get_viewport().get_texture().get_image().save_png(args[1])
	quit()
