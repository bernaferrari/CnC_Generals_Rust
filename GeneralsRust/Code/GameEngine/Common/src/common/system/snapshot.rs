////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// FILE: snapshot.rs ///////////////////////////////////////////////////////////
// C++ Snapshot is an abstract interface (Snapshot.h:20-46).
///////////////////////////////////////////////////////////////////////////////

use super::xfer::Xfer;

/// Snapshot trait for objects that can be serialized and have their state saved/loaded.
///
/// C++ `Snapshot` (`Snapshot.h:20-46`) is abstract with `crc` / `xfer` /
/// `loadPostProcess`. This trait is the live Rust equivalent.
pub trait Snapshotable {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String>;
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String>;
    fn load_post_process(&mut self) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::super::xfer::Xfer;
    use super::super::xfer_load::XferLoad;
    use super::super::xfer_save::XferSave;
    use super::*;
    use std::io::Cursor;

    /// C++ `Xfer::xferSnapshot(Snapshot*)` (`Xfer.h:108`) takes the abstract
    /// Snapshot interface (`Snapshot.h:20-46`), not a byte-buffer container.
    /// Pre-fix Rust required the invented `Snapshot` struct as the payload type.
    #[test]
    fn xfer_snapshot_dispatches_through_snapshotable() {
        struct Tiny {
            value: u32,
        }
        impl Snapshotable for Tiny {
            fn crc(&self, _xfer: &mut dyn Xfer) -> Result<(), String> {
                Ok(())
            }
            fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
                xfer.xfer_unsigned_int(&mut self.value)
                    .map_err(|e| e.to_string())
            }
            fn load_post_process(&mut self) -> Result<(), String> {
                Ok(())
            }
        }

        let mut saved = Tiny { value: 0xA11C_E5 };
        let mut encoded = Vec::new();
        {
            let mut save = XferSave::new(Cursor::new(&mut encoded), 1);
            save.xfer_snapshot(&mut saved).expect("save Snapshotable");
        }

        let mut loaded = Tiny { value: 0 };
        {
            let mut load = XferLoad::new(Cursor::new(&encoded), 1);
            load.xfer_snapshot(&mut loaded).expect("load Snapshotable");
        }
        assert_eq!(loaded.value, 0xA11C_E5);
    }
}
