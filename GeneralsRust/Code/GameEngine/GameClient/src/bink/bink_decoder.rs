#[derive(Debug, Clone)]
pub struct BinkVideoDecoder {}

impl BinkVideoDecoder {
    pub fn new(_version_char: u8, _flags: u32, _width: usize, _height: usize) -> Result<Self, ()> {
        Ok(Self {})
    }
}
