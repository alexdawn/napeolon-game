## Recently opened game logs, newest first, persisted in user:// (a ConfigFile). Shared by the
## replay viewer and the map browser. Files that no longer exist are dropped when listed.
## Tests point `file` elsewhere so they don't touch the real list.
class_name RecentLogs
extends RefCounted

const MAX := 10

static var file := "user://recent_logs.cfg"


## The list, newest first, without entries whose file is gone.
static func list() -> PackedStringArray:
	var cfg := ConfigFile.new()
	if cfg.load(file) != OK:
		return PackedStringArray()
	var out := PackedStringArray()
	for p in cfg.get_value("recent", "logs", PackedStringArray()):
		if FileAccess.file_exists(p) and not out.has(p):
			out.append(p)
	return out


## Put `path` first (once), keep at most MAX, save. Returns the new list.
static func add(path: String) -> PackedStringArray:
	var l := list()
	var i := l.find(path)
	if i >= 0:
		l.remove_at(i)
	l.insert(0, path)
	if l.size() > MAX:
		l.resize(MAX)
	_save(l)
	return l


static func clear() -> void:
	_save(PackedStringArray())


static func _save(l: PackedStringArray) -> void:
	var cfg := ConfigFile.new()
	cfg.set_value("recent", "logs", l)
	cfg.save(file)


## Fill a PopupMenu with the list (file name as text, full path as tooltip and metadata).
## An empty list shows one disabled "No recent logs" item.
static func fill_menu(menu: PopupMenu) -> void:
	menu.clear()
	var l := list()
	if l.is_empty():
		menu.add_item("No recent logs")
		menu.set_item_disabled(0, true)
		return
	for i in l.size():
		menu.add_item(l[i].get_file())
		menu.set_item_metadata(i, l[i])
		menu.set_item_tooltip(i, l[i])
