"""Blender --background --factory-startup --python soldier.py [-- --distant] [-- --preview out.png]

One infantry body with interchangeable gear, as rigid pieces that overlap at
rounded joints. Each piece is local to one joint of the game's own rig (see
soldier.rs, `Joint`), so elbows and knees exist no matter which retail
skeleton plays the clip. Colours are material names. The game picks the
palette. Vertex colour carries baked occlusion and cloth mottling.
"""
import bmesh, bpy, json, math, struct, sys
from mathutils import Matrix, Vector, noise
from mathutils.bvhtree import BVHTree
from pathlib import Path

FAR = "--distant" in sys.argv
bpy.ops.wm.read_factory_settings(use_empty=True)
MATERIALS = ["cloth", "cloth2", "armor", "web", "skin", "boot", "glove", "steel",
             "grip", "glass", "band", "head", "scarf", "hair", "pack", "bomb", "check"]
PELVIS, CHEST, HEAD, UPPER_L, FORE_L, HAND_L, UPPER_R, FORE_R, HAND_R, \
    THIGH_L, SHIN_L, FOOT_L, THIGH_R, SHIN_R, FOOT_R, GUN = range(16)
X, Y, Z = Vector((1, 0, 0)), Vector((0, 1, 0)), Vector((0, 0, 1))


def frame(pos, x, y, z):
    m = Matrix([x, y, z]).transposed().to_4x4()
    m.translation = pos
    return m


# Preview and occlusion pose: a T pose at game scale, facing +X.
REST = {PELVIS: frame((0, 0, 7.55), X, Y, Z), CHEST: frame((0, 0, 9.92), Z, X, Y),
        HEAD: frame((0, 0, 12.04), Z, X, Y), GUN: frame((.9, -5.65, 11), -Y, -Z, X)}
for s, (u, f, h, t, k, a) in {1: (3, 4, 5, 9, 10, 11), -1: (6, 7, 8, 12, 13, 14)}.items():
    out, side = Vector((0, s, 0)), Vector((0, 0, s))
    REST[u] = frame((0, s*1.62, 11.18), out, -X, side)
    REST[f] = frame((0, s*3.55, 11.18), out, -X, side)
    REST[h] = frame((0, s*5.4, 11.18), out, -X, side)
    REST[t] = frame((0, s*.72, 7.55), -Z, X, Vector((0, -s, 0))) if s > 0 else frame((0, -.72, 7.55), -Z, X, Vector((0, 1, 0)))
    REST[k] = frame((0, s*.72, 4.1), -Z, X, Vector((0, -1, 0)))
    REST[a] = frame((0, s*.72, .71), -Z, X, Vector((0, -1, 0)))
    REST[t] = frame((0, s*.72, 7.55), -Z, X, Vector((0, -1, 0)))

pieces = []


def mesh_from(bm, color, joint, kit, sharp=38, fold=0.):
    if fold and not FAR:
        for v in bm.verts:
            p = REST[joint] @ v.co
            n = noise.noise(p * .95 + Vector((3.1, 7.7, 1.3))) + .5 * noise.noise(p * 2.3)
            v.co += v.normal * (n * fold)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    me = bpy.data.meshes.new("part")
    bm.to_mesh(me)
    bm.free()
    for p in me.polygons:
        p.use_smooth = True
    me.set_sharp_from_angle(angle=math.radians(sharp))
    pieces.append((me, color, joint, kit))


def loft(joint, color, rings, kit="body", sides=12, fold=0., square=2., round_ends=(True, True), min_far=False):
    """Rings along local X: (x, ry, rz[, cy, cz]). Ends close with a dome."""
    if FAR:
        sides = max(6, sides // 2)
    rings = [(r + (0, 0))[:5] for r in rings]
    def dome(r, d):
        x, a, b, cy, cz = r
        k = min(a, b)
        steps = [(.55, .84), (.88, .47)] if not FAR else [(.6, .75)]
        return [(x + d*k*s, a*c, b*c, cy, cz) for s, c in steps]
    if round_ends[0]:
        rings = dome(rings[0], -1)[::-1] + rings
    if round_ends[1]:
        rings = rings + dome(rings[-1], 1)
    bm = bmesh.new()
    loops = []
    for x, a, b, cy, cz in rings:
        loop = []
        for j in range(sides):
            t = (j + .5) * math.tau / sides
            c, s = math.cos(t), math.sin(t)
            e = 2 / square
            loop.append(bm.verts.new((x, cy + a*math.copysign(abs(c)**e, c), cz + b*math.copysign(abs(s)**e, s))))
        loops.append(loop)
    for p, q in zip(loops, loops[1:]):
        for j in range(sides):
            bm.faces.new((p[j], p[(j+1) % sides], q[(j+1) % sides], q[j]))
    bm.faces.new(loops[0][::-1])
    bm.faces.new(loops[-1])
    bm.normal_update()
    mesh_from(bm, color, joint, kit, 62, fold)


def box(joint, color, at, size, kit="body", bevel=.12, turn=None, detail=False):
    if FAR and (detail or max(size) < .55):
        return
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1)
    m = Matrix.Diagonal((*size, 1))
    if turn:
        m = Matrix.Rotation(math.radians(turn[1]), 4, turn[0]) @ m
    bmesh.ops.transform(bm, matrix=Matrix.Translation(at) @ m, verts=bm.verts)
    if not FAR and bevel:
        bmesh.ops.bevel(bm, geom=bm.edges[:], offset=min(bevel, .42*min(size)), segments=2, affect="EDGES", profile=.6)
    mesh_from(bm, color, joint, kit, 50)


def ball(joint, color, at, r, kit="body", squash=(1, 1, 1), fold=0., u=12, v=8, cut=None):
    if FAR:
        u, v = 7, 5
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=u, v_segments=v, radius=r)
    # The pole along local X, up for the head.
    bmesh.ops.transform(bm, matrix=Matrix.Translation(at) @ Matrix.Diagonal((*squash, 1)) @ Matrix.Rotation(math.pi/2, 4, "Y"), verts=bm.verts)
    if cut is not None:
        low = [q for q in bm.verts if q.co.x < cut]
        for q in low:
            q.co.x = cut + .12*(q.co.x - cut)
    bm.normal_update()
    mesh_from(bm, color, joint, kit, 60, fold)


# ---- body -------------------------------------------------------------
loft(PELVIS, "cloth", [(-.55, .82, 1.06), (.1, .96, 1.24), (.95, .9, 1.16)], fold=.05)
# That ran along local X; the pelvis frame has Z up, so turn it.
pieces[-1][0].transform(Matrix.Rotation(-math.pi/2, 4, "Y") @ Matrix.Identity(4))
loft(PELVIS, "web", [(.72, 1.02, 1.28), (1.06, 1.0, 1.26)], round_ends=(False, False), square=2.4)
pieces[-1][0].transform(Matrix.Rotation(-math.pi/2, 4, "Y"))

loft(CHEST, "cloth", [(-1.35, .88, 1.14), (-.5, .94, 1.22), (.45, 1.02, 1.42), (1.1, .92, 1.42), (1.56, .66, .95)], fold=.05, sides=16, square=2.2)
loft(CHEST, "skin", [(1.5, .5, .55, .02), (2.35, .48, .52, .08)], sides=10)
loft(HEAD, "skin", [(.2, .56, .56, .22), (.62, .78, .7, .1), (1.12, .86, .78, .02), (1.42, .8, .73)], sides=12)
ball(HEAD, "skin", (.92, .92, 0), .2, squash=(1.3, .8, .7), u=8, v=6)
for s in (-1, 1):
    ball(HEAD, "skin", (.95, -.02, s*.79), .2, squash=(1.2, .8, .4), u=8, v=6)
    ball(HEAD, "hair", (1.14, .78, s*.3), .11, squash=(.6, .5, 1.2), u=6, v=5)

for u, f, h, t, k, a, s in ((3, 4, 5, 9, 10, 11, 1), (6, 7, 8, 12, 13, 14, -1)):
    loft(u, "cloth", [(.02, .58, .57), (.55, .57, .55), (1.3, .5, .49), (1.94, .47, .46)], fold=.05)
    loft(u, "band", [(.6, .64, .62), (1.06, .6, .58)], round_ends=(False, False), square=2.2)
    loft(f, "cloth", [(0, .5, .49), (.55, .52, .5), (1.2, .44, .42), (1.62, .38, .36)], fold=.04)
    loft(f, "glove", [(1.4, .49, .47), (1.8, .42, .4)], round_ends=(False, True), sides=12)
    # Curled hand: palm, finger roll and thumb.
    box(h, "glove", (.42, 0, 0), (.86, .52, .74), bevel=.2)
    box(h, "glove", (.8, -.26, 0), (.44, .62, .7), bevel=.2)
    ball(h, "glove", (.42, -.24, s*.34), .2, squash=(1.6, .9, .9), u=8, v=6)
    loft(t, "cloth", [(-.05, .86, .78), (.8, .84, .76), (2.1, .69, .64), (3.42, .57, .54)], fold=.07)
    loft(k, "cloth", [(0, .61, .57), (.75, .68, .6, -.08), (1.9, .56, .5, -.04), (2.6, .5, .48)], fold=.06)
    loft(k, "boot", [(1.95, .6, .56), (2.45, .56, .53), (3.3, .5, .47)], round_ends=(False, True))
    # Boot: ankle, vamp, toe and a separate sole.
    loft(a, "boot", [(-.35, .5, .47), (.1, .54, .5)], sides=12)
    box(a, "boot", (.22, .42, 0), (.66, 1.85, .92), bevel=.27)
    ball(a, "boot", (.3, 1.22, 0), .5, squash=(.72, .95, .98), u=10, v=7)
    box(a, "grip", (.6, .5, 0), (.22, 2.25, 1.06), bevel=.1)

# ---- shared field gear --------------------------------------------------
V = "vest"
loft(CHEST, "armor", [(-.95, 1.12, 1.34, .02), (-.1, 1.18, 1.44, .03), (.75, 1.2, 1.5, .03), (1.32, 1.02, 1.22, .02)], V, sides=18, square=2.9, round_ends=(False, True))
for s in (-1, 1):
    box(CHEST, "web", (1.28, .02, s*.98), (.62, 1.86, .5), V, bevel=.16)
    box(CHEST, "web", (.78, 1.2, s*.52), (.78, .2, .62), V, bevel=.08, detail=True)
for i, z in enumerate((-.92, -.31, .31, .92)):
    box(CHEST, "web", (-.32, 1.32 - .1*(abs(z) > .5), z), (.98, .46, .54), V, bevel=.12)
    box(CHEST, "cloth2", (.08, 1.4 - .1*(abs(z) > .5), z), (.3, .44, .57), V, bevel=.08, detail=True)
box(CHEST, "grip", (.95, 1.15, -1.08), (.7, .36, .3), V, bevel=.1)
loft(CHEST, "grip", [(1.3, .045, .045, 1.05, -1.1), (2.35, .03, .03, .95, -1.12)], V, sides=5)
for t, s in ((THIGH_L, -1), (THIGH_R, 1)):
    box(t, "web", (1.35, .1, s*.8), (1.15, .92, .34), V, bevel=.13)
for k in (SHIN_L, SHIN_R):
    ball(k, "armor", (.02, .52, 0), .52, V, squash=(1.12, .5, .95), u=10, v=7)
    box(k, "web", (.05, 0, 0), (.2, 1.3, 1.24), V, bevel=.06, detail=True)

P = "pack"
box(CHEST, "pack", (.1, -1.62, 0), (2.25, 1.02, 2.05), P, bevel=.32)
box(CHEST, "pack", (-.35, -2.22, 0), (1.15, .42, 1.5), P, bevel=.18)
for s in (-1, 1):
    box(CHEST, "pack", (-.35, -1.55, s*1.16), (1.2, .7, .42), P, bevel=.16)
    box(CHEST, "web", (.3, -2.14, s*.5), (1.7, .1, .16), P, detail=True)
loft(CHEST, "cloth2", [(-1.15, .38, .38, -1.55, 0), (1.15, .38, .38, -1.55, 0)], P, sides=10)
pieces[-1][0].transform(Matrix.Translation((1.42, -1.55, 0)) @ Matrix.Rotation(math.pi/2, 4, "Y") @ Matrix.Translation((0, 1.55, 0)))

R = "rig"   # Chest rig over loose clothes.
loft(CHEST, "scarf", [(-1.75, 1.08, 1.34), (-1.1, 1.06, 1.3), (-.2, 1.08, 1.36)], R, fold=.09, sides=16, round_ends=(False, False))
loft(PELVIS, "cloth", [(-1.35, 1.12, 1.36), (-.5, 1.1, 1.34), (.5, 1.02, 1.28)], R, fold=.1, sides=16, round_ends=(False, False))
pieces[-1][0].transform(Matrix.Rotation(-math.pi/2, 4, "Y"))
for z in (-.84, -.28, .28, .84):
    box(CHEST, "web", (-.1, 1.22 - .12*(abs(z) > .5), z), (1.12, .42, .5), R, bevel=.1, turn=("X", 0))
for s in (-1, 1):
    box(CHEST, "web", (.95, .1, s*.8), (1.25, 2.1, .24), R, bevel=.07)
loft(CHEST, "web", [(-.34, 1.12, 1.4), (0, 1.13, 1.42)], R, round_ends=(False, False), sides=16)

J = "jacket"
loft(CHEST, "cloth2", [(-1.9, 1.05, 1.32), (-.6, 1.05, 1.36), (.5, 1.13, 1.53), (1.15, 1.02, 1.52), (1.6, .74, 1.05)], J, fold=.07, sides=18, round_ends=(False, True))
loft(CHEST, "cloth2", [(1.5, .74, .8), (1.95, .8, .84)], J, round_ends=(False, False))
box(CHEST, "web", (-.35, 1.07, 0), (2.7, .09, .13), J, bevel=.03, detail=True)

B = "bomb"
for z in (-.96, -.48, 0, .48, .96):
    loft(CHEST, "bomb", [(-.85, .23, .23, 1.2 - .13*abs(z), z), (.6, .23, .23, 1.2 - .13*abs(z), z)], B, sides=9)
for x in (-.5, .3):
    loft(CHEST, "web", [(x - .09, 1.27, 1.5), (x + .09, 1.27, 1.5)], B, round_ends=(False, False), sides=16)
box(CHEST, "grip", (1., 1.12, 0), (.42, .34, .62), B)
ball(CHEST, "band", (1.05, 1.32, .15), .11, B, u=6, v=5)

H = "heavy"
box(CHEST, "steel", (.1, -1.75, 0), (2.7, .5, 2.2), H, bevel=.12)
for s in (-1, 1):
    loft(CHEST, "pack", [(-1.2, .52, .52, -2.05, s*.62), (1.65, .52, .52, -2.05, s*.62)], H, sides=12)
    loft(CHEST, "band", [(1.2, .55, .55, -2.05, s*.62), (1.5, .55, .55, -2.05, s*.62)], H, round_ends=(False, False), sides=12)
    ball((UPPER_L, UPPER_R)[s < 0], "armor", (.14, 0, 0), .86, H, squash=(.95, 1, 1))


# ---- what sets one trade apart from another -----------------------------
def skirt(kit, color, low, wide, fold=.08):
    """Coat tails hang from the thighs, so they part with every stride."""
    for t, s in ((THIGH_L, 1), (THIGH_R, -1)):
        loft(t, color, [(-.4, 1.0, .9), (.8, 1.08*wide, .98*wide), (low, 1.2*wide, 1.05*wide)], kit, fold=fold, sides=14, round_ends=(True, False))

K = "coat"
loft(CHEST, "cloth2", [(-1.9, 1.05, 1.34), (-.6, 1.06, 1.38), (.5, 1.14, 1.55), (1.15, 1.03, 1.54), (1.6, .74, 1.05)], K, fold=.05, sides=18, round_ends=(False, True))
loft(CHEST, "scarf", [(1.45, .8, .86), (1.98, .86, .9)], K, round_ends=(False, False))
loft(CHEST, "web", [(-1.62, 1.12, 1.42), (-1.25, 1.12, 1.42)], K, round_ends=(False, False), sides=16)
for x in (-.7, 0, .7):
    for z in (-.36, .36):
        ball(CHEST, "bomb", (x, 1.12, z), .1, K, u=6, v=4)
skirt(K, "cloth2", 3.0, 1.)

K = "suit"
loft(CHEST, "cloth2", [(-2.2, 1.0, 1.28), (-.6, 1.0, 1.3), (.5, 1.09, 1.47), (1.15, .98, 1.46), (1.58, .7, 1.0)], K, sides=18, round_ends=(False, True))
box(CHEST, "scarf", (.85, 1.02, 0), (1.5, .14, .62), K, bevel=.05)
box(CHEST, "bomb", (.62, 1.1, 0), (1.7, .1, .2), K, bevel=.03)

K = "cape"
loft(CHEST, "scarf", [(-2.4, .5, 1.75, -1.0), (-.8, .62, 1.66, -.8), (.7, .8, 1.62, -.45), (1.35, .92, 1.42, -.1), (1.85, .72, .95, 0)], K, fold=.12, sides=16, round_ends=(False, False))

K = "ghillie"
import random as _r
_r.seed(3)
loft(CHEST, "head", [(-2.2, .72, 1.62, -.75), (-.6, .85, 1.62, -.6), (.8, 1.02, 1.62, -.25), (1.6, .9, 1.2, 0)], K, fold=.2, sides=16, round_ends=(False, False))
for i in range(30):
    a, x = _r.uniform(.25, math.tau - .25) - math.pi/2, _r.uniform(-2.2, 1.4)
    y, z = math.sin(a), math.cos(a)
    if y > .55: continue
    box(CHEST, ("scarf", "pack", "head")[i % 3], (x, .98*y - .45, 1.6*z), (_r.uniform(.8, 1.3), .1, .3), K, bevel=.04, turn=("ZYX"[i % 3], _r.uniform(-32, 32)))
for u in (UPPER_L, UPPER_R):
    for i in range(5):
        a = i*math.tau/5
        box(u, ("scarf", "pack")[i % 2], (.6 + .16*i, .66*math.cos(a), .66*math.sin(a)), (1., .1, .28), K, bevel=.04, turn=("Z", 14*(-1)**i))

K = "rockets"   # Three spare rounds in a frame.
box(CHEST, "web", (-.2, -1.35, 0), (2.3, .3, 1.7), K, bevel=.08)
for z, h in ((-.8, .5), (0, 1.2), (.8, .5)):
    loft(CHEST, "armor", [(-1.8, .3, .3, -1.75, z), (1.5 + h, .3, .3, -1.75, z)], K, sides=9, round_ends=(False, False))
    loft(CHEST, "bomb", [(1.5 + h, .52, .52, -1.75, z), (2.1 + h, .5, .5, -1.75, z), (3.2 + h, .07, .07, -1.75, z)], K, sides=10)
    for t in (0, 1):
        box(CHEST, "steel", (-1.7, -1.75, z), (.5, (.8, .06)[t], (.06, .8)[t]), K, bevel=.02, detail=True)

K = "tanks"   # Pressure bottles with a hose to the front.
for s in (-1, 1):
    loft(CHEST, "band" if s > 0 else "bomb", [(-1.4, .55, .55, -1.72, s*.6), (1.3, .55, .55, -1.72, s*.6)], K, sides=12)
    loft(CHEST, "steel", [(1.55, .16, .16, -1.72, s*.6), (2.1, .2, .2, -1.72, s*.6)], K, sides=8)
box(CHEST, "steel", (2.0, -1.72, 0), (.16, .18, 1.3), K, bevel=.05)
box(CHEST, "web", (0, -1.15, 0), (2.2, .26, 1.7), K, bevel=.08)
loft(CHEST, "grip", [(-1.2, .13, .13, .6, 1.42), (.3, .13, .13, .8, 1.36), (1.5, .13, .13, -.5, 1.0)], K, sides=7)

K = "drum"   # Ammunition for the big gun.
loft(CHEST, "armor", [(-.62, 1.3, 1.3, 0, 0), (.62, 1.3, 1.3, 0, 0)], K, sides=18)
pieces[-1][0].transform(Matrix.Translation((.1, -2.0, 0)) @ Matrix.Rotation(math.pi/2, 4, "Z"))
loft(CHEST, "band", [(-.2, 1.36, 1.36, 0, 0), (.2, 1.36, 1.36, 0, 0)], K, sides=18, round_ends=(False, False))
pieces[-1][0].transform(Matrix.Translation((.1, -2.0, 0)) @ Matrix.Rotation(math.pi/2, 4, "Z"))
for i in range(7):   # The belt comes round the right hip.
    a = -2.2 + i*.36
    box(CHEST, "bomb", (-1.15 - .08*i, 1.55*math.sin(a) + .1, -1.66*math.cos(a)), (.62, .3, .3), K, bevel=.05)
for u in (UPPER_L, UPPER_R):
    ball(u, "armor", (.1, 0, 0), .95, K, squash=(1, 1, 1.05))
    loft(u, "armor", [(.5, .74, .74), (1.5, .64, .64)], K, round_ends=(False, False), sides=12)

K = "terminal"   # A computer worn on the chest, lid open.
box(CHEST, "grip", (-.75, 1.95, 0), (.2, 1.5, 2.1), K, bevel=.06)
box(CHEST, "grip", (-.1, 2.85, 0), (1.5, .16, 2.1), K, bevel=.06, turn=("Z", -18))
box(CHEST, "glass", (-.08, 2.75, 0), (1.25, .1, 1.8), K, bevel=.03, turn=("Z", -18))
for s in (-1, 1):
    box(CHEST, "web", (.35, 1.1, s*.8), (2.1, .14, .18), K, bevel=.04)
box(CHEST, "pack", (.1, -1.5, 0), (1.9, .8, 1.7), K, bevel=.2)
loft(CHEST, "steel", [(1., .05, .05, -1.6, -.65), (4.6, .03, .03, -1.7, -.7)], K, sides=5)

K = "sash"
loft(CHEST, "scarf", [(-1.9, 1.0, 1.24), (-1.2, 1.0, 1.26)], K, sides=16, round_ends=(False, False))
box(CHEST, "scarf", (.2, .92, 0), (.36, .3, 2.9), K, bevel=.08, turn=("Y", 48))
box(THIGH_L, "scarf", (.9, .5, .85), (2.3, .7, .12), K, bevel=.05)
for t in (THIGH_R,):
    box(t, "grip", (1.3, .1, .8), (1.2, .6, .3), K, bevel=.1)

K = "belts"   # Crossed ammunition belts over a bare chest.
for s in (-1, 1):
    for i in range(8):
        f = i/7*2 - 1
        box(CHEST, "bomb", (.25 + 1.05*f*s, 1.1 - .22*f*f, 1.02*f), (.3, .28, .34), K, bevel=.06, turn=("Y", -45*s))
loft(CHEST, "web", [(-1.75, 1.0, 1.26), (-1.35, 1.0, 1.26)], K, sides=16, round_ends=(False, False))
box(THIGH_R, "grip", (1.3, .1, .82), (1.3, .62, .34), K, bevel=.1)
box(SHIN_L, "steel", (.9, -.1, .66), (1.3, .34, .14), K, bevel=.05)

K = "satchel"
box(CHEST, "pack", (-2.05, .1, 1.62), (1.35, 1.7, .62), K, bevel=.16)
box(CHEST, "web", (-1.75, .1, 1.98), (.6, 1.5, .1), K, bevel=.04)
box(CHEST, "web", (0, 1.05, 0), (.22, .16, 3.4), K, bevel=.05, turn=("Y", 50))
box(CHEST, "web", (0, -1.05, 0), (.22, .16, 3.4), K, bevel=.05, turn=("Y", 50))
loft(CHEST, "scarf", [(-.16, .55, .55, -1.35, -.5), (.16, .55, .55, -1.35, -.5)], K, sides=12)

K = "apron"
loft(CHEST, "armor", [(-1.8, 1.1, 1.16, .06), (.5, 1.12, 1.1, .08)], K, sides=16, square=2.6, round_ends=(False, False))
for t in (THIGH_L, THIGH_R):
    box(t, "armor", (1., .92, 0), (2.6, .14, 1.5), K, bevel=.06)
box(CHEST, "steel", (-1.6, .2, 1.4), (.9, .3, .2), K, bevel=.06)
box(CHEST, "web", (-1.45, 0, 0), (.36, 2.4, 2.8), K, bevel=.1)

K = "harness"
for s in (-1, 1):
    box(CHEST, "web", (.1, 1.0, s*.72), (2.9, .2, .26), K, bevel=.06)
    box(CHEST, "web", (.1, -1.0, s*.72), (2.9, .2, .26), K, bevel=.06)
    box((THIGH_L, THIGH_R)[s < 0], "web", (.8, 0, 0), (.26, 1.75, 1.6), K, bevel=.08)
box(CHEST, "bomb", (.1, 1.05, 0), (.5, .3, 1.7), K, bevel=.1)
loft(CHEST, "bomb", [(.9, .3, .52, .75), (1.75, .34, .62, .55)], K, sides=12)

# ---- one big thing to know a man by from the air ------------------------
K = "dish"   # A satellite dish on a folding mast.
box(CHEST, "grip", (0, -1.6, 0), (2.3, .9, 2.0), K, bevel=.16)
loft(CHEST, "steel", [(1.0, .13, .13, -1.7), (3.3, .11, .11, -2.0)], K, sides=7)
loft(CHEST, "armor", [(-.1, .25, .25), (.12, 1.0, 1.0), (.5, 1.75, 1.75), (.95, 2.25, 2.25)], K, sides=18, round_ends=(False, False))
pieces[-1][0].transform(Matrix.Translation((3.5, -2.0, 0)) @ Matrix.Rotation(math.radians(42), 4, "Z"))
loft(CHEST, "bomb", [(.9, .1, .1), (1.7, .2, .2)], K, sides=7)
pieces[-1][0].transform(Matrix.Translation((3.5, -2.0, 0)) @ Matrix.Rotation(math.radians(42), 4, "Z"))

K = "bedroll"   # Blanket slung from the right shoulder to the left hip.
for i in range(BEADS := 9 if FAR else 18):
    a = i*math.tau/BEADS
    ball(CHEST, "scarf", (-.05 - 1.55*math.cos(a), 1.42*math.sin(a), 1.62*math.cos(a)), .62 if FAR else .5, K, u=8, v=6)

K = "robe"   # A long shirt that swings with the legs.
loft(CHEST, "cloth", [(-2.3, 1.12, 1.4), (-1.2, 1.06, 1.32), (-.2, 1.04, 1.32)], K, fold=.07, sides=16, round_ends=(False, False))
loft(CHEST, "scarf", [(-1.5, 1.14, 1.42), (-1.05, 1.13, 1.4)], K, sides=16, round_ends=(False, False))
skirt(K, "cloth", 3.7, 1.12, .1)

K = "basket"   # Everything the family owns.
loft(CHEST, "pack", [(-1.9, 1.1, 1.3, -2.15), (0, 1.3, 1.6, -2.2), (1.7, 1.45, 1.85, -2.2)], K, sides=12, square=2.6, round_ends=(True, False))
for x in (-1.2, .3, 1.6):
    loft(CHEST, "web", [(x - .14, 1.36 + .06*x, 1.66 + .1*x, -2.18), (x + .14, 1.38 + .06*x, 1.68 + .1*x, -2.18)], K, sides=12, square=2.6, round_ends=(False, False))
for x, y, z, r, c in ((2.0, -2.0, .8, .8, "scarf"), (2.1, -2.6, -.5, .95, "cloth"), (2.2, -1.6, -.4, .65, "bomb")):
    ball(CHEST, c, (x, y, z), r, K, u=9, v=6, fold=.06)

K = "streamer"   # Scarf ends that fly behind.
loft(CHEST, "scarf", [(1.35, .86, .98), (2.1, .82, .88)], K, fold=.05, sides=14)
for s, long, down in ((-1, 4.6, 24), (1, 3.4, 44)):
    d = math.radians(down)
    box(CHEST, "scarf", (1.6 - .5*long*math.sin(d), -.7 - .5*long*math.cos(d), .3*s), (.85, long, .22), K, bevel=.08, turn=("Z", down))

K = "mantle"   # Greatcoat worn over the shoulders, sleeves empty.
loft(CHEST, "cloth2", [(-5.0, .5, 1.9, -1.5), (-2.6, .62, 1.95, -1.2), (.2, .8, 2.05, -.75), (1.25, .98, 2.05, -.25), (1.75, .8, 1.3, -.05)], K, fold=.07, sides=18, square=2.8, round_ends=(False, False))
loft(CHEST, "scarf", [(1.5, .86, .98), (2.1, .98, 1.1)], K, round_ends=(False, False), sides=14)
for s in (-1, 1):
    box(CHEST, "bomb", (1.5, -.2, s*1.65), (.2, 1.0, .8), K, bevel=.08)

K = "banner"   # The unit's colours on a pole.
loft(CHEST, "steel", [(-1.5, .2, .2, -1.5, -.4), (6.4, .17, .17, -1.72, -.4)], K, sides=6)
for i in range(3):
    box(CHEST, "band", (5.35, -2.2 - .95*i, -.4 + (.1, -.1, .1)[i]), (1.9 - .22*i, 1.1, .16), K, bevel=.04, turn=("X", (-9, 9, -9)[i]))

K = "armband"   # Red over a black sleeve.
for u in (UPPER_L, UPPER_R):
    loft(u, "scarf", [(.42, .74, .72), (1.35, .68, .66)], K, round_ends=(False, False), sides=12)
box(CHEST, "web", (.1, 1.16, 0), (.3, .14, 3.2), K, bevel=.05, turn=("Y", 48))

K = "bandolier"   # Two belts of rounds over the shoulders, a pouch on each hip.
for s in (-1, 1):
    for i in range(5 if FAR else 9):
        f = (i/(4 if FAR else 8))*2 - 1
        box(CHEST, "bomb", (.1 + 1.2*f*s, 1.34 - .2*f*f, 1.12*f), (.5, .36, .34) if not FAR else (.56, .56, .6), K, bevel=0, turn=("Y", -46*s))
    box(CHEST, "web", (.1, -1.2, 0), (.34, .16, 3.3), K, bevel=.05, turn=("Y", 46*s))
    box(CHEST, "web", (-1.75, .25, s*1.36), (1.0, 1.1, .5), K, bevel=.12)

K = "shawl"   # Checkered scarf spread over the shoulders, one corner down the back.
loft(CHEST, "scarf", [(.35, 1.2, 1.72, -.05), (1.0, 1.2, 1.76, -.03), (1.55, .98, 1.3, 0), (2.0, .84, .92, .02)], K, fold=.06, sides=16, round_ends=(False, False))
box(CHEST, "scarf", (-.35, -1.32, 0), (1.9, .2, 1.7), K, bevel=.08)
box(CHEST, "scarf", (-1.3, -1.36, 0), (.9, .18, .9), K, bevel=.08)
for i in range(28):
    a = i*math.tau/28
    box(CHEST, "check", (.62 + .4*(i % 2), 1.2*math.sin(a) - .04, 1.74*math.cos(a)), (.24, .24, .28), K, bevel=0)
for x in (-.9, .1):
    for z in (-.5, .5):
        box(CHEST, "check", (x + .45*(z > 0), -1.44, z), (.42, .1, .46), K, bevel=0, detail=True)

K = "camo"   # Broad patches of leftover army issue.
_r.seed(11)
for joint, r, lo, hi, n in ((CHEST, 1.06, -1.2, 1.1, 7), (THIGH_L, .74, .3, 3.0, 5), (THIGH_R, .74, .3, 3.0, 5), (UPPER_L, .5, 1.1, 1.8, 2), (UPPER_R, .5, 1.1, 1.8, 2)):
    for i in range((n + 1)//2 if FAR else n):
        a, x = i*2.4 + _r.uniform(-.3, .3), _r.uniform(lo, hi)
        w = 1.3 if joint == CHEST else 1.
        ball(joint, "cloth2", (x, .82*r*math.sin(a), .82*r*w*math.cos(a)), .42*(r + .35), K, squash=(1., .62, .8), u=7, v=5)

K = "bouncer"   # Shoulder plates and a high collar.
loft(CHEST, "armor", [(1.3, 1.0, 1.15), (2.15, 1.05, 1.15)], K, round_ends=(False, False), sides=16)
for u in (UPPER_L, UPPER_R):
    ball(u, "armor", (.08, 0, 0), .84, K, squash=(1, 1, 1))

# ---- heads --------------------------------------------------------------
K = "helmet"
ball(HEAD, "head", (1.12, -.03, 0), 1.17, K, squash=(1.04, 1.1, 1.02), cut=.98, u=16, v=10)
loft(HEAD, "head", [(.9, 1.3, 1.2, -.02), (1.06, 1.3, 1.2, -.02)], K, round_ends=(False, False), sides=18)
loft(HEAD, "band", [(1.24, 1.3, 1.2, -.03), (1.52, 1.25, 1.16, -.03)], K, round_ends=(False, False), sides=18)
box(HEAD, "glass", (1.36, 1.24, 0), (.44, .3, 1.36), K, bevel=.13)
box(HEAD, "grip", (1.36, 1.14, 0), (.58, .2, 1.6), K, bevel=.1, detail=True)
box(HEAD, "steel", (1.86, 1.0, 0), (.3, .3, .34), K, bevel=.07, detail=True)
for s in (-1, 1):
    box(HEAD, "head", (.78, -.12, s*1.03), (.72, .86, .22), K, bevel=.1)
    box(HEAD, "web", (.42, .4, s*.72), (.66, .1, .1), K, turn=("Z", 28), detail=True)

K = "round"   # Older bowl helmet with a wide rim.
ball(HEAD, "head", (1.1, 0, 0), 1.16, K, squash=(1.06, 1.1, 1.06), cut=1.0, u=16, v=10)
loft(HEAD, "head", [(.86, 1.42, 1.36), (1.06, 1.27, 1.22)], K, round_ends=(False, False), sides=18)
loft(HEAD, "band", [(1.14, 1.27, 1.23), (1.4, 1.24, 1.2)], K, round_ends=(False, False), sides=18)
ball(HEAD, "bomb", (1.75, 1.0, 0), .16, K, squash=(1, .5, 1), u=6, v=5)

K = "turban"
for i, (x, r, tilt) in enumerate(((1.28, 1.02, 9), (1.62, .99, -11), (1.95, .8, 6))):
    loft(HEAD, "scarf", [(-.17, r, r*.98), (.17, r*.97, r*.96)], K, fold=.07, sides=16)
    pieces[-1][0].transform(Matrix.Translation((x, -.04, 0)) @ Matrix.Rotation(math.radians(tilt), 4, "Y") @ Matrix.Rotation(math.radians(tilt*.7), 4, "Z"))
loft(HEAD, "band", [(1.4, 1.07, 1.04, -.04), (1.56, 1.06, 1.03, -.04)], K, round_ends=(False, False), sides=16)
loft(HEAD, "scarf", [(-.35, .95, 1.05, .05), (.05, .92, .96, .1), (.42, .95, .84, .07)], K, fold=.06, sides=14, round_ends=(True, False))
box(HEAD, "scarf", (-.6, -.98, .25), (1.7, .16, .62), K, bevel=.07, turn=("Z", 10))

K = "hood"
ball(HEAD, "head", (1.02, -.12, 0), 1.18, K, squash=(1.08, 1.02, .98), fold=.08, cut=.2, u=14, v=10)
loft(HEAD, "head", [(-.45, 1.2, 1.5, -.1), (.3, 1.02, 1.05, -.1)], K, fold=.08, sides=16, round_ends=(False, False))
ball(HEAD, "skin", (.98, .5, 0), .64, K, squash=(1.05, .92, .95))
loft(HEAD, "scarf", [(.2, .5, .72, .62), (.66, .5, .74, .62)], K, sides=12)
loft(HEAD, "band", [(1.36, 1.17, 1.13, -.1), (1.56, 1.14, 1.1, -.1)], K, round_ends=(False, False), sides=16)

K = "bare"
ball(HEAD, "hair", (1.24, -.12, 0), 1.0, K, squash=(1.02, 1.03, .98), fold=.03, cut=1.18, u=14, v=10)
ball(HEAD, "hair", (.95, -.5, 0), .74, K, squash=(1.05, .8, 1), fold=.05)

K = "long"
ball(HEAD, "hair", (1.22, -.14, 0), 1.0, K, squash=(1.02, 1.04, .98), cut=1.12, u=14, v=10)
loft(HEAD, "hair", [(-.35, .42, .74, -.72), (.4, .52, .88, -.55), (1.2, .7, .95, -.3)], K, fold=.05)

K = "cap"
ball(HEAD, "head", (1.32, -.08, 0), 1.0, K, squash=(.86, 1.08, 1.02), cut=1.2, u=14, v=10)
box(HEAD, "head", (1.3, 1.12, 0), (.14, .98, 1.3), K, bevel=.07, turn=("Z", -8))
loft(HEAD, "band", [(1.3, 1.1, 1.05, -.07), (1.52, 1.07, 1.02, -.07)], K, round_ends=(False, False), sides=14)
ball(HEAD, "hair", (.95, -.42, 0), .74, K, squash=(.8, .8, 1))

K = "bandana"
ball(HEAD, "band", (1.3, -.06, 0), .95, K, squash=(.92, 1.05, 1), cut=1.24, u=14, v=10)
box(HEAD, "band", (1.05, -1.05, .2), (.8, .12, .3), K, turn=("Z", 25))
ball(HEAD, "hair", (.98, -.42, 0), .72, K, squash=(.8, .8, 1))

K = "keffiyeh"   # Wrapped round head and face, eyes only.
ball(HEAD, "scarf", (1.12, -.06, 0), 1.16, K, squash=(1.02, 1.04, 1), fold=.05, cut=.3, u=16, v=10)
loft(HEAD, "scarf", [(-.5, 1.08, 1.3, 0), (.1, 1.0, 1.05, .06), (.8, 1.06, .98, .1)], K, fold=.06, sides=14, round_ends=(False, False))
box(HEAD, "skin", (1.18, 1.02, 0), (.42, .3, 1.24), K, bevel=.08)
for s in (-1, 1):
    ball(HEAD, "grip", (1.2, 1.18, s*.3), .11, K, u=6, v=4)
for x, n, r in ((.3, 13, 1.13), (.72, 13, 1.13), (1.5, 13, 1.12), (1.86, 9, .9), (2.16, 5, .5)):
    for i in range(n):
        a = i*math.tau/n + x
        box(HEAD, "check", (x, r*math.sin(a) - .04, r*math.cos(a)), (.2, .2, .24), K, bevel=0)
box(HEAD, "scarf", (-.3, -1.1, -.3), (1.6, .2, .9), K, bevel=.07, turn=("Z", 14))

K = "draped"   # Headcloth hanging free under a black cord.
ball(HEAD, "scarf", (1.2, -.06, 0), 1.12, K, squash=(1, 1.04, 1), fold=.03, cut=1.0, u=16, v=10)
loft(HEAD, "scarf", [(-1.2, .55, 1.62, -1.0), (0, .72, 1.34, -.66), (1.15, .98, 1.14, -.2)], K, fold=.06, sides=14, round_ends=(False, False))
for x in (1.56, 1.8):
    loft(HEAD, "grip", [(x - .1, 1.14, 1.1, -.06), (x + .1, 1.12, 1.08, -.06)], K, sides=14, round_ends=(False, False))
for x, r in ((.5, 1.3), (.05, 1.42), (-.4, 1.52), (-.85, 1.62)):
    for i in range(8):
        a = -math.pi/2 + (i - 3.5)*.32
        box(HEAD, "check", (x + .22*(i % 2), .62*math.sin(a)*1.12 - .72, r*math.cos(a)), (.22, .2, .26), K, bevel=0)
loft(HEAD, "hair", [(-.05, .3, .42, .68), (.5, .4, .66, .5)], K, fold=.05, sides=10)

K = "beret"   # Pulled hard to one side, moustache under it.
ball(HEAD, "head", (1.72, -.08, .22), 1.18, K, squash=(.42, 1.08, 1.1), u=16, v=8)
loft(HEAD, "head", [(1.3, 1.02, .97, -.05), (1.62, 1.06, 1.01, -.05)], K, sides=16, round_ends=(False, False))
ball(HEAD, "bomb", (1.72, .98, -.42), .2, K, squash=(1.1, .5, 1), u=7, v=5)
ball(HEAD, "hair", (.95, -.42, 0), .74, K, squash=(.8, .8, 1))
box(HEAD, "hair", (.66, .86, 0), (.2, .24, .86), K, bevel=.06)

K = "mask"
loft(HEAD, "grip", [(.35, .34, .4, .98), (.78, .5, .6, .72)], K, sides=12)
for s in (-1, 1):
    ball(HEAD, "glass", (1.16, .76, s*.36), .27, K, squash=(1, .6, 1), u=9, v=6)
    loft(HEAD, "steel", [(.45, .24, .24, .86, s*.52), (.72, .24, .24, .86, s*.52)], K, sides=9)


K = "headset"
ball(HEAD, "head", (1.3, -.06, 0), 1.02, K, squash=(.9, 1.06, 1), cut=1.2, u=14, v=10)
box(HEAD, "head", (1.3, -1.12, 0), (.14, .8, 1.2), K, bevel=.06, turn=("Z", 12))
loft(HEAD, "band", [(1.24, 1.12, 1.05, -.06), (1.5, 1.1, 1.03, -.06)], K, round_ends=(False, False), sides=14)
for s in (-1, 1):
    ball(HEAD, "grip", (.98, -.05, s*.92), .42, K, squash=(1.1, 1, .55), u=9, v=6)
box(HEAD, "grip", (2.0, -.05, 0), (.14, .3, 1.7), K, bevel=.05)
box(HEAD, "grip", (.55, .72, .7), (.1, .9, .1), K, bevel=.03)

K = "ushanka"
loft(HEAD, "head", [(1.12, 1.06, 1.0, -.05), (2.15, 1.1, 1.04, -.05)], K, fold=.05, sides=16)
loft(HEAD, "scarf", [(1.12, 1.22, 1.16, -.05), (1.62, 1.22, 1.16, -.05)], K, fold=.1, sides=16)
for s in (-1, 1):
    box(HEAD, "scarf", (.75, -.12, s*.98), (1.1, .9, .3), K, bevel=.12)
ball(HEAD, "bomb", (1.62, 1.18, 0), .2, K, squash=(1, .5, 1), u=7, v=5)

K = "peaked"
loft(HEAD, "head", [(1.15, .98, .93, -.05), (1.5, 1.0, .95, -.05), (1.86, 1.42, 1.32, .08), (2.0, 1.36, 1.27, .06), (2.08, .9, .85, 0)], K, sides=16, round_ends=(False, False))
loft(HEAD, "band", [(1.24, 1.08, 1.03, -.05), (1.56, 1.1, 1.05, -.05)], K, round_ends=(False, False), sides=16)
box(HEAD, "grip", (1.2, 1.16, 0), (.12, .7, 1.35), K, bevel=.05, turn=("Z", -20))
ball(HEAD, "bomb", (1.8, 1.22, 0), .17, K, u=7, v=5)
ball(HEAD, "hair", (.95, -.42, 0), .74, K, squash=(.8, .8, 1))

K = "flight"
ball(HEAD, "head", (1.12, -.05, 0), 1.24, K, squash=(1.02, 1.06, 1), cut=.5, u=16, v=10)
ball(HEAD, "glass", (1.16, .28, 0), 1.06, K, squash=(.62, 1.04, .96), u=14, v=8)
loft(HEAD, "grip", [(.3, .4, .42, .95), (.72, .46, .5, .85)], K, sides=10)
box(HEAD, "band", (2.2, -.05, 0), (.34, 1.7, .4), K, bevel=.1)

K = "hazmat"
ball(HEAD, "head", (1.1, -.08, 0), 1.3, K, squash=(1.08, 1.02, 1), fold=.05, cut=.1, u=16, v=10)
loft(HEAD, "head", [(-.6, 1.25, 1.55, -.05), (.3, 1.12, 1.14, -.05)], K, sides=16, round_ends=(False, False), fold=.05)
box(HEAD, "glass", (1.12, 1.12, 0), (1.05, .34, 1.62), K, bevel=.14)
loft(HEAD, "grip", [(.12, .26, .26, 1.1), (.46, .3, .3, 1.12)], K, sides=9)

K = "shades"
ball(HEAD, "hair", (1.3, -.14, 0), .98, K, squash=(.98, 1.02, .98), cut=1.26, u=14, v=10)
ball(HEAD, "hair", (1.0, -.46, 0), .72, K, squash=(1, .8, 1))
box(HEAD, "grip", (1.14, .82, 0), (.34, .16, 1.34), K, bevel=.06)
for s in (-1, 1):
    box(HEAD, "grip", (1.2, .2, s*.8), (.1, 1.2, .08), K, bevel=.02)

K = "ski"
ball(HEAD, "head", (1.02, -.02, 0), 1.02, K, squash=(1.12, 1, .94), fold=.03, u=14, v=10)
loft(HEAD, "head", [(-.1, .62, .66, .06), (.5, .8, .78, .08)], K, sides=12)
box(HEAD, "skin", (1.16, .93, 0), (.34, .16, 1.1), K, bevel=.06)
for s in (-1, 1):
    ball(HEAD, "grip", (1.16, 1.0, s*.3), .1, K, u=6, v=4)

K = "goggles"
ball(HEAD, "head", (1.02, -.02, 0), 1.02, K, squash=(1.12, 1, .94), fold=.03, u=14, v=10)
loft(HEAD, "scarf", [(-.3, .95, 1.05, .05), (.2, .9, .94, .1), (.7, .95, .84, .07)], K, fold=.06, sides=14)
loft(HEAD, "web", [(1.02, 1.06, 1.0, -.02), (1.24, 1.06, 1.0, -.02)], K, sides=14, round_ends=(False, False))
for s in (-1, 1):
    loft(HEAD, "glass", [(.9, .22, .28, 1.0, s*.36), (1.4, .22, .28, 1.0, s*.36)], K, sides=10)

K = "welder"
ball(HEAD, "head", (1.12, -.05, 0), 1.2, K, squash=(1.04, 1.05, 1), cut=.7, u=16, v=10)
loft(HEAD, "armor", [(-.1, .62, .78, .6), (.7, .78, .98, .5), (1.75, .74, .96, .46)], K, sides=14, square=2.8)
box(HEAD, "glass", (1.2, 1.24, 0), (.3, .16, 1.3), K, bevel=.05)
loft(HEAD, "band", [(1.8, .96, .92, -.05), (2.05, .82, .78, -.05)], K, round_ends=(False, False), sides=14)

K = "leaves"
ball(HEAD, "head", (1.1, -.1, 0), 1.2, K, squash=(1.05, 1.04, 1), fold=.16, cut=.5, u=14, v=10)
for i in range(16):
    a, x = i*2.4, .5 + 1.6*(i/16)
    r = 1.24*math.sqrt(max(.1, 1 - ((x - 1.1)/1.35)**2))
    if math.sin(a) > .6 and x < 1.3: continue
    box(HEAD, ("scarf", "pack", "head")[i % 3], (x, r*math.sin(a) - .1, r*math.cos(a)), (.75, .1, .28), K, bevel=.04, turn=("ZY"[i % 2], (-1)**i * 28))
loft(HEAD, "scarf", [(.2, .5, .72, .6), (.66, .5, .74, .6)], K, sides=12)

K = "hard"
ball(HEAD, "head", (1.3, 0, 0), 1.1, K, squash=(.98, 1.08, 1), cut=1.25, u=16, v=10)
loft(HEAD, "head", [(1.2, 1.4, 1.2, .1), (1.32, 1.3, 1.14, .08)], K, round_ends=(False, False), sides=18)
box(HEAD, "head", (2.32, 0, 0), (.2, 1.5, .4), K, bevel=.08)
ball(HEAD, "hair", (.95, -.42, 0), .74, K, squash=(.8, .8, 1))

K = "tail"
ball(HEAD, "hair", (1.22, -.12, 0), 1.0, K, squash=(1.04, 1.04, .99), cut=1.14, u=14, v=10)
ball(HEAD, "hair", (1.0, -.48, 0), .74, K, squash=(1, .8, 1))
ball(HEAD, "scarf", (1.45, -1.14, 0), .26, K, u=8, v=6)
loft(HEAD, "hair", [(-1.3, .14, .14, -1.7), (-.2, .32, .3, -1.75), (.8, .34, .32, -1.55), (1.35, .22, .22, -1.2)], K, sides=9)
box(HEAD, "bomb", (1.5, .78, 0), (.18, .2, 1.3), K, bevel=.05)

K = "pakol"
loft(HEAD, "head", [(1.2, 1.0, .96, -.05), (2.05, .9, .86, -.05)], K, sides=16)
loft(HEAD, "scarf", [(1.15, 1.18, 1.13, -.05), (1.42, 1.18, 1.13, -.05)], K, sides=16)
ball(HEAD, "hair", (.95, -.42, 0), .74, K, squash=(.8, .8, 1))
loft(HEAD, "hair", [(-.05, .3, .4, .72), (.55, .4, .64, .5)], K, fold=.05, sides=10)

K = "veil"
ball(HEAD, "scarf", (1.1, -.1, 0), 1.08, K, squash=(1.08, 1.02, .98), fold=.04, cut=.2, u=14, v=10)
loft(HEAD, "scarf", [(-.6, 1.05, 1.35, -.1), (.3, .92, .98, -.05)], K, fold=.07, sides=14, round_ends=(False, False))
ball(HEAD, "skin", (1.02, .44, 0), .66, K, squash=(1.1, .9, .92))

# ---- weapons, along local X from the grip pivot ---------------------------
G = "carbine"
box(GUN, "grip", (.35, -.02, 0), (2.5, .74, .42), G, bevel=.1)
box(GUN, "steel", (2.55, .02, 0), (2.4, .62, .5), G, bevel=.12)
loft(GUN, "steel", [(3.6, .16, .16), (6.4, .15, .15)], G, sides=8, round_ends=(False, False))
loft(GUN, "grip", [(6.2, .25, .25), (7.2, .25, .25)], G, sides=9, round_ends=(False, False))
box(GUN, "grip", (-1.7, -.12, 0), (1.9, .86, .38), G, bevel=.13)
box(GUN, "grip", (1.35, .8, 0), (.62, 1.25, .34), G, bevel=.1, turn=("Z", 12))
box(GUN, "grip", (-.35, .62, 0), (.44, .92, .32), G, bevel=.1, turn=("Z", -18))
loft(GUN, "steel", [(.1, .23, .23, -.62), (1.55, .23, .23, -.62)], G, sides=10)
box(GUN, "glass", (1.68, -.62, 0), (.1, .3, .3), G, bevel=.04, detail=True)
box(GUN, "band", (3.0, 0, .27), (.7, .2, .05), G, bevel=.02, detail=True)

G = "ak"
box(GUN, "steel", (.5, 0, 0), (2.8, .66, .42), G, bevel=.1)
box(GUN, "pack", (2.75, .05, 0), (1.7, .6, .48), G, bevel=.17)
loft(GUN, "steel", [(3.5, .15, .15), (7.4, .14, .14)], G, sides=8, round_ends=(False, False))
loft(GUN, "steel", [(2.0, .13, .13, -.34), (4.6, .13, .13, -.32)], G, sides=7)
box(GUN, "steel", (6.6, -.32, 0), (.16, .56, .12), G, bevel=.03, detail=True)
box(GUN, "pack", (-1.75, .18, 0), (2.0, .8, .38), G, bevel=.14, turn=("Z", 7))
box(GUN, "pack", (-.3, .7, 0), (.42, .92, .32), G, bevel=.1, turn=("Z", -18))
for i in range(3):   # Curved magazine.
    box(GUN, "grip", (1.35 + .16*i*i*.5, .62 + .5*i, 0), (.66, .64, .32), G, bevel=.09, turn=("Z", -10*i))

G = "sniper"
box(GUN, "pack", (.2, .05, 0), (3.6, .66, .42), G, bevel=.13)
box(GUN, "pack", (-2.1, .12, 0), (1.8, .84, .38), G, bevel=.13)
box(GUN, "pack", (2.9, .06, 0), (2.2, .5, .44), G, bevel=.14)
loft(GUN, "steel", [(3.8, .15, .15), (7.6, .13, .13)], G, sides=8, round_ends=(False, False))
loft(GUN, "grip", [(7.3, .26, .26), (8.4, .26, .26)], G, sides=9, round_ends=(False, False))
loft(GUN, "grip", [(-.5, .3, .3, -.68), (.1, .19, .19, -.68), (1.5, .19, .19, -.68), (2.0, .32, .32, -.68)], G, sides=10)

G = "launcher"   # Shoulder tube: grip pivot below, bore along X at y = -.95.
def along(joint, color, rings, kit, sides=12, y=0., **k):
    loft(joint, color, [(r[0], r[1], r[2], y, 0) for r in rings], kit, sides=sides, **k)
along(GUN, "armor", [(-4.4, .72, .72), (-4.1, .58, .58), (3.4, .58, .58), (3.6, .7, .7), (4.5, .7, .7)], G, 14, -.95, round_ends=(False, False))
along(GUN, "band", [(2.5, .63, .63), (3.0, .63, .63)], G, 14, -.95, round_ends=(False, False))
along(GUN, "bomb", [(4.2, .42, .42), (4.9, .3, .3), (5.5, .08, .08)], G, 10, -.95)
box(GUN, "grip", (0, .3, 0), (.44, 1.0, .36), G, bevel=.1, turn=("Z", -14))
box(GUN, "grip", (2.1, .2, 0), (.42, .9, .36), G, bevel=.1)
box(GUN, "steel", (1.0, -1.35, .72), (1.5, .62, .5), G, bevel=.12)
box(GUN, "glass", (1.8, -1.35, .72), (.12, .4, .34), G, bevel=.04, detail=True)


G = "javelin"   # A square launch box with a big sight.
box(GUN, "armor", (-.2, -.98, 0), (6.6, 1.15, 1.15), G, bevel=.24)
for x in (-3.4, 3.2):
    box(GUN, "grip", (x, -.98, 0), (.9, 1.5, 1.5), G, bevel=.3)
box(GUN, "band", (1.7, -.98, 0), (.5, 1.2, 1.2), G, bevel=.2)
box(GUN, "steel", (.7, -.7, 1.15), (1.7, 1.25, 1.1), G, bevel=.2)
box(GUN, "glass", (1.6, -.7, 1.15), (.14, .8, .7), G, bevel=.05)
along(GUN, "glass", [(3.6, .48, .48), (4.6, .4, .4)], G, 12, -.98)
box(GUN, "grip", (0, .3, 0), (.44, 1.0, .36), G, bevel=.1, turn=("Z", -14))

G = "rpg"   # Thin tube, wooden heat shield, fat pointed round.
along(GUN, "steel", [(-4.6, .62, .62), (-3.8, .3, .3), (3.4, .3, .3)], G, 12, -.95, round_ends=(False, False))
along(GUN, "pack", [(-2.2, .44, .44), (.9, .44, .44)], G, 12, -.95)
along(GUN, "bomb", [(3.4, .24, .24), (3.9, .66, .66), (4.5, .62, .62), (5.9, .08, .08)], G, 12, -.95)
box(GUN, "grip", (0, .15, 0), (.42, 1.3, .34), G, bevel=.1, turn=("Z", -14))
box(GUN, "grip", (1.7, .1, 0), (.4, 1.2, .34), G, bevel=.1)
box(GUN, "steel", (1.2, -1.5, .3), (.9, .4, .2), G, bevel=.06)

G = "minigun"
for i in range(6):
    t = i*math.tau/6
    loft(GUN, "steel", [(1.8, .14, .14, .3*math.cos(t), .3*math.sin(t)), (7.0, .14, .14, .3*math.cos(t), .3*math.sin(t))], G, sides=6, round_ends=(False, False))
for x in (3.4, 6.3):
    loft(GUN, "grip", [(x, .54, .54), (x + .3, .54, .54)], G, sides=12, round_ends=(False, False))
loft(GUN, "steel", [(-1.4, .5, .5), (-1.1, .72, .72), (1.7, .72, .72), (2.1, .5, .5)], G, sides=12)
box(GUN, "pack", (.3, .95, -.5), (1.6, 1.3, 1.1), G, bevel=.16)
box(GUN, "grip", (-.3, -.95, 0), (1.5, .3, .34), G, bevel=.1)

G = "pistol"
box(GUN, "steel", (.75, -.1, 0), (2.1, .5, .36), G, bevel=.1)
box(GUN, "grip", (0, .45, 0), (.5, .95, .34), G, bevel=.1, turn=("Z", -12))

G = "tool"
loft(GUN, "pack", [(-.9, .13, .13), (3.2, .11, .11)], G, sides=8)
box(GUN, "steel", (3.1, 0, 0), (.62, 1.7, .56), G, bevel=.14)

G = "crate"
box(CHEST, "pack", (-.2, 2.25, 0), (1.9, 1.9, 2.9), G, bevel=.12)
box(CHEST, "band", (-.2, 2.25, 0), (1.94, 1.94, .4), G, bevel=.06)

# ---- bake and write -------------------------------------------------------
import random
random.seed(7)
HEMI = []
while len(HEMI) < 40:
    v = Vector((random.gauss(0, 1), random.gauss(0, 1), random.gauss(0, 1))).normalized()
    HEMI.append(v)


def corners(me):
    me.calc_loop_triangles()
    normals = me.corner_normals
    for t in me.loop_triangles:
        for l, v in zip(t.loops, t.vertices):
            yield me.vertices[v].co, normals[l].vector


def tree(kits):
    v, f = [], []
    for me, _, joint, kit in pieces:
        if kit in kits:
            base = len(v)
            v += [REST[joint] @ q.co for q in me.vertices]
            f += [tuple(base + i for i in p.vertices) for p in me.polygons]
    return BVHTree.FromPolygons(v, f)


GEAR = {"body", "vest", "helmet"}
trees = {kit: tree(({"body", kit} if kit not in ("body", "vest") else GEAR)) for kit in {p[3] for p in pieces}}
nodes, buffer = [], bytearray()
for me, color, joint, kit in pieces:
    seen, verts, tris, shade = {}, [], [], {}
    rest = REST[joint]
    for co, n in corners(me):
        key = tuple(round(q, 3) for q in (*co, *n))
        if key not in seen:
            seen[key] = len(verts)
            p, wn = rest @ co, (rest.to_3x3() @ n).normalized()
            spot = tuple(round(q, 2) for q in (*p, *wn))
            if spot not in shade:
                hits = total = 0.
                for d in HEMI:
                    d = d if d.dot(wn) > 0 else -d
                    w = d.dot(wn)
                    total += w
                    hit = trees[kit].ray_cast(p + wn*.05, d, 3.)
                    if hit[0]:
                        hits += w * (1 - .6*hit[3]/3)
                ao = 1 - .72*hits/total
                if color.startswith("cloth") or color in ("pack", "scarf", "head"):
                    # Quiet two tone mottling, the only pattern at this scale.
                    m = noise.noise(p*.62 + Vector((11.7, 2.2, 5.1)))
                    ao *= .86 + .2*(1 if m > .08 else 0) + .08*noise.noise(p*1.9)
                if color == "boot" or joint in (SHIN_L, SHIN_R):
                    ao *= .82 + .18*min(1, max(0, p.z/3))
                shade[spot] = max(0, min(255, round(255*min(1, ao))))
            verts.append((*co, *n, shade[spot]))
        tris.append(seen[key])
    start = len(buffer)
    for v in verts:
        buffer += struct.pack("<6fI", *v)
    mid = len(buffer)
    buffer += struct.pack(f"<{len(tris)}H", *tris)
    buffer += b"\0" * (-len(buffer) % 4)
    nodes.append(dict(joint=joint, kit=kit, material=color, vertices=[start, len(verts)], indices=[mid, len(tris)]))
head = json.dumps(dict(version=1, materials=MATERIALS, pieces=nodes), separators=(",", ":")).encode()
head += b" " * (-len(head) % 4)
out = Path(__file__).with_name("soldier-distant.bin" if FAR else "soldier.bin")
out.write_bytes(struct.pack("<4sI", b"SLDR", len(head)) + head + buffer)
count = {}
for n in nodes:
    count[n["kit"]] = count.get(n["kit"], 0) + n["indices"][1]//3
print("KITS", count, "bytes", out.stat().st_size)

if "--preview" in sys.argv:
    PALETTES = [dict(cloth="8a7f5c", cloth2="6f6748", armor="5a6146", web="a18f63", skin="b98562", boot="3b3128", glove="3a3a34", steel="4a4e52", grip="25272a", glass="3f86a8", band="2f55e8", head="7b7d57", scarf="b0a07a", hair="3a2a1e", pack="6a6446", bomb="a33"+"a22"),
                dict(cloth="7c8a55", cloth2="5e6c42", armor="4c5a38", web="8d7a4c", skin="c89a70", boot="2f2a24", glove="33302a", steel="4a4e52", grip="25272a", glass="3f86a8", band="e02a22", head="66743f", scarf="8a8a5a", hair="17130f", pack="5c6340", bomb="d8b02a"),
                dict(cloth="a4835d", cloth2="59606b", armor="7a5f42", web="5d4630", skin="a06f4c", boot="4a3a2a", glove="8f6547", steel="4a4e52", grip="25272a", glass="3f86a8", band="1fa84a", head="77664c", scarf="c9b48a", hair="1a1410", pack="80603c", bomb="a33a22")]
    line = [(0, {"helmet", "vest", "pack", "carbine"}), (1, {"round", "rig", "ak"}), (2, {"turban", "rig", "ak"}), (0, {"bandana", "vest", "carbine"}),
            (2, {"hood", "jacket", "sniper"}), (1, {"helmet", "vest", "heavy", "launcher"}), (2, {"bare", "jacket", "bomb", "tool"}), (1, {"long", "jacket", "minigun"}), (0, {"cap", "jacket", "mask", "pistol"})]
    # A relaxed pose: arms at the rifle, one knee bent.
    for i, (pal, kits) in enumerate(line):
        root = Matrix.Translation((0, (i % 5)*7.4 - 15 + 3.7*(i//5), 0)) if i < 5 else Matrix.Translation((9, (i-5)*7.4 - 11.5, 0))
        pose = dict(REST)
        def limb(a, m, e, R0, E, pole, lu, lf):
            d = (E - R0); L = d.length; x = d/L; b = (pole - x*pole.dot(x)).normalized()
            hgt = math.sqrt(max(0, lu*lu - L*L/4)); M = R0 + d/2 + b*hgt
            for j, p, q in ((a, R0, M), (m, M, E)):
                xx = (q-p).normalized(); yy = (X - xx*X.dot(xx)).normalized() if a >= THIGH_L else (b - xx*b.dot(xx)).normalized()*-1
                pose[j] = frame(p, xx, yy, xx.cross(yy))
        gun = frame((1.7, -.7, 10.6), Vector((.93, .33, -.12)).normalized(), Vector((-.12, 0, -.99)).normalized(), Vector((-.33, .93, 0)))
        pose[GUN] = gun
        limb(UPPER_L, FORE_L, HAND_L, Vector((0, 1.62, 11.18)), Vector((3.2, .1, 10.0)), Vector((0, .5, -1)), 1.95, 1.95)
        limb(UPPER_R, FORE_R, HAND_R, Vector((0, -1.62, 11.18)), Vector((1.4, -.9, 9.9)), Vector((-.2, -.8, -1)), 1.95, 1.95)
        pose[HAND_L] = pose[FORE_L].copy(); pose[HAND_L].translation = Vector((3.2, .1, 10.0))
        pose[HAND_R] = pose[FORE_R].copy(); pose[HAND_R].translation = Vector((1.4, -.9, 9.9))
        for t, k, a, s, fx in ((9, 10, 11, 1, 1.3), (12, 13, 14, -1, -1.0)):
            foot = Vector((fx, s*1.05, .71)); limb(t, k, a, Vector((0, s*.72, 7.4)), foot, X, 3.5, 3.5)
            pose[a] = frame(foot, *[REST[a].to_3x3().col[c] for c in range(3)])
        for me, color, joint, kit in pieces:
            if kit not in kits | {"body"} or (kit == "vest" and joint in () ):
                continue
            c = PALETTES[pal][color]
            name = f"{pal}{color}"
            mat = bpy.data.materials.get(name)
            if not mat:
                mat = bpy.data.materials.new(name); mat.use_nodes = True
                b = next(q for q in mat.node_tree.nodes if q.type == "BSDF_PRINCIPLED")
                b.inputs["Base Color"].default_value = [pow(q/255, 2.2) for q in bytes.fromhex(c)] + [1]
                b.inputs["Roughness"].default_value = .75
            o = bpy.data.objects.new("p", me.copy()); o.data.materials.clear(); o.data.materials.append(mat)
            bpy.context.collection.objects.link(o); o.matrix_world = root @ pose[joint]
    sc = bpy.context.scene
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam")); sc.collection.objects.link(cam); sc.camera = cam
    cam.data.type = "ORTHO"; cam.data.ortho_scale = 40
    cam.matrix_world = Matrix.Translation((48, 14, 44)) @ (Vector((48, 14, 40))).to_track_quat("Z", "Y").to_matrix().to_4x4()
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN")); sun.data.energy = 4; sun.data.angle = .05
    sun.rotation_euler = (.6, .45, .3); sc.collection.objects.link(sun)
    bpy.ops.mesh.primitive_plane_add(size=300)
    w = bpy.data.worlds.new("w"); sc.world = w; w.use_nodes = True
    next(q for q in w.node_tree.nodes if q.type == "BACKGROUND").inputs[0].default_value = (.55, .65, .8, 1)
    sc.render.resolution_x, sc.render.resolution_y = 1800, 950
    sc.render.engine = "BLENDER_EEVEE" if "BLENDER_EEVEE" in [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items] else "BLENDER_EEVEE_NEXT"
    sc.render.filepath = sys.argv[sys.argv.index("--preview") + 1]
    bpy.ops.render.render(write_still=True)
