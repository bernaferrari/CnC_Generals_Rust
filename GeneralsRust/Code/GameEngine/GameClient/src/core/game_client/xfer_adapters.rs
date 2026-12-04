// Bridge the runtime and Common Xfer traits used by the remaining subsystem codecs.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

fn runtime_status_to_common(status: RuntimeXferStatus) -> CommonXferStatus {
    match status {
        RuntimeXferStatus::Invalid => CommonXferStatus::Invalid,
        RuntimeXferStatus::Ok => CommonXferStatus::Ok,
        RuntimeXferStatus::Eof => CommonXferStatus::Eof,
        RuntimeXferStatus::FileNotFound => CommonXferStatus::FileNotFound,
        RuntimeXferStatus::FileNotOpen => CommonXferStatus::FileNotOpen,
        RuntimeXferStatus::FileAlreadyOpen => CommonXferStatus::FileAlreadyOpen,
        RuntimeXferStatus::ReadError => CommonXferStatus::ReadError,
        RuntimeXferStatus::WriteError => CommonXferStatus::WriteError,
        RuntimeXferStatus::ModeUnknown => CommonXferStatus::ModeUnknown,
        RuntimeXferStatus::SkipError => CommonXferStatus::SkipError,
        RuntimeXferStatus::BeginEndMismatch => CommonXferStatus::BeginEndMismatch,
        RuntimeXferStatus::OutOfMemory => CommonXferStatus::OutOfMemory,
        RuntimeXferStatus::StringError => CommonXferStatus::StringError,
        RuntimeXferStatus::InvalidVersion => CommonXferStatus::InvalidVersion,
        RuntimeXferStatus::InvalidParameters => CommonXferStatus::InvalidParameters,
        RuntimeXferStatus::InvalidData => CommonXferStatus::InvalidData,
        RuntimeXferStatus::ListNotEmpty => CommonXferStatus::ListNotEmpty,
        RuntimeXferStatus::UnknownString => CommonXferStatus::UnknownString,
        RuntimeXferStatus::UnknownBlock | RuntimeXferStatus::ErrorUnknown => {
            CommonXferStatus::ErrorUnknown
        }
    }
}

fn runtime_status_to_io(status: RuntimeXferStatus) -> io::Error {
    io::Error::new(
        match status {
            RuntimeXferStatus::Eof => ErrorKind::UnexpectedEof,
            RuntimeXferStatus::FileNotFound => ErrorKind::NotFound,
            RuntimeXferStatus::InvalidParameters | RuntimeXferStatus::InvalidVersion => {
                ErrorKind::InvalidInput
            }
            RuntimeXferStatus::InvalidData
            | RuntimeXferStatus::UnknownString
            | RuntimeXferStatus::UnknownBlock => ErrorKind::InvalidData,
            RuntimeXferStatus::WriteError => ErrorKind::WriteZero,
            _ => ErrorKind::Other,
        },
        format!("{status:?}"),
    )
}

/// Adapt the runtime save-game Xfer ABI to the older Common snapshot trait.
///
/// Several live GameClient systems still implement the Common `Snapshotable`
/// contract. Keeping this adapter crate-visible prevents individual systems
/// from inventing partial, incompatible serializers for the runtime chunk
/// stream.
pub(crate) struct RuntimeCommonXferAdapter<'a> {
    inner: &'a mut dyn RuntimeXfer,
}

impl<'a> RuntimeCommonXferAdapter<'a> {
    pub(crate) fn new(inner: &'a mut dyn RuntimeXfer) -> Self {
        Self { inner }
    }
}

impl Xfer for RuntimeCommonXferAdapter<'_> {
    fn client_frame_context(&self) -> Result<game_engine::ClientFrameContext, CommonXferStatus> {
        self.inner
            .client_frame_context()
            .map_err(runtime_status_to_common)
    }

    fn set_client_frame_context(
        &mut self,
        context: game_engine::ClientFrameContext,
    ) -> Result<(), CommonXferStatus> {
        self.inner
            .set_client_frame_context(context)
            .map_err(runtime_status_to_common)
    }

    fn get_xfer_mode(&self) -> CommonXferMode {
        match self.inner.get_xfer_mode() {
            RuntimeXferMode::Invalid => CommonXferMode::Invalid,
            RuntimeXferMode::Save => CommonXferMode::Save,
            RuntimeXferMode::Load => CommonXferMode::Load,
            RuntimeXferMode::Crc => CommonXferMode::Crc,
        }
    }

    fn get_identifier(&self) -> &str {
        self.inner.get_identifier()
    }

    fn set_options(&mut self, options: u32) {
        self.inner.set_options(options);
    }

    fn clear_options(&mut self, options: u32) {
        self.inner.clear_options(options);
    }

    fn get_options(&self) -> u32 {
        self.inner.get_options()
    }

    fn open(&mut self, identifier: &str) -> Result<(), CommonXferStatus> {
        self.inner
            .open(identifier.to_string())
            .map_err(runtime_status_to_common)
    }

    fn close(&mut self) -> Result<(), CommonXferStatus> {
        self.inner.close().map_err(runtime_status_to_common)
    }

    fn begin_block(
        &mut self,
    ) -> Result<game_engine::common::system::XferBlockSize, CommonXferStatus> {
        self.inner.begin_block().map_err(runtime_status_to_common)
    }

    fn end_block(&mut self) -> Result<(), CommonXferStatus> {
        self.inner.end_block().map_err(runtime_status_to_common)
    }

    fn skip(&mut self, data_size: i32) -> Result<(), CommonXferStatus> {
        self.inner.skip(data_size).map_err(runtime_status_to_common)
    }

    fn xfer_snapshot(&mut self, _snapshot: &mut dyn Snapshotable) -> Result<(), CommonXferStatus> {
        Err(CommonXferStatus::ModeUnknown)
    }

    fn xfer_ascii_string(&mut self, ascii_string_data: &mut String) -> io::Result<()> {
        self.inner
            .xfer_ascii_string(ascii_string_data)
            .map_err(runtime_status_to_io)
    }

    fn xfer_unicode_string(&mut self, unicode_string_data: &mut String) -> io::Result<()> {
        self.inner
            .xfer_unicode_string(unicode_string_data)
            .map_err(runtime_status_to_io)
    }

    fn xfer_implementation(&mut self, data: &mut [u8]) -> io::Result<()> {
        self.inner.xfer_implementation(data).map_err(runtime_status_to_io)
    }

    fn xfer_readonly(&mut self, data: &[u8]) -> io::Result<()> {
        self.inner.xfer_readonly(data).map_err(runtime_status_to_io)
    }
}
