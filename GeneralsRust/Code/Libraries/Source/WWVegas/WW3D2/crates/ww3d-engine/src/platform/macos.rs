/// Request foreground scheduling on the calling thread. Both the pose producer
/// and the submission worker are on the critical path of the next frame.
#[expect(unsafe_code, reason = "Darwin exposes calling-thread scheduling through pthreads")]
pub fn request_interactive_thread_qos() -> std::io::Result<()> {
    // SAFETY: no pointers cross the boundary. This affects only the calling
    // thread, and zero is a valid relative priority for this QoS class.
    let status = unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0)
    };
    if status == 0 {
        Ok(())
    } else {
        // pthread returns its error code directly, without setting errno.
        Err(std::io::Error::from_raw_os_error(status))
    }
}
