//! The local media worker's side of a frame: commands earned by state transitions wait here
//! until the bounded worker queue has room, and a board with no file storage drops them.

use alloc::vec::Vec;
use core::any::TypeId;
use embassy_sync::channel::TrySendError;

use crate::runtime::feature::remote::RemoteHub;
use crate::runtime::system::System;
use crate::runtime::workers::{Media, MediaQueue};
use crate::shared::intent::{BusinessIntent, MediaIntent};
use crate::shared::model::{Command, LocalMediaKind, MediaCommand};
use crate::state::DeviceManager;
use iot_core::drivers::media;

const COMMAND_SLOTS: usize = 8;

pub(crate) struct MediaSystem {
    media: &'static Media,
    enabled: bool,
    remote: &'static RemoteHub,
    commands: Vec<MediaCommand>,
    text_seq: u32,
}

impl MediaSystem {
    pub(crate) fn new(media: &'static Media, enabled: bool, remote: &'static RemoteHub) -> Self {
        Self {
            media,
            enabled,
            remote,
            commands: Vec::new(),
            text_seq: 0,
        }
    }
}

fn browser_owns_video(remote: &RemoteHub) -> bool {
    media::wanted() & (media::WANT_VIDEO | media::WANT_REMOTE | media::WANT_MIRROR) != 0
        || remote.has_demand(0)
        || remote.has_scene_demand()
}

fn queue(to: &MediaQueue, command: MediaCommand) -> bool {
    match to.try_send(command) {
        Ok(()) => true,
        Err(TrySendError::Full(command)) => {
            log::warn!("[MEDIA] {command:?} waiting for the worker queue");
            false
        }
    }
}

impl System for MediaSystem {
    fn tick(&mut self, manager: &mut DeviceManager, _now_ms: u32) {
        if !self.enabled {
            self.commands.clear();
            return;
        }
        // Recording and recording playback own the card and the speaker: a local session
        // that was already open yields before this frame reaches the worker.
        let conflict = {
            let state = manager.state_ref();
            let recording = state.recording.active || state.recording.playing.is_some();
            let video_yield = state.local_media.kind == LocalMediaKind::Video
                && state.local_media.is_busy()
                && browser_owns_video(self.remote);
            (state.local_media.is_busy() && recording) || video_yield
        };
        if conflict
            && let Some(Command::Media(command)) =
                manager.apply_business(BusinessIntent::Media(MediaIntent::Stop))
        {
            self.commands.push(command);
        }
        if let Some(page) = self.media.text.latest(&mut self.text_seq) {
            manager.apply_text_page(&page);
        }
        if manager.take_text_next() {
            if self.commands.len() >= COMMAND_SLOTS {
                self.commands.remove(0);
                log::warn!("[MEDIA] command queue full; dropped the oldest request");
            }
            self.commands.push(MediaCommand::TextNext);
        }
        let mut sent = 0;
        for command in &self.commands {
            if !queue(&self.media.to, *command) {
                break;
            }
            sent += 1;
        }
        if sent > 0 {
            self.commands.drain(..sent);
        }
    }

    fn takes(&self) -> Option<TypeId> {
        Some(TypeId::of::<MediaCommand>())
    }

    fn take(&mut self, command: &mut Option<Command>) {
        match command.take() {
            Some(Command::Media(command)) => {
                if self.commands.len() >= COMMAND_SLOTS {
                    self.commands.remove(0);
                    log::warn!("[MEDIA] command queue full; dropped the oldest request");
                }
                self.commands.push(command);
            }
            other => *command = other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::workers::Media;
    use crate::shared::model::{FilePath, LocalMediaKind};
    use crate::state::DeviceManager;

    fn worker() -> &'static Media {
        alloc::boxed::Box::leak(alloc::boxed::Box::new(Media::new()))
    }

    fn hub() -> &'static RemoteHub {
        alloc::boxed::Box::leak(alloc::boxed::Box::new(RemoteHub::new()))
    }

    fn take(system: &mut MediaSystem, command: Command) {
        let mut slot = Some(command);
        system.take(&mut slot);
        assert!(slot.is_none());
    }

    #[test]
    fn enabled_system_forwards_commands_in_order() {
        let media = worker();
        let mut system = MediaSystem::new(media, true, hub());
        let mut manager = DeviceManager::new();
        let path = FilePath::parse("music/a.mp3").unwrap();
        take(
            &mut system,
            Command::Media(MediaCommand::Open {
                kind: LocalMediaKind::Music,
                path,
                generation: 1,
            }),
        );
        take(&mut system, Command::Media(MediaCommand::Stop));
        system.tick(&mut manager, 0);
        assert_eq!(
            media.to.try_receive(),
            Ok(MediaCommand::Open {
                kind: LocalMediaKind::Music,
                path,
                generation: 1,
            })
        );
        assert_eq!(media.to.try_receive(), Ok(MediaCommand::Stop));
        assert!(media.to.try_receive().is_err());
    }

    #[test]
    fn disabled_system_drops_commands_and_never_fills_the_queue() {
        let media = worker();
        let mut system = MediaSystem::new(media, false, hub());
        let mut manager = DeviceManager::new();
        take(&mut system, Command::Media(MediaCommand::Stop));
        system.tick(&mut manager, 0);
        assert!(media.to.try_receive().is_err());
    }

    #[test]
    fn active_recording_stops_a_running_local_session() {
        use crate::shared::intent::{BusinessIntent, MediaIntent, RecordingIntent};
        use crate::shared::model::Backed;
        use crate::state::Boot;
        let media = worker();
        let mut system = MediaSystem::new(media, true, hub());
        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files: true,
                recording: true,
                ..Backed::NONE
            },
            ..Boot::default()
        });
        let track = FilePath::parse("music/a.wav").unwrap();
        manager.apply_business(BusinessIntent::Media(MediaIntent::PlayMusic(track)));
        assert!(manager.state_ref().local_media.is_busy());
        manager.apply_business(BusinessIntent::Recording(RecordingIntent::Start));
        system.tick(&mut manager, 0);
        assert!(manager.state_ref().local_media.is_idle());
        assert_eq!(media.to.try_receive(), Ok(MediaCommand::Stop));
    }

    #[test]
    fn recording_playback_stops_a_running_local_session() {
        use crate::shared::intent::{BusinessIntent, MediaIntent, RecordingIntent};
        use crate::shared::model::{Backed, RecordingSummary};
        use crate::state::Boot;
        let media = worker();
        let mut system = MediaSystem::new(media, true, hub());
        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files: true,
                recording: true,
                ..Backed::NONE
            },
            ..Boot::default()
        });
        manager.apply_recordings(&[RecordingSummary {
            id: 0,
            ms: 1000,
            bytes: 100,
        }]);
        let track = FilePath::parse("music/a.wav").unwrap();
        manager.apply_business(BusinessIntent::Media(MediaIntent::PlayMusic(track)));
        assert!(manager.state_ref().local_media.is_busy());
        manager.apply_business(BusinessIntent::Recording(RecordingIntent::Play(0)));
        assert_eq!(manager.state_ref().recording.playing, Some(0));
        system.tick(&mut manager, 0);
        assert!(manager.state_ref().local_media.is_idle());
        assert_eq!(media.to.try_receive(), Ok(MediaCommand::Stop));
    }

    #[cfg(feature = "localpage")]
    #[test]
    fn browser_video_demand_stops_local_video_and_returns_to_files() {
        use crate::runtime::coordinator::systems::test_support::media_lock;
        use crate::shared::intent::{BusinessIntent, MediaIntent};
        use crate::shared::model::{Backed, FilePath};
        use crate::shared::route::PageId;
        use crate::state::Boot;
        let _media = media_lock();
        media::demand(media::WANT_VIDEO);
        let media = worker();
        let mut system = MediaSystem::new(media, true, hub());
        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files: true,
                ..Backed::NONE
            },
            ..Boot::default()
        });
        let clip = FilePath::parse("clips/loop.mjpg").unwrap();
        manager.apply_business(BusinessIntent::Media(MediaIntent::PlayVideo(clip)));
        assert_eq!(manager.state_ref().page(), PageId::Video);
        assert!(manager.state_ref().local_media.is_busy());
        system.tick(&mut manager, 0);
        assert!(manager.state_ref().local_media.is_idle());
        assert_eq!(manager.state_ref().page(), PageId::Files);
        assert_eq!(media.to.try_receive(), Ok(MediaCommand::Stop));
        media::release(media::WANT_VIDEO);
    }

    #[cfg(feature = "localpage")]
    #[test]
    fn a_published_text_page_reaches_the_page_and_bottom_scroll_queues_text_next() {
        use crate::shared::intent::{BusinessIntent, MediaIntent};
        use crate::shared::model::{Backed, FilePath};
        use crate::shared::route::PageId;
        use crate::shared::text::TextPageData;
        use crate::state::Boot;

        let media = worker();
        let mut system = MediaSystem::new(media, true, hub());
        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files: true,
                ..Backed::NONE
            },
            boot_page: PageId::Text,
            ..Boot::default()
        });
        let path = FilePath::parse("notes/a.txt").unwrap();
        manager.apply_business(BusinessIntent::Media(MediaIntent::OpenText(path)));
        assert_eq!(manager.state_ref().page(), PageId::Text);

        let mut text = alloc::string::String::new();
        for index in 0..12 {
            text.push_str(&alloc::format!("line {index:02} window text\n"));
        }
        let bytes = text.as_bytes();
        let mut page = TextPageData::cleared();
        page.file = true;
        page.page = 1;
        page.more = true;
        page.len = bytes.len() as u16;
        page.window[..bytes.len()].copy_from_slice(bytes);
        media.text.publish(page);

        system.tick(&mut manager, 0);
        let shown = manager.services().snapshot(PageId::Text).text;
        assert!(shown.file);
        assert_eq!(shown.page, 1);
        assert!(shown.more);
        assert_eq!(
            &shown.window[..usize::from(shown.window_len)],
            bytes,
            "the coordinator copies the worker page into the page snapshot"
        );

        {
            let page = manager.services_mut().text();
            for _ in 0..64 {
                page.scroll.scroll(0, 10, 0);
            }
        }
        manager.tick_pages(0);
        system.tick(&mut manager, 0);
        assert_eq!(media.to.try_receive(), Ok(MediaCommand::TextNext));

        let mut second = TextPageData::cleared();
        second.file = true;
        second.page = 2;
        second.limited = true;
        second.len = 5;
        second.window[..5].copy_from_slice(b"tail!");
        media.text.publish(second);
        system.tick(&mut manager, 0);
        let shown = manager.services().snapshot(PageId::Text).text;
        assert_eq!(shown.page, 2);
        assert!(shown.limited);
        assert!(!shown.more);
        assert_eq!(&shown.window[..usize::from(shown.window_len)], b"tail!");
        assert!(media.to.try_receive().is_err(), "no extra worker command");

        media.text.clear();
        system.tick(&mut manager, 0);
        assert!(!manager.services().snapshot(PageId::Text).text.file);
    }

    #[test]
    fn a_full_worker_queue_keeps_pending_commands_for_the_next_tick() {
        let media = worker();
        let mut system = MediaSystem::new(media, true, hub());
        let mut manager = DeviceManager::new();
        for _ in 0..6 {
            take(&mut system, Command::Media(MediaCommand::Stop));
        }
        system.tick(&mut manager, 0);
        for _ in 0..4 {
            assert_eq!(media.to.try_receive(), Ok(MediaCommand::Stop));
        }
        assert!(media.to.try_receive().is_err());
        system.tick(&mut manager, 5);
        assert_eq!(media.to.try_receive(), Ok(MediaCommand::Stop));
        assert_eq!(media.to.try_receive(), Ok(MediaCommand::Stop));
        assert!(media.to.try_receive().is_err());
        system.tick(&mut manager, 10);
        assert!(media.to.try_receive().is_err());
    }
}
