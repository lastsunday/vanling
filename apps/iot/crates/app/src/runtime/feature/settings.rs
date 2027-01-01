//! Persisted settings shared by the network worker's waits and its command loops.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;

use embassy_futures::select::{Either, select};
use iot_core::drivers::credentials::{FlashRegion, Store};
use iot_core::web::WebConfig;
use iot_core::web::key::DeviceKey;

use crate::runtime::workers::{NetworkInbox, PageWatch};
use crate::shared::model::{LogConfig, NetworkCommand, PcfConfig, SntpServer, UtcOffset};
use crate::state::PageId;

/// Stores a settings command that needs no live session; returns whether the command was one.
pub(crate) fn remember<R: FlashRegion>(
    saved: Option<&mut Store<R>>,
    command: &NetworkCommand,
) -> bool {
    match command {
        NetworkCommand::SetKey(key) => {
            remember_key(saved, *key);
            true
        }
        NetworkCommand::SetWeb(web) => {
            remember_web(saved, *web);
            true
        }
        NetworkCommand::SetTimezone(timezone) => {
            remember_timezone(saved, *timezone);
            true
        }
        NetworkCommand::SetSntpServer(server) => {
            remember_sntp_server(saved, *server);
            true
        }
        NetworkCommand::SetPcfConfig(config) => {
            remember_pcf_config(saved, *config);
            true
        }
        NetworkCommand::SetLogConfig(config) => {
            remember_log_config(saved, *config);
            true
        }
        _ => false,
    }
}

/// Waits for `page` to show while draining persisted settings. Other commands stay queued in
/// order behind the settings that were applied; only the commands taken while waiting are
/// returned to the inbox before that caller resumes.
pub(crate) async fn wait_for_page<C, F>(
    commands: &NetworkInbox,
    page: &PageWatch,
    wanted: PageId,
    ctx: &mut C,
    mut apply: F,
) where
    F: for<'a> FnMut(&'a mut C, &'a NetworkCommand) -> Pin<Box<dyn Future<Output = bool> + 'a>>,
{
    let mut deferred = Vec::new();
    loop {
        if page.shows(wanted) {
            if !deferred.is_empty() {
                let newer = commands.take_where(|_| true);
                for command in deferred.drain(..).chain(newer) {
                    commands.publish(command);
                }
            }
            return;
        }
        match select(page.wait_change(), commands.receive()).await {
            Either::First(()) => {}
            Either::Second(command) => {
                if !apply(ctx, &command).await {
                    deferred.push(command);
                }
            }
        }
    }
}

/// Keeps the key the setup page chose. The page already switched the running key, so a part
/// that refuses the write costs the next boot, not this one.
fn remember_key<R: FlashRegion>(saved: Option<&mut Store<R>>, key: DeviceKey) {
    match saved {
        Some(store) => match store.set_key(Some(key)) {
            Ok(true) => log::info!("[WEB] the device key is kept across resets"),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[WEB] the part would not keep the device key ({error:?}); this boot only"
            ),
        },
        None => log::warn!(
            "[WEB] this board keeps no credential store, so the device key dies with the power"
        ),
    }
}

/// Keeps the station listeners the setup page chose for the next mount.
fn remember_web<R: FlashRegion>(saved: Option<&mut Store<R>>, web: WebConfig) {
    match saved {
        Some(store) => match store.set_web(web) {
            Ok(true) => log::info!(
                "[WEB] the station listeners are kept: http {}, https {}, redirect {}",
                web.http,
                web.https,
                web.redirect
            ),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[WEB] the part would not keep the web settings ({error:?}); this boot only"
            ),
        },
        None => log::warn!(
            "[WEB] this board keeps no credential store, so the web settings die with the power"
        ),
    }
}

/// Keeps the fixed local display offset for the next boot.
fn remember_timezone<R: FlashRegion>(saved: Option<&mut Store<R>>, timezone: UtcOffset) {
    match saved {
        Some(store) => match store.set_timezone(timezone) {
            Ok(true) => log::info!("[CLOCK] timezone kept as {}", timezone.minutes()),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[CLOCK] the part would not keep the timezone ({error:?}); this boot only"
            ),
        },
        None => log::warn!("[CLOCK] this board keeps no credential store; the timezone is lost"),
    }
}

/// Keeps the selected SNTP server for the next boot.
fn remember_sntp_server<R: FlashRegion>(saved: Option<&mut Store<R>>, server: SntpServer) {
    match saved {
        Some(store) => match store.set_sntp_server(server) {
            Ok(true) => log::info!("[CLOCK] SNTP server kept as {}", server.as_str()),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[CLOCK] the part would not keep the SNTP server ({error:?}); this boot only"
            ),
        },
        None => log::warn!("[CLOCK] this board keeps no credential store; the SNTP server is lost"),
    }
}

/// Keeps the PCF8591 channel meanings for the next boot.
fn remember_pcf_config<R: FlashRegion>(saved: Option<&mut Store<R>>, config: PcfConfig) {
    match saved {
        Some(store) => match store.set_pcf_config(config) {
            Ok(true) => log::info!("[PCF] PCF8591 channel meanings kept"),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[PCF] the part would not keep the PCF8591 channel meanings ({error:?}); this boot only"
            ),
        },
        None => log::warn!(
            "[PCF] this board keeps no credential store; the PCF8591 channel meanings are lost"
        ),
    }
}

/// Keeps the system log flush/retention settings for the next boot.
fn remember_log_config<R: FlashRegion>(saved: Option<&mut Store<R>>, config: LogConfig) {
    match saved {
        Some(store) => match store.set_log_config(config) {
            Ok(true) => log::info!(
                "[LOG] system log settings kept: flush {}s, segment {} B, total {} B, retention {} d",
                config.flush_interval_secs,
                config.segment_bytes,
                config.total_bytes,
                config.retention_days
            ),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[LOG] the part would not keep the system log settings ({error:?}); this boot only"
            ),
        },
        None => log::warn!(
            "[LOG] this board keeps no credential store; the system log settings die with the power"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::model::PcfChannelKind;
    use core::ops::Range;
    use core::task::{Context, Waker};
    use iot_core::drivers::credentials::{RegionError, SLOT_BYTES, SLOTS};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone)]
    struct SharedFlash(Rc<RefCell<Vec<u8>>>);

    impl SharedFlash {
        fn new() -> Self {
            Self(Rc::new(RefCell::new(vec![
                0xFF;
                SLOT_BYTES as usize * SLOTS
            ])))
        }

        fn range(offset: u32, bytes: u32, len: usize) -> Result<Range<usize>, RegionError> {
            let end = offset.checked_add(bytes).ok_or(RegionError::OutOfRange)?;
            if end > len as u32 {
                return Err(RegionError::OutOfRange);
            }
            Ok(offset as usize..end as usize)
        }
    }

    impl FlashRegion for SharedFlash {
        fn len(&self) -> u32 {
            self.0.borrow().len() as u32
        }

        fn read(&mut self, offset: u32, into: &mut [u8]) -> Result<(), RegionError> {
            let bytes = self.0.borrow();
            let range = Self::range(offset, into.len() as u32, bytes.len())?;
            into.copy_from_slice(&bytes[range]);
            Ok(())
        }

        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), RegionError> {
            let mut flash = self.0.borrow_mut();
            let range = Self::range(offset, bytes.len() as u32, flash.len())?;
            flash[range].copy_from_slice(bytes);
            Ok(())
        }

        fn erase(&mut self, offset: u32, bytes: u32) -> Result<(), RegionError> {
            let mut flash = self.0.borrow_mut();
            let range = Self::range(offset, bytes, flash.len())?;
            flash[range].fill(0xFF);
            Ok(())
        }
    }

    fn cx() -> Context<'static> {
        Context::from_waker(Waker::noop())
    }

    #[test]
    fn offline_pcf_config_survives_a_restart_and_other_commands_keep_their_order() {
        let commands = NetworkInbox::new();
        let page = PageWatch::new();
        let flash = SharedFlash::new();
        let (mut store, _) = Store::open(flash.clone());
        let mut saved = Some(&mut store);
        let mut config = PcfConfig::default();
        config.set_channel(0x48, 0, PcfChannelKind::Ldr);
        commands.publish(NetworkCommand::SetPcfConfig(config));
        commands.publish(NetworkCommand::Leave);
        commands.publish(NetworkCommand::SetPcfConfig(config));

        {
            let mut future = core::pin::pin!(wait_for_page(
                &commands,
                &page,
                PageId::Network,
                &mut saved,
                |saved, command| {
                    Box::pin(async move { remember(saved.as_deref_mut(), command) })
                        as Pin<Box<dyn Future<Output = bool> + '_>>
                },
            ));
            assert!(future.as_mut().poll(&mut cx()).is_pending());
            commands.publish(NetworkCommand::ScanNow);
            page.publish(PageId::Network);
            assert!(future.as_mut().poll(&mut cx()).is_ready());
        }
        drop(saved);

        let (reopened, _) = Store::open(flash);
        assert_eq!(reopened.pcf_config(), config);
        assert_eq!(commands.try_receive(), Some(NetworkCommand::Leave));
        assert_eq!(commands.try_receive(), Some(NetworkCommand::ScanNow));
        assert!(commands.try_receive().is_none());
    }

    #[test]
    fn a_log_config_command_is_written_to_the_store_and_survives_reopen() {
        let flash = SharedFlash::new();
        let (mut store, _) = Store::open(flash.clone());
        let config = LogConfig {
            enabled: false,
            flush_interval_secs: 45,
            segment_bytes: 256 * 1024,
            total_bytes: 4 * 1024 * 1024,
            retention_days: 14,
        };
        let command = NetworkCommand::SetLogConfig(config);
        assert!(remember(Some(&mut store), &command));
        drop(store);

        let (reopened, _) = Store::open(flash);
        assert_eq!(reopened.log_config(), config);
    }
}
