use game_client_rust::terrain::scorch_mesh::{ScorchHeightSource, TerrainScorchBuffer};

struct MockHeight {
    flip: bool,
}

impl ScorchHeightSource for MockHeight {
    fn x_extent(&self) -> i32 {
        4
    }
    fn y_extent(&self) -> i32 {
        4
    }
    fn border_size(&self) -> i32 {
        0
    }
    fn clip_height_world(&self, _x: i32, _y: i32) -> f32 {
        0.0
    }
    fn flip_state(&self, _x: i32, _y: i32) -> bool {
        self.flip
    }
}

#[test]
fn flipped_scorch_cell_uses_opposite_winding() {
    let mut buffer = TerrainScorchBuffer::new();
    buffer.add_scorch([10.0, 10.0, 0.0], 20.0, 0);
    let unflipped = buffer.update_scorches(&MockHeight { flip: false }, 0xFFFFFFFF);
    buffer.scorches_in_buffer = 0;
    let flipped = buffer.update_scorches(&MockHeight { flip: true }, 0xFFFFFFFF);
    assert!(!unflipped.indices.is_empty());
    assert_eq!(unflipped.indices.len(), flipped.indices.len());
    assert_ne!(unflipped.indices, flipped.indices);
}

#[test]
fn terrain_scorch_add_dedups_and_drops_oldest_like_cpp() {
    use game_client_rust::terrain::scorch_mesh::MAX_SCORCH_MARKS;

    let mut buf = TerrainScorchBuffer::new();
    assert!(buf.add_scorch([100.0, 200.0, 0.0], 20.0, 1));
    assert!(
        !buf.add_scorch([101.0, 201.0, 0.0], 20.0, 1),
        "abs(dx)<radius/4 and same type/radius is a C++ duplicate"
    );
    assert!(
        buf.add_scorch([100.0, 200.0, 0.0], 20.0, 2),
        "different type is not a duplicate"
    );
    assert_eq!(buf.len(), 2);

    buf.clear();
    for i in 0..MAX_SCORCH_MARKS {
        assert!(buf.add_scorch([i as f32 * 1000.0, 0.0, 0.0], 10.0, 0));
    }
    assert_eq!(buf.len(), MAX_SCORCH_MARKS);
    assert!(buf.add_scorch([999_000.0, 0.0, 0.0], 10.0, 0));
    assert_eq!(buf.len(), MAX_SCORCH_MARKS);
    assert_eq!(buf.marks()[0].location[0], 1000.0);
    assert_eq!(buf.marks()[MAX_SCORCH_MARKS - 1].location[0], 999_000.0);
}

