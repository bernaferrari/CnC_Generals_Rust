/// The part of the camera that the control bar may resize.
pub trait ControlBarViewport {
    fn display_size(&self) -> (u32, u32);
    fn set_height_px(&mut self, height: i32);
    /// The bar can dock to a side as well as to the bottom.
    fn set_native_rect(&mut self, _x: i32, _width: i32, height: i32) {
        self.set_height_px(height);
    }
}
