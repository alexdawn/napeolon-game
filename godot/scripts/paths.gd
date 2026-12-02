## Where the game's data lives on disk (the Rust side reads files with real paths, not res://).
## From the source tree: the repository root (the parent of godot/). In an exported build: the
## directory of the executable, where tools/godot_export.sh puts maps/, docs/ and
## viewer/samples/; logs go to its runs/human/. STRATEGY_ROOT overrides both.
class_name Paths
extends RefCounted


static func repo_root() -> String:
	var env := OS.get_environment("STRATEGY_ROOT")
	if env != "":
		return env
	if OS.has_feature("template"):
		return OS.get_executable_path().get_base_dir()
	return ProjectSettings.globalize_path("res://").path_join("..").simplify_path()
