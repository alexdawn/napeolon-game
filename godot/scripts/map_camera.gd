## Pan and zoom for a MapView: wheel and pinch zoom at the cursor, drag (any button; left
## only once it moves) to pan, clamped to the map. `margins` is the screen area covered by UI
## (left, top, right, bottom) so fitting centres the map in what is left.
class_name MapCamera
extends Camera2D

signal clicked(screen_pos: Vector2)
signal hovered(screen_pos: Vector2)

var view: MapView
var margins := Rect2()  # position = (left, top), size = (right, bottom)
var min_zoom := 0.1
var max_zoom := 10.0

var _drag_from := Vector2.ZERO
var _dragging := false
var _pressed := false


func _viewport_size() -> Vector2:
	return get_viewport_rect().size


## Fit the whole map into the free screen area.
func fit() -> void:
	if view == null:
		return
	var rect := view.map_rect()
	# Never below 100 px (a tiny window, or the 64 px headless viewport).
	var free := (_viewport_size() - margins.position - margins.size).max(Vector2(100, 100))
	var z := minf(free.x / rect.size.x, free.y / rect.size.y) * 0.96
	min_zoom = z * 0.6
	max_zoom = z * 16.0
	# The free area's centre is offset from the screen centre by half the margin difference.
	var off := (margins.position - margins.size) * 0.5
	position = rect.get_center() - off / z
	set_zoom_level(z)


## Centre `point` (map coordinates) in the free screen area, zoomed to at least `min_factor`
## times the fit zoom (never zooming out).
func focus(point: Vector2, min_factor := 2.5) -> void:
	var fit_z := min_zoom / 0.6
	set_zoom_level(maxf(zoom.x, fit_z * min_factor))
	var off := (margins.position - margins.size) * 0.5
	position = point - off / zoom.x


func set_zoom_level(z: float) -> void:
	z = clampf(z, min_zoom, max_zoom)
	zoom = Vector2(z, z)
	if view:
		view.set_zoom(z)


func screen_to_map(p: Vector2) -> Vector2:
	return position + (p - _viewport_size() * 0.5) / zoom.x


func zoom_at(screen_pos: Vector2, factor: float) -> void:
	var before := screen_to_map(screen_pos)
	set_zoom_level(zoom.x * factor)
	position += before - screen_to_map(screen_pos)
	clamp_to_map()


func clamp_to_map() -> void:
	if view:
		var rect := view.map_rect()
		position = position.clamp(rect.position, rect.end)


## Feed unhandled input here. Returns true if the event was a map gesture.
func handle(event: InputEvent) -> bool:
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_WHEEL_UP and mb.pressed:
			zoom_at(mb.position, 1.15)
		elif mb.button_index == MOUSE_BUTTON_WHEEL_DOWN and mb.pressed:
			zoom_at(mb.position, 1.0 / 1.15)
		elif mb.button_index in [MOUSE_BUTTON_LEFT, MOUSE_BUTTON_MIDDLE, MOUSE_BUTTON_RIGHT]:
			if mb.pressed:
				_pressed = true
				_dragging = mb.button_index != MOUSE_BUTTON_LEFT
				_drag_from = mb.position
			else:
				if mb.button_index == MOUSE_BUTTON_LEFT and not _dragging and _pressed:
					clicked.emit(mb.position)
				_pressed = false
				_dragging = false
		else:
			return false
		return true
	if event is InputEventMouseMotion:
		var mm := event as InputEventMouseMotion
		if _pressed:
			if not _dragging and mm.position.distance_to(_drag_from) > 4.0:
				_dragging = true
			if _dragging:
				position -= mm.relative / zoom.x
				clamp_to_map()
		hovered.emit(mm.position)
		return true
	if event is InputEventMagnifyGesture:
		zoom_at(event.position, event.factor)
		return true
	if event is InputEventPanGesture:
		position += event.delta * 8.0 / zoom.x
		clamp_to_map()
		return true
	return false
