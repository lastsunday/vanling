//! Traffic counters at the driver boundary: every frame the IP stacks send or receive.

use core::cell::Cell;
use core::task::Context;

use embassy_net::driver::{Capabilities, Driver, HardwareAddress, LinkState, RxToken, TxToken};

/// Bytes since boot, shared by the station and setup stacks on the network task.
pub(crate) struct Traffic {
    rx: Cell<u64>,
    tx: Cell<u64>,
}

impl Traffic {
    pub(super) const fn new() -> Self {
        Self {
            rx: Cell::new(0),
            tx: Cell::new(0),
        }
    }

    pub(super) fn rx_bytes(&self) -> u64 {
        self.rx.get()
    }

    pub(super) fn tx_bytes(&self) -> u64 {
        self.tx.get()
    }

    fn add_rx(&self, bytes: usize) {
        self.rx.set(self.rx.get().wrapping_add(bytes as u64));
    }

    fn add_tx(&self, bytes: usize) {
        self.tx.set(self.tx.get().wrapping_add(bytes as u64));
    }
}

/// Authenticated WebSocket traffic since boot, across both lanes.
pub(crate) struct WsTraffic {
    rx_bytes: Cell<u64>,
    tx_bytes: Cell<u64>,
    rx_messages: Cell<u64>,
    tx_messages: Cell<u64>,
}

impl WsTraffic {
    pub(super) const fn new() -> Self {
        Self {
            rx_bytes: Cell::new(0),
            tx_bytes: Cell::new(0),
            rx_messages: Cell::new(0),
            tx_messages: Cell::new(0),
        }
    }

    pub(super) fn rx_bytes(&self) -> u64 {
        self.rx_bytes.get()
    }

    pub(super) fn tx_bytes(&self) -> u64 {
        self.tx_bytes.get()
    }

    pub(super) fn rx_messages(&self) -> u64 {
        self.rx_messages.get()
    }

    pub(super) fn tx_messages(&self) -> u64 {
        self.tx_messages.get()
    }

    pub(super) fn add_rx(&self, bytes: usize, message: bool) {
        self.rx_bytes
            .set(self.rx_bytes.get().wrapping_add(bytes as u64));
        if message {
            self.rx_messages.set(self.rx_messages.get().wrapping_add(1));
        }
    }

    pub(super) fn add_tx(&self, bytes: usize, message: bool) {
        self.tx_bytes
            .set(self.tx_bytes.get().wrapping_add(bytes as u64));
        if message {
            self.tx_messages.set(self.tx_messages.get().wrapping_add(1));
        }
    }
}

/// Wraps a driver so every consumed frame is counted before the stack handles it.
pub(crate) struct Counting<'a, D> {
    inner: D,
    traffic: &'a Traffic,
}

impl<'a, D: Driver> Counting<'a, D> {
    pub(super) fn new(inner: D, traffic: &'a Traffic) -> Self {
        Self { inner, traffic }
    }
}

impl<D: Driver> Driver for Counting<'_, D> {
    type RxToken<'x>
        = CountRx<'x, D::RxToken<'x>>
    where
        Self: 'x;
    type TxToken<'x>
        = CountTx<'x, D::TxToken<'x>>
    where
        Self: 'x;

    fn receive(&mut self, cx: &mut Context) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        let (rx, tx) = self.inner.receive(cx)?;
        Some((
            CountRx {
                inner: rx,
                traffic: self.traffic,
            },
            CountTx {
                inner: tx,
                traffic: self.traffic,
            },
        ))
    }

    fn transmit(&mut self, cx: &mut Context) -> Option<Self::TxToken<'_>> {
        Some(CountTx {
            inner: self.inner.transmit(cx)?,
            traffic: self.traffic,
        })
    }

    fn link_state(&mut self, cx: &mut Context) -> LinkState {
        self.inner.link_state(cx)
    }

    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn hardware_address(&self) -> HardwareAddress {
        self.inner.hardware_address()
    }
}

pub(crate) struct CountRx<'a, T> {
    inner: T,
    traffic: &'a Traffic,
}

impl<T: RxToken> RxToken for CountRx<'_, T> {
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        self.inner.consume(|frame| {
            self.traffic.add_rx(frame.len());
            f(frame)
        })
    }
}

pub(crate) struct CountTx<'a, T> {
    inner: T,
    traffic: &'a Traffic,
}

impl<T: TxToken> TxToken for CountTx<'_, T> {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        self.inner.consume(len, |frame| {
            self.traffic.add_tx(frame.len());
            f(frame)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeDriver;

    struct FakeRx(usize);
    struct FakeTx(usize);

    impl RxToken for FakeRx {
        fn consume<R, F>(self, f: F) -> R
        where
            F: FnOnce(&mut [u8]) -> R,
        {
            let mut frame = [0u8; 64];
            f(&mut frame[..self.0])
        }
    }

    impl TxToken for FakeTx {
        fn consume<R, F>(self, len: usize, f: F) -> R
        where
            F: FnOnce(&mut [u8]) -> R,
        {
            let mut frame = [0u8; 128];
            let len = len.min(frame.len());
            f(&mut frame[..len])
        }
    }

    impl Driver for FakeDriver {
        type RxToken<'a> = FakeRx;
        type TxToken<'a> = FakeTx;

        fn receive(&mut self, _cx: &mut Context) -> Option<(FakeRx, FakeTx)> {
            Some((FakeRx(60), FakeTx(0)))
        }

        fn transmit(&mut self, _cx: &mut Context) -> Option<FakeTx> {
            Some(FakeTx(40))
        }

        fn link_state(&mut self, _cx: &mut Context) -> LinkState {
            LinkState::Up
        }

        fn capabilities(&self) -> Capabilities {
            Capabilities::default()
        }

        fn hardware_address(&self) -> HardwareAddress {
            HardwareAddress::Ethernet([2, 0, 0, 0, 0, 1])
        }
    }

    #[test]
    fn websocket_counters_keep_control_frames_out_of_the_message_count() {
        let ws = WsTraffic::new();
        ws.add_rx(14, true);
        ws.add_rx(6, false);
        ws.add_tx(64, true);
        ws.add_tx(4, false);
        assert_eq!(ws.rx_bytes(), 20);
        assert_eq!(ws.rx_messages(), 1);
        assert_eq!(ws.tx_bytes(), 68);
        assert_eq!(ws.tx_messages(), 1);
    }

    #[test]
    fn consumed_frames_count_their_bytes_and_the_driver_passes_through() {
        let traffic = Traffic::new();
        let mut driver = Counting::new(FakeDriver, &traffic);
        let mut cx = Context::from_waker(core::task::Waker::noop());
        let (rx, tx) = driver.receive(&mut cx).expect("a frame is ready");
        let got = rx.consume(|frame| frame.len());
        assert_eq!(got, 60);
        let _ = tx;
        driver
            .transmit(&mut cx)
            .expect("a token is free")
            .consume(40, |_| {});
        assert_eq!(traffic.rx_bytes(), 60);
        assert_eq!(traffic.tx_bytes(), 40);
        assert_eq!(driver.link_state(&mut cx), LinkState::Up);
        assert_eq!(
            driver.hardware_address(),
            HardwareAddress::Ethernet([2, 0, 0, 0, 0, 1])
        );
    }
}
