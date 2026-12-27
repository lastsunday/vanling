//! No-remote build: the remote WebSocket paths are not mounted.

use super::LinkWatch;
use super::tls::Stream;
use iot_core::web::Request;

pub(super) async fn try_serve(
    _stream: &mut Stream<'_, '_>,
    _request: &Request<'_>,
    _watch: &LinkWatch,
) -> bool {
    false
}
