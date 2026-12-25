use super::*;
#[derive(Default)]
struct Receiver {
    files: Vec<String>,
}
impl ReplayMenuReceiver for Receiver {
    fn version_differs(&mut self, _: &str) -> bool {
        false
    }
    fn playback_file(&mut self, file: String) -> Result<(), String> {
        self.files.push(file);
            Ok(())
    }
    fn restart(&mut self) -> Result<(), String> {
        unreachable!("test selects Load only")
    }
}
