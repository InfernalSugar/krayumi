# Cuts the wooden mannequin ("Wooden mannequin - Rigged" by jgilhutton, CC-BY) into the
# pieces the standard mannequin draws in place of its ellipsoids, and writes them to
# wood.bin. Each piece is put in its shape's own frame (along the bone, to the side,
# forward) and stretched to fill -1..1 on each, so the figure's proportions (heads tall,
# build) still come from the mannequin.
# blender -b "Woody Boy.blend" --python wood.py -- <out wood.bin>
import bpy, bmesh, sys, struct
from mathutils import Vector

out = sys.argv[sys.argv.index("--") + 1]
src = bpy.data.objects["Muñeco"]
arm = src.parent

# (piece, the vertex group it moves with, the bone whose direction is its first axis, or
# None for a piece that keeps the world's axes; the biggest part of that group is the piece)
PIECES = [
    ("pelvis", "hips", None), ("waist", "spine", None), ("chest", "chest", None),
    ("neck", "neck", "neck"), ("head", "head", None),
    ("upper_arm.L", "upper_arm.L", "upper_arm.L"), ("forearm.L", "forearm.L", "forearm.L"),
    ("upper_arm.R", "upper_arm.R", "upper_arm.R"), ("forearm.R", "forearm.R", "forearm.R"),
    ("thigh.L", "thigh.L", "thigh.L"), ("shin.L", "shin.L", "shin.L"), ("foot.L", "foot.L", "foot"),
    ("thigh.R", "thigh.R", "thigh.R"), ("shin.R", "shin.R", "shin.R"), ("foot.R", "foot.R", "foot"),
]


def rig(v):  # Blender (z up, facing -y) to the mannequin's (y up, facing +z)
    return Vector((v.x, v.z, -v.y))


# the mesh at rest, smoothed once, in triangles
me = src.data.copy()
tmp = bpy.data.objects.new("tmp", me)
bpy.context.scene.collection.objects.link(tmp)
sub = tmp.modifiers.new("s", "SUBSURF")
sub.levels = 1
dg = bpy.context.evaluated_depsgraph_get()
ev = tmp.evaluated_get(dg)
m2 = bpy.data.meshes.new_from_object(ev, preserve_all_data_layers=True, depsgraph=dg)
bm = bmesh.new()
bm.from_mesh(m2)
bmesh.ops.triangulate(bm, faces=bm.faces[:])
bm.verts.ensure_lookup_table()
deform = bm.verts.layers.deform.active
groups = {g.name: g.index for g in src.vertex_groups}
screws = {i for i, m in enumerate(src.data.materials) if m and m.name.startswith("Tornillos")}

# the connected parts
seen, parts = set(), []
for v in bm.verts:
    if v.index in seen:
        continue
    stack, comp = [v], []
    seen.add(v.index)
    while stack:
        x = stack.pop()
        comp.append(x)
        for e in x.link_edges:
            y = e.other_vert(x)
            if y.index not in seen:
                seen.add(y.index)
                stack.append(y)
    parts.append(comp)


def group_of(comp):
    count = {}
    for v in comp:
        for gi, w in v[deform].items():
            if w > 0.5:
                count[gi] = count.get(gi, 0) + 1
    return max(count, key=count.get) if count else None


bones = arm.data.bones
# the most triangles a piece keeps
MOST = {"head": 1000, "chest": 800, "pelvis": 1400, "waist": 500, "neck": 300, "foot": 500}
blob = bytearray()
blob += struct.pack("<I", len(PIECES))
for name, group, bone in PIECES:
    gi = groups[group]
    comps = [c for c in parts if group_of(c) == gi]
    # (the toes go with the foot)
    if name.startswith("foot"):
        side = name[-1]
        comps += [c for c in parts if group_of(c) == groups["toe." + side]]
    else:
        # (the biggest part that isn't a screw)
        def wood(c):
            ids = {v.index for v in c}
            return sum(1 for f in bm.faces if f.verts[0].index in ids and f.material_index not in screws)
        comps = [max(comps, key=wood)]
    vset = {v.index for c in comps for v in c}
    faces = [f for f in bm.faces if all(v.index in vset for v in f.verts)
             and f.material_index not in screws]
    # that piece on its own, made lighter (it keeps its shape: the outline is what's seen)
    pb = bmesh.new()
    vmap = {}
    for f in faces:
        for v in f.verts:
            if v.index not in vmap:
                vmap[v.index] = pb.verts.new(v.co)
        pb.faces.new([vmap[v.index] for v in f.verts])
    pm = bpy.data.meshes.new(name)
    pb.to_mesh(pm)
    pb.free()
    po = bpy.data.objects.new(name, pm)
    bpy.context.scene.collection.objects.link(po)
    want = MOST.get(name.split(".")[0], 700)
    if len(faces) > want:
        d = po.modifiers.new("d", "DECIMATE")
        d.ratio = want / len(faces)
    for p in pm.polygons:
        p.use_smooth = True
    dg = bpy.context.evaluated_depsgraph_get()
    pm2 = bpy.data.meshes.new_from_object(po.evaluated_get(dg), depsgraph=dg)
    pmb = bmesh.new()
    pmb.from_mesh(pm2)
    bmesh.ops.triangulate(pmb, faces=pmb.faces[:])
    pmb.verts.ensure_lookup_table()
    pmb.normal_update()
    vs = list(pmb.verts)
    tris = list(pmb.faces)
    # the frame: along the bone, to the side, forward (as the mannequin's own segments)
    if bone is None:
        ax, sd, fw = Vector((1, 0, 0)), Vector((0, 1, 0)), Vector((0, 0, 1))
    else:
        if bone == "foot":
            ax = Vector((0, -0.12, 1)).normalized()
        else:
            b = bones[bone]
            ax = (rig(b.tail_local) - rig(b.head_local)).normalized()
        ref = Vector((1, 0, 0)) if abs(ax.z) > 0.9 else Vector((0, 0, 1))
        sd = ax.cross(ref).normalized()
        fw = sd.cross(ax).normalized()
    pts = [rig(v.co) for v in vs]
    loc = [Vector((p.dot(ax), p.dot(sd), p.dot(fw))) for p in pts]
    lo = Vector([min(q[k] for q in loc) for k in range(3)])
    hi = Vector([max(q[k] for q in loc) for k in range(3)])
    c = (lo + hi) / 2
    h = (hi - lo) / 2
    index = {v.index: i for i, v in enumerate(vs)}
    pos = [Vector(((q[0] - c[0]) / h[0], (q[1] - c[1]) / h[1], (q[2] - c[2]) / h[2])) for q in loc]
    # normals in the stretched frame (the inverse transpose of the stretch)
    nrm = []
    for v in vs:
        n = rig(v.normal)
        n = Vector((n.dot(ax) * h[0], n.dot(sd) * h[1], n.dot(fw) * h[2]))
        nrm.append(n.normalized())
    out_tris = []
    for f in tris:
        a, b2, c2 = (index[v.index] for v in f.verts)
        # (the winding as seen from outside, whatever the frame's handedness)
        out_tris.append((a, b2, c2))
    print(f"{name}: {len(vs)} verts, {len(out_tris)} tris, half size {tuple(round(x, 3) for x in h)}")
    nb = name.encode()
    blob += struct.pack("<B", len(nb)) + nb
    blob += struct.pack("<II", len(pos), len(out_tris))
    for p in pos:
        blob += struct.pack("<3h", *(max(-32767, min(32767, round(x * 30000))) for x in p))
    for n in nrm:
        blob += struct.pack("<3b", *(max(-127, min(127, round(x * 127))) for x in n))
    for t in out_tris:
        blob += struct.pack("<3H", *t)
open(out, "wb").write(blob)
print("WROTE", out, len(blob))
