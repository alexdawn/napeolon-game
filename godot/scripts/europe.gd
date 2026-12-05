## The one game the Godot client plays: Napoleonic Europe 1805 (the `napoleonic-europe` presets
## on maps/europe-naval.json). Shared by the main menu, the new-game screen, the quick start
## and the tests. The Rust side stays generic (the replay viewer still opens any log).
class_name Europe
extends RefCounted

const MAP := "maps/europe-naval.json"
const SAMPLE_LOG := "viewer/samples/europe-1805-s5.jsonl"
## [label, preset, description]; the middle length is the default.
const LENGTHS := [
	["Short", "napoleonic-europe-short", "Sudden death at 7 victory points (of 16)"],
	["Middle", "napoleonic-europe-middle", "Sudden death at 9 victory points (of 16)"],
	["Total domination", "napoleonic-europe-total", "No sudden death: conquest, or the round limit"],
]
const DEFAULT_LENGTH := 1
## Scenario difficulty labels (`difficulty` in the scenario's nations, preset round 4) when the
## options carry no `difficulty_label`.
const DIFFICULTY_LABELS := {"easy": "Easy", "normal": "Normal", "hard": "Hard", "very_hard": "Very hard"}
const DIFFICULTY_COLOURS := {"easy": Color("#7cc06a"), "normal": Color("#e9c46a"), "hard": Color("#ee9a3a"), "very_hard": Color("#e05a4a")}


static func preset(length: int) -> String:
	return str(LENGTHS[clampi(length, 0, LENGTHS.size() - 1)][1])


## The Europe entry of GameSession.options().maps ({} if missing).
static func map_options(options: Dictionary) -> Dictionary:
	for m in options.get("maps", []):
		if str(m.get("file", "")).ends_with(MAP.get_file()):
			return m
	return {}


## The 1805 scenario's major nations: [{nation, colour, difficulty, difficulty_label, blurb}].
## `difficulty` and `blurb` come from the scenario data when it has them (`nation_info`, added
## by the preset round 4 branch); without them the entries carry only the name (and colour).
static func nations(options: Dictionary) -> Array:
	var m := map_options(options)
	var sc: Array = m.get("scenarios", [])
	if sc.is_empty():
		return []
	var s: Dictionary = sc[0]
	var out := []
	var info: Array = s.get("nation_info", [])
	var names: Array = s.get("nations", [])
	for i in int(s.get("majors", names.size())):
		var e := {}
		if i < info.size() and info[i] is Dictionary:
			e = (info[i] as Dictionary).duplicate()
		elif i < names.size() and names[i] is Dictionary:
			e = (names[i] as Dictionary).duplicate()
		if not e.has("nation"):
			e["nation"] = str(e.get("name", names[i] if i < names.size() else "Seat %d" % (i + 1)))
		var d := str(e.get("difficulty", ""))
		if d != "" and str(e.get("difficulty_label", "")) == "":
			e["difficulty_label"] = DIFFICULTY_LABELS.get(d, d.capitalize())
		out.append(e)
	return out


## A GameSession request for Europe 1805: `seats` in nation order (majors only).
static func request(seats: Array, length := DEFAULT_LENGTH, difficulty := "", seed = null) -> Dictionary:
	var req := {"map": MAP, "seats": seats, "rules": {"preset": preset(length)}}
	if difficulty != "" and difficulty != "off":
		req["difficulty"] = difficulty
	if seed != null:
		req["seed"] = int(seed)
	return req
