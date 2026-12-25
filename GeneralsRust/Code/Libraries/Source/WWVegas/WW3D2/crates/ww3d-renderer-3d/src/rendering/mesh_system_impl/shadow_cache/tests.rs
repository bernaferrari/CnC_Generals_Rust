use super::super::{W3dTriangleStruct, W3dVectorStruct};
use super::*;

fn cube_model(name: &str) -> Arc<MeshModelClass> {
    let pts = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    let quads = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [1, 2, 6, 5],
        [0, 4, 7, 3],
    ];
    let mut model = MeshModelClass::new(name);
    model.vertices = pts
        .into_iter()
        .map(|[x, y, z]| W3dVectorStruct { x, y, z })
        .collect();
    for q in quads {
        for vindex in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            model.triangles.push(W3dTriangleStruct {
                vindex,
                attributes: 0,
                normal: W3dVectorStruct {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                distance: 0.0,
            });
        }
    }
    Arc::new(model)
}

