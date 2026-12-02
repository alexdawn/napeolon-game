## Builds the project theme (res://theme/main_theme.tres): a dark-navy and parchment palette
## with gold accents, applied project-wide (project.godot, gui/theme/custom). Re-run after
## editing the palette:
##   $GODOT --headless --path godot -s res://tools/make_theme.gd
extends SceneTree

const NAVY := Color("#1a2433")
const NAVY_DEEP := Color("#111a26")
const NAVY_LIFT := Color("#263449")
const NAVY_HOVER := Color("#2f4260")
const EDGE := Color("#3a4a63")
const GOLD := Color("#d9b45a")
const TEXT := Color("#efe6d0")
const TEXT_DIM := Color("#b8b09a")
const TEXT_OFF := Color("#6f7480")
const PARCHMENT := Color("#f3ead2")
const INK := Color("#2a2416")


func box(bg: Color, border := Color.TRANSPARENT, bw := 0, radius := 5, pad := Vector4(10, 5, 10, 5)) -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	sb.bg_color = bg
	sb.border_color = border
	sb.set_border_width_all(bw)
	sb.set_corner_radius_all(radius)
	sb.content_margin_left = pad.x
	sb.content_margin_top = pad.y
	sb.content_margin_right = pad.z
	sb.content_margin_bottom = pad.w
	sb.anti_aliasing = true
	return sb


func _initialize() -> void:
	var t := Theme.new()
	t.default_font_size = 15
	# Panels.
	t.set_stylebox("panel", "PanelContainer", box(NAVY, EDGE, 1, 0, Vector4(6, 4, 6, 4)))
	t.set_stylebox("panel", "Panel", box(NAVY, EDGE, 1, 0))
	t.set_stylebox("panel", "TooltipPanel", box(PARCHMENT, GOLD.darkened(0.3), 1, 4, Vector4(8, 5, 8, 5)))
	t.set_color("font_color", "TooltipLabel", INK)
	t.set_stylebox("panel", "PopupPanel", box(NAVY, GOLD, 1, 6))
	t.set_stylebox("panel", "PopupMenu", box(NAVY, EDGE, 1, 4, Vector4(4, 4, 4, 4)))
	t.set_stylebox("hover", "PopupMenu", box(NAVY_HOVER, Color.TRANSPARENT, 0, 3))
	t.set_color("font_color", "PopupMenu", TEXT)
	t.set_color("font_hover_color", "PopupMenu", Color.WHITE)
	t.set_stylebox("embedded_border", "Window", box(NAVY, GOLD, 2, 6, Vector4(8, 32, 8, 8)))
	t.set_stylebox("embedded_unfocused_border", "Window", box(NAVY, EDGE, 2, 6, Vector4(8, 32, 8, 8)))
	t.set_color("title_color", "Window", GOLD)
	t.set_stylebox("panel", "AcceptDialog", box(NAVY, Color.TRANSPARENT, 0, 0))
	# Text.
	for c in ["Label", "CheckBox", "CheckButton", "LinkButton"]:
		t.set_color("font_color", c, TEXT)
	t.set_color("default_color", "RichTextLabel", TEXT)
	t.set_color("font_hover_color", "CheckBox", Color.WHITE)
	t.set_color("font_pressed_color", "CheckBox", TEXT)
	# Buttons.
	for c in ["Button", "OptionButton", "MenuButton"]:
		t.set_stylebox("normal", c, box(NAVY_LIFT, EDGE, 1))
		t.set_stylebox("hover", c, box(NAVY_HOVER, GOLD, 1))
		t.set_stylebox("pressed", c, box(NAVY_DEEP, GOLD, 1))
		t.set_stylebox("disabled", c, box(NAVY.darkened(0.15), EDGE.darkened(0.3), 1))
		t.set_stylebox("focus", c, box(Color.TRANSPARENT, GOLD.darkened(0.2), 1))
		t.set_color("font_color", c, TEXT)
		t.set_color("font_hover_color", c, Color.WHITE)
		t.set_color("font_pressed_color", c, GOLD)
		t.set_color("font_focus_color", c, TEXT)
		t.set_color("font_disabled_color", c, TEXT_OFF)
	# Inputs and lists.
	for c in ["LineEdit", "TextEdit"]:
		t.set_stylebox("normal", c, box(NAVY_DEEP, EDGE, 1, 4))
		t.set_stylebox("focus", c, box(NAVY_DEEP, GOLD, 1, 4))
		t.set_stylebox("read_only", c, box(NAVY, EDGE, 1, 4))
		t.set_color("font_color", c, TEXT)
		t.set_color("font_placeholder_color", c, TEXT_OFF)
		t.set_color("caret_color", c, GOLD)
		t.set_color("selection_color", c, NAVY_HOVER)
	t.set_stylebox("panel", "ItemList", box(NAVY_DEEP, EDGE, 1, 4, Vector4(4, 4, 4, 4)))
	t.set_stylebox("selected", "ItemList", box(NAVY_HOVER, Color.TRANSPARENT, 0, 3))
	t.set_stylebox("selected_focus", "ItemList", box(NAVY_HOVER, GOLD.darkened(0.3), 1, 3))
	t.set_stylebox("hovered", "ItemList", box(NAVY_LIFT, Color.TRANSPARENT, 0, 3))
	t.set_color("font_color", "ItemList", TEXT_DIM)
	t.set_color("font_selected_color", "ItemList", Color.WHITE)
	t.set_color("font_hovered_color", "ItemList", TEXT)
	t.set_stylebox("panel", "Tree", box(NAVY_DEEP, EDGE, 1, 4, Vector4(4, 4, 4, 4)))
	t.set_color("font_color", "Tree", TEXT)
	t.set_stylebox("selected", "Tree", box(NAVY_HOVER, Color.TRANSPARENT, 0, 3))
	# Tabs.
	t.set_stylebox("panel", "TabContainer", box(NAVY, EDGE, 1, 0, Vector4(6, 6, 6, 6)))
	t.set_stylebox("tab_selected", "TabContainer", box(NAVY, GOLD, 0, 4, Vector4(12, 5, 12, 5)))
	(t.get_stylebox("tab_selected", "TabContainer") as StyleBoxFlat).border_width_top = 2
	t.set_stylebox("tab_unselected", "TabContainer", box(NAVY_DEEP, EDGE, 0, 4, Vector4(12, 5, 12, 5)))
	t.set_stylebox("tab_hovered", "TabContainer", box(NAVY_LIFT, EDGE, 0, 4, Vector4(12, 5, 12, 5)))
	t.set_color("font_selected_color", "TabContainer", GOLD)
	t.set_color("font_unselected_color", "TabContainer", TEXT_DIM)
	t.set_color("font_hovered_color", "TabContainer", TEXT)
	# Sliders, separators, scrollbars.
	t.set_stylebox("slider", "HSlider", box(NAVY_DEEP, EDGE, 1, 3, Vector4(0, 3, 0, 3)))
	t.set_stylebox("grabber_area", "HSlider", box(GOLD.darkened(0.25), Color.TRANSPARENT, 0, 3, Vector4(0, 3, 0, 3)))
	t.set_stylebox("grabber_area_highlight", "HSlider", box(GOLD, Color.TRANSPARENT, 0, 3, Vector4(0, 3, 0, 3)))
	var sep := StyleBoxLine.new()
	sep.color = EDGE
	sep.thickness = 1
	t.set_stylebox("separator", "HSeparator", sep)
	for c in ["VScrollBar", "HScrollBar"]:
		t.set_stylebox("scroll", c, box(NAVY_DEEP, Color.TRANSPARENT, 0, 4, Vector4(2, 2, 2, 2)))
		t.set_stylebox("grabber", c, box(EDGE, Color.TRANSPARENT, 0, 4))
		t.set_stylebox("grabber_highlight", c, box(GOLD.darkened(0.3), Color.TRANSPARENT, 0, 4))
		t.set_stylebox("grabber_pressed", c, box(GOLD, Color.TRANSPARENT, 0, 4))
	DirAccess.make_dir_recursive_absolute("res://theme")
	var err := ResourceSaver.save(t, "res://theme/main_theme.tres")
	print("saved res://theme/main_theme.tres: ", error_string(err))
	quit(0 if err == OK else 1)
