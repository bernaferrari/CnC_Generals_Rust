/// C++ HAnim metadata of `animation_name`, from the client's asset hook.
pub(crate) fn animation_metadata(animation_name: &str) -> Option<crate::helpers::AnimationMetadata> {
    let hook = get_animation_metadata_hook()?;
    if animation_name.trim().is_empty() {
        return None;
    }
    hook(animation_name)
}
