## Decision panel (M3, the web viewer's panels.js): the line's headline and events, then the
## agent's trace: summary, candidates with scores (the chosen one marked), the plan as an
## outline, stats and any other fields. Data from ReplayLog.decision(k), already shaped in Rust.
class_name DecisionPanel
extends Tree

const MUTED := Color(0.7, 0.7, 0.68)
const CHOSEN := Color("#9ad17a")


func _init() -> void:
	columns = 3
	hide_root = true
	select_mode = Tree.SELECT_ROW
	column_titles_visible = false
	set_column_expand(0, true)
	set_column_expand(1, false)
	set_column_custom_minimum_width(1, 70)
	set_column_expand(2, false)
	set_column_custom_minimum_width(2, 90)
	add_theme_font_size_override("font_size", 13)


func show_decision(d: Dictionary) -> void:
	clear()
	var root := create_item()
	if d.is_empty():
		_row(root, "Setup: no action at this position.", "", "", MUTED)
		return
	_row(root, d.headline, "", "")
	_row(root, d.meta, "", "", MUTED)
	var evs: Array = d.get("events", [])
	if not evs.is_empty():
		var h := _row(root, "Events (%d)" % evs.size(), "", "", MUTED)
		for e in evs:
			_row(h, e, "", "")
	if not d.get("has_decision", false):
		_row(root, "No decision trace for this action.", "", "", MUTED)
		return
	var dh := _row(root, "Decision" + (" · %s" % d.agent if str(d.get("agent", "")) != "" else ""), "", "", MUTED)
	if str(d.get("summary", "")) != "":
		_row(dh, d.summary, "", "")
	var cands: Array = d.get("candidates", [])
	if not cands.is_empty():
		var ch := _row(root, "Candidates (%d, best first)" % cands.size(), "score", "note", MUTED)
		for c in cands:
			var score = c.get("score")
			var st := "—" if score == null else ("%.3f" % float(score)).rstrip("0").rstrip(".")
			var it := _row(ch, "%d. %s%s" % [c.rank, c.text, "  ✓" if c.chosen else ""], st, str(c.note),
				CHOSEN if c.chosen else Color.WHITE)
			it.set_tooltip_text(0, c.text)
			it.set_tooltip_text(2, str(c.note))
	if d.get("plan") != null:
		var ph := _row(root, "Plan", "", "", MUTED)
		_outline(ph, d.plan, 0)
		ph.collapsed = false
	var stats: Dictionary = d.get("stats", {})
	if not stats.is_empty():
		var sh := _row(root, "Stats", "", "", MUTED)
		for k in stats:
			_row(sh, k, str(stats[k]), "")
	if str(d.get("extra", "")) != "":
		var xh := _row(root, "Other fields", "", "", MUTED)
		for line in str(d.extra).split("\n"):
			_row(xh, line, "", "")
		xh.collapsed = true


func _row(parent: TreeItem, a: String, b: String, c: String, col := Color.WHITE) -> TreeItem:
	var it := create_item(parent)
	it.set_text(0, a)
	it.set_text(1, b)
	it.set_text(2, c)
	for k in 3:
		it.set_custom_color(k, col)
	it.set_text_alignment(1, HORIZONTAL_ALIGNMENT_RIGHT)
	return it


## A JSON value as nested rows; deep levels start collapsed.
func _outline(parent: TreeItem, v, depth: int) -> void:
	if v is Dictionary:
		for k in v:
			var x = v[k]
			if x is Dictionary or x is Array:
				var it := _row(parent, str(k), "", "", MUTED)
				_outline(it, x, depth + 1)
				it.collapsed = depth >= 1
			else:
				_row(parent, "%s: %s" % [k, _scalar(x)], "", "")
	elif v is Array:
		for i in v.size():
			var x = v[i]
			if x is Dictionary or x is Array:
				var it := _row(parent, "[%d]" % i, "", "", MUTED)
				_outline(it, x, depth + 1)
				it.collapsed = depth >= 1
			else:
				_row(parent, _scalar(x), "", "")
	else:
		_row(parent, _scalar(v), "", "")


static func _scalar(x) -> String:
	if x is float:
		return ("%.4f" % x).rstrip("0").rstrip(".")
	return str(x)
