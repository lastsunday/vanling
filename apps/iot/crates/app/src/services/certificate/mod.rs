//! The Certificate service: the device CA's names and regeneration, and the worker's reports.

#[cfg(test)]
mod tests;

use crate::shared::intent::{BusinessIntent, CertificateIntent};
use crate::shared::model::{Command, DeviceState, Effects, NetworkCommand};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CertificateService;

impl Service for CertificateService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Certificate(intent) = intent else {
            return (None, Effects::NONE);
        };
        match intent {
            CertificateIntent::SetNames(names) => {
                state.certificate.names = *names;
                (
                    Some(Command::Network(NetworkCommand::SetCertNames(*names))),
                    Effects::NONE,
                )
            }
            CertificateIntent::Regenerate => (
                Some(Command::Network(NetworkCommand::RegenerateCa)),
                Effects::NONE,
            ),
            CertificateIntent::Names(names) => {
                state.certificate.names = *names;
                (None, Effects::NONE)
            }
            CertificateIntent::Fingerprint(fingerprint) => {
                state.certificate.fingerprint = Some(*fingerprint);
                (None, Effects::NONE)
            }
        }
    }
}
