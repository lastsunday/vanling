//! Ending a page connection without turning a finished answer into a reset.

use embassy_net::tcp::{Error, State, TcpSocket};
use embassy_time::{Duration, Instant, Timer, with_timeout};

/// Bytes already handed to smoltcp must still be ACKed. A lost segment costs one RTO before
/// smoltcp resends it and the RTO backs off from a second, so a 16 KiB record on a lossy link
/// needs several: the old 1 s budget reset the socket mid-record and the peer could not
/// decrypt what did arrive.
const DRAIN_BUDGET: Duration = Duration::from_secs(10);
/// `flush` returns once our FIN is ACKed; the peer's FIN is usually already in.
const FIN_BUDGET: Duration = Duration::from_millis(500);

pub(super) async fn settle(socket: &mut TcpSocket<'_>) -> Result<(), Error> {
    // An aborted socket is already Closed and owns no tuple data; `flush` would wait on
    // `rst_pending` until its budget expires.
    if settled(socket.state()) {
        return Ok(());
    }
    socket.close();
    let drained = match with_timeout(DRAIN_BUDGET, socket.flush()).await {
        Ok(drained) => drained,
        Err(_) => {
            log::debug!(
                "[WEB] {} B were still unacknowledged after {DRAIN_BUDGET:?}",
                socket.send_queue()
            );
            Err(Error::ConnectionReset)
        }
    };
    let deadline = Instant::now() + FIN_BUDGET;
    while !settled(socket.state()) && Instant::now() < deadline {
        Timer::after(Duration::from_millis(2)).await;
    }
    if !settled(socket.state()) {
        log::debug!(
            "[WEB] no FIN from the peer, so the socket is reset from {:?}",
            socket.state()
        );
        socket.abort();
    }
    drained
}

/// Every other state is still owed a FIN exchange, so a reset there would lose data.
pub(super) fn settled(state: State) -> bool {
    matches!(state, State::Listen | State::Closed | State::TimeWait)
}
