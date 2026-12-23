"""Blender --background --factory-startup --python ranger.py

Generate a GLB with joint-local surfaces. The preview transforms place the
parts in a T pose. In game the actor's current joint palette replaces them.
"""
import bpy
import math
import sys
from pathlib import Path
from mathutils import Matrix

# Both levels share bind transforms, material order and joint assignments.
distant = "--distant" in sys.argv

bpy.ops.wm.read_factory_settings(use_empty=True)
palette = {}
for key, color in dict(fatigues="867d57", knees="554f39", armor="424b3b",
                       web="ac9564", skin="ac7751", dark="262926", steel="424748",
                       glass="43677a", band="ec1623", shell="787951", trim="cdba81").items():
    mat = bpy.data.materials.new(key)
    mat.diffuse_color = [pow(c/255, 2.2) for c in bytes.fromhex(color)] + [1.]
    mat.use_nodes = True
    mat.node_tree.nodes.get("Principled BSDF").inputs["Base Color"].default_value = mat.diffuse_color
    palette[key] = mat


def part(joint, pos, x, y, z):
    global verts, faces, colors, name, transform
    verts, faces, colors = [], [], []
    name = joint
    transform = Matrix([x, y, z]).transposed().to_4x4()
    transform.translation = pos


def tube(color, rings, sides=7):
    # Rings run along each joint's local X, with independently offset centres.
    if distant and sides > 4:
        sides = max(4, sides - 2)
    start = len(verts)
    for i, (x, ry, rz, *offset) in enumerate(rings):
        cy, cz = offset or (0., 0.)
        for j in range(sides):
            a = (j+.5)*math.tau/sides
            verts.append((x, cy + ry*math.cos(a), cz + rz*math.sin(a)))
        if i == 0:
            continue
        for j in range(sides):
            a = start + (i-1)*sides
            u, v = a+j, a+(j+1)%sides
            faces.append((u,v,v+sides,u+sides))
            colors.append(color)
    faces.extend([tuple(reversed(range(start,start+sides))), tuple(range(len(verts)-sides,len(verts)))])
    colors.extend([color,color])


def box(color, x,y,z, w,h,d):
    # Subpixel buckles, straps and sights disappear first. Keep at least
    # one primitive of every material so both levels use one palette.
    if distant and min(w,h,d) < .2 and color not in ("band", "trim"):
        return
    if distant and color == "trim" and h < .1:
        return
    tube(color, [(u,h*.7071,d*.7071,y,z) for u in (x-w/2,x+w/2)],4)


def finish():
    mesh = bpy.data.meshes.new(f"Joint_{name:02}")
    mesh.from_pydata(verts, [], faces)
    slots = list(dict.fromkeys(colors))
    for c in slots:
        mesh.materials.append(palette[c])
    for f,c in zip(mesh.polygons,colors):
        f.material_index = slots.index(c)
        # A flat face splits every corner into a separate skinned vertex.
        # Share normals across the small fabric and armor pieces at distance.
        # Keep the rifle and goggles hard-edged for a readable silhouette.
        f.use_smooth = distant and name != 14 and c != "glass"
    obj = bpy.data.objects.new(mesh.name,mesh)
    obj["joint"] = name
    bpy.context.collection.objects.link(obj)
    obj.matrix_world = transform


X,Y,Z = (1,0,0),(0,1,0),(0,0,1)
part(2, (0,0,7.55), X,Y,Z)
box("fatigues",0,0,.57,1.65,2.06,1.68)
box("dark",0,0,1.2,1.84,2.32,.42)
box("trim",.95,0,1.2,.15,.48,.27)
finish()

part(3,(0,0,9.92),Z,X,Y)
tube("armor",[(-1.22,1.07,1.36),(.97,1.25,1.83),(1.77,.91,1.42)],8)
box("knees",.2,-1.31,0,2.18,.86,2.04)
box("web",.68,-1.77,0,.28,.12,2.05)
for side in [-1,1]:
    box("web",.58,1.,side*.94,1.84,.27,.25)
    box("armor",-.3,1.16,side*.49,1.06,.52,.83)
    box("trim",-.01,1.44,side*.49,.16,.08,.79)
box("band",.98,1.21,0,.46,.12,1.41)
tube("dark",[(1.5,.58,.61),(2.43,.57,.57)])
finish()

part(4,(0,0,12.04),Z,X,Y)
tube("skin",[(-.08,.56,.57,.21,0),(.65,.85,.83,.12,0),(1.6,.81,.82)],8)
tube("dark",[(.02,.68,.73,.15,0),(.62,.89,.89,.14,0)],8)
tube("shell",[(.96,1.19,1.14),(1.72,1.09,1.07),(2.12,.78,.78),(2.26,.43,.43)],9)
tube("band",[(1.34,1.19,1.15),(1.68,1.14,1.12)],9)
box("dark",1.13,1.02,0,.23,.55,1.85)
box("glass",.84,.91,0,.37,.24,1.44)
box("dark",.88,1.05,0,.43,.14,.16)
finish()

for j,side in [(5,1),(7,-1)]:
    part(j,(0,side*1.59,11.18),(0,side,0),(-1,0,0),(0,0,side))
    tube("fatigues",[(-.34,.49,.5),(.43,.75,.78),(1.98,.54,.51),(3.56,.43,.4,-.39,0)],6)
    tube("band",[(.54,.76,.77),(.98,.71,.71)],6)
    tube("knees",[(1.84,.58,.55),(2.31,.56,.54,-.09,0)],6)
    finish()
    part(j+1,(.4,side*5.37,11.18),(0,side,0),(-1,0,0),(0,0,side))
    tube("dark",[(-.36,.43,.42),(.61,.48,.48),(1.18,.29,.36)],6)
    finish()
    for joint,x,z in [(10,-.01,7.55),(11,0,.71)]:
        part(joint+(j-5),(x,side*.68,z),(0,0,-1),X,(0,-1,0))
        if joint==10:
            tube("fatigues",[(-.18,.76,.71),(1.63,.81,.71),(3.67,.61,.57)],7)
            box("knees",1.83,.03,-.66*side,1.18,.94,.34)
            box("armor",3.35,.55,0,.98,.46,.98)
        else:
            tube("fatigues",[(-3.65,.65,.59,.02,0),(-2.41,.68,.57),(-.61,.46,.46)],7)
            tube("dark",[(-1.21,.6,.54),(.41,.67,.58)],7)
            box("dark",.23,.58,0,.69,2.37,1.06)
            box("knees",.58,.58,0,.24,2.41,1.13)
        finish()

part(14,(.48,-5.68,10.98),(0,-1,0),(0,0,-1),X)
box("dark",-.98,-.03,0,3.05,.83,.46)
box("steel",1.17,.06,0,2.47,.92,.58)
box("dark",1.41,.81,0,.62,1.08,.47)
box("dark",3.3,0,0,2.13,.61,.56)
tube("steel",[(4.23,.175,.175),(7.1,.175,.175)],5)
box("dark",1.22,-.61,0,1.35,.44,.4)
box("steel",4.88,-.27,0,.17,.58,.15)
finish()

out = Path(__file__).with_name("ranger-distant.glb" if distant else "ranger.glb")
bpy.ops.export_scene.gltf(filepath=str(out), export_format='GLB', export_extras=True,
                          export_yup=True, export_materials='EXPORT', export_animations=False)
