//! Drive can create immutable event files, but has no folder-wide CAS.
//! Check the live change feed before publication and again before acknowledgement.
use super::{CheckedEventWrite, DriveDiscovery, DriveEventStore, EventId, NookError};
use std::collections::BTreeSet;

pub(crate) struct DrivePublication<'a> {
    pub(crate) events: &'a [CheckedEventWrite<'a>],
    pub(crate) approved: &'a BTreeSet<EventId>,
    pub(crate) discovery: &'a mut DriveDiscovery,
}

impl DriveEventStore<'_> {
    pub(crate) async fn publish_events(
        &self,
        request: DrivePublication<'_>,
    ) -> Result<(), NookError> {
        let DrivePublication {
            events,
            approved,
            discovery,
        } = request;
        if events.iter().any(|event| event.location() != self.location) {
            return Err(NookError::Drive(
                "Drive write targets another log".to_owned(),
            ));
        }
        let mut expected = approved.clone();
        let mut current = self.discover_event_ids(discovery).await?;
        if !approved.is_subset(&current) {
            return Err(NookError::Drive(
                "Drive lost a previously admitted event".to_owned(),
            ));
        }
        if current
            .difference(approved)
            .any(|id| !events.iter().any(|event| event.event_id() == id))
        {
            return Err(NookError::CloudInventoryConflict);
        }
        // Lost responses can leave submitted IDs visible. Recheck their
        // signed bytes with the same exact-name lookup as a new addition.
        expected.extend(current.difference(approved).cloned());
        for event in events {
            let digest = self.put_drive_event(event).await?;
            expected.insert(event.event_id().clone());
            current = self.discover_event_ids(discovery).await?;
            if !expected.is_subset(&current) || !discovery.confirms(event.event_id(), &digest) {
                return Err(NookError::Drive(
                    "Drive did not confirm the published inventory".to_owned(),
                ));
            }
            if current != expected {
                return Err(NookError::CloudInventoryConflict);
            }
        }
        Ok(())
    }
}
