# Opens Krayumi's Godot export in Godot itself (CI's game export check): every animation
# of hero.tres, its frame count and rate, and the first frame's size (an AtlasTexture's
# size includes its trim margin: the uncut frame's).
extends SceneTree

func _init():
	var sf = load("res://hero.tres")
	if sf == null or not (sf is SpriteFrames):
		print("LOAD FAILED")
		quit(1)
		return
	for a in sf.get_animation_names():
		var t = sf.get_frame_texture(a, 0)
		var size = t.get_size()
		print("anim %s frames %d speed %.1f size %dx%d" % [a, sf.get_frame_count(a), sf.get_animation_speed(a), size.x, size.y])
	quit(0)
