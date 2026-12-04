use super::*;

#[test]
fn actual_client_archive_preserves_separate_receiving_clock() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "actual_client_archive_preserves_separate_receiving_clock",
    ) {
        return;
    }
    let mut source = GameClient::new().unwrap();
    source.set_frame(37);
    let saved = source.capture_archive().unwrap();
    let mut receiving = GameClient::new().unwrap();
    receiving.set_frame(900);
    let mut peer = GameClient::new().unwrap();
    peer.set_frame(1234);
    receiving.restore_from_archive(&saved).unwrap();
    assert_eq!(receiving.get_frame(), 37);
    assert_eq!(peer.get_frame(), 1234);
    assert_eq!(receiving.capture_archive().unwrap(), saved);
}

#[test]
fn actual_runtime_common_adapter_forwards_explicit_clock_capability() {
    crate::test_support::ensure_ambient_host();
    use game_engine::ClientFrameContext;
    let mut runtime = game_engine::XferLoad::new();
    let mut peer = game_engine::XferLoad::new();
    peer.set_client_frame_context(ClientFrameContext::Frame(1234))
        .unwrap();
    {
        let mut adapter = RuntimeCommonXferAdapter::new(&mut runtime);
        assert_eq!(
            adapter.client_frame_context(),
            Err(CommonXferStatus::InvalidData)
        );
        adapter
            .set_client_frame_context(ClientFrameContext::NoPresentation)
            .unwrap();
        assert_eq!(
            adapter.client_frame_context(),
            Ok(ClientFrameContext::NoPresentation)
        );
        adapter
            .set_client_frame_context(ClientFrameContext::Frame(0))
            .unwrap();
        assert_eq!(
            adapter.client_frame_context(),
            Ok(ClientFrameContext::Frame(0))
        );
    }
    assert_eq!(
        runtime.client_frame_context(),
        Ok(ClientFrameContext::Frame(0))
    );
    assert_eq!(
        peer.client_frame_context(),
        Ok(ClientFrameContext::Frame(1234))
    );
}
