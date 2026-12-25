use super::*;
use crate::services::Service;
use crate::shared::intent::{BusinessIntent, CertificateIntent};
use crate::shared::model::DeviceState;

#[test]
fn names_and_regeneration_are_written_and_forwarded() {
    let mut state = DeviceState::default();
    let mut service = CertificateService;
    let names = {
        let mut names = iot_core::drivers::credentials::CertNames::empty();
        names.set_from_text("panel.local").expect("a name");
        names
    };
    let (command, effects) = service.apply(
        &BusinessIntent::Certificate(CertificateIntent::SetNames(names)),
        &mut state,
    );
    assert_eq!(state.certificate.names, names);
    assert_eq!(
        command,
        Some(Command::Network(NetworkCommand::SetCertNames(names)))
    );
    assert_eq!(effects, Effects::NONE);

    let (command, _) = service.apply(
        &BusinessIntent::Certificate(CertificateIntent::Regenerate),
        &mut state,
    );
    assert_eq!(
        command,
        Some(Command::Network(NetworkCommand::RegenerateCa))
    );
}

#[test]
fn worker_reports_replace_the_effective_state() {
    let mut state = DeviceState::default();
    let mut service = CertificateService;
    let names = {
        let mut names = iot_core::drivers::credentials::CertNames::empty();
        names.set_from_text("panel.local").expect("a name");
        names
    };
    let (command, _) = service.apply(
        &BusinessIntent::Certificate(CertificateIntent::Names(names)),
        &mut state,
    );
    assert_eq!(command, None);
    assert_eq!(state.certificate.names, names);

    let (command, _) = service.apply(
        &BusinessIntent::Certificate(CertificateIntent::Fingerprint([7; 32])),
        &mut state,
    );
    assert_eq!(command, None);
    assert_eq!(state.certificate.fingerprint, Some([7; 32]));
}
