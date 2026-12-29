//! No-remote build: the remote WebSocket paths are not mounted.

use super::LinkWatch;
use super::tls::Stream;
use iot_core::web::Method;

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub(super) enum Target {
    Mirror,
    Scene,
}

pub(super) fn target(_method: Method, _path: &str) -> Option<Target> {
    None
}

pub(super) async fn serve(
    _stream: &mut Stream<'_, '_>,
    _key: Option<&str>,
    _watch: &LinkWatch,
    _target: Target,
) -> bool {
    false
}
