use super::{
    Continuation, Delta, DriveDiscovery, FIRST, FetchRoute, FetchStub, File, Fixture, InventoryEnd,
    SECOND,
};
use crate::NookError;
use crate::storage::checked_event_write::tests::EventFixture;
use crate::storage::drive_events::DrivePublication;
use crate::storage::event_store::EventStore;
use nook_core::Sha256Hex;
use std::{collections::BTreeSet, str};
use wasm_bindgen_test::wasm_bindgen_test;

const UPLOAD: &str = "upload/drive/v3/files?uploadType=multipart";
const MEDIA: &str = "files/created?alt=media";

impl File {
    fn signed(id: &'static str, event: &EventFixture) -> Self {
        Self {
            sha256_checksum: Sha256Hex::from_bytes(&event.bytes).into_inner(),
            ..Self::event(id, event.event_id.encoded_digest())
        }
    }
}

#[derive(serde::Serialize)]
struct Created {
    id: &'static str,
}

impl Created {
    fn route() -> anyhow::Result<FetchRoute> {
        Ok(FetchRoute::ok(
            "POST",
            UPLOAD,
            &serde_json::to_string(&Self { id: "created" })?,
        ))
    }
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test callback"
    )
)]
async fn warm_publication_checks_only_the_target_name_and_confirms_uploaded_bytes_and_feed()
-> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let store = fixture.store("vault");
    let event = EventFixture::new()?;
    let mut discovery = DriveDiscovery::default();
    let stub = FetchStub::install(vec![
        Fixture::start()?,
        Fixture::list()?,
        Fixture::idle("initial")?,
        Fixture::idle("warm")?,
        Fixture::empty()?,
        Created::route()?,
        FetchRoute::ok("GET", MEDIA, str::from_utf8(&event.bytes)?),
        Fixture::page(
            "warm",
            vec![File::signed("created", &event).change()],
            Continuation::NewStartPageToken("saved"),
        )?,
        Fixture::idle("saved")?,
    ])?;
    let approved = store.discover_event_ids(&mut discovery).await?;
    store
        .publish_events(DrivePublication {
            approved: &approved,
            discovery: &mut discovery,
            events: &[event.checked(&fixture.location)?],
        })
        .await?;
    let mut expected = approved;
    expected.insert(event.event_id);
    assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
    let calls = stub.calls();
    let [_, _, _, pre, lookup, create, read, post, next] = calls.as_slice() else {
        anyhow::bail!("unexpected Drive traffic")
    };
    assert!(pre.contains("pageToken=warm"));
    assert!(urlencoding::decode(lookup)?.contains("?q=name = '"));
    assert!(create.contains(UPLOAD) && read.contains(MEDIA));
    assert!(post.contains("pageToken=warm") && next.contains("pageToken=saved"));
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test callback"
    )
)]
async fn new_unapproved_event_and_failed_readback_never_acknowledge_an_upload() -> anyhow::Result<()>
{
    let fixture = Fixture::new()?;
    let store = fixture.store("vault");
    let event = EventFixture::new()?;
    let mut discovery = DriveDiscovery::default();
    let stub = FetchStub::install(vec![
        Fixture::start()?,
        Fixture::empty()?,
        Fixture::idle("initial")?,
        Fixture::page(
            "warm",
            vec![File::event("b", SECOND).change()],
            Continuation::NewStartPageToken("peer"),
        )?,
        Fixture::idle("peer")?,
        Fixture::empty()?,
        Created::route()?,
        FetchRoute::ok("GET", MEDIA, "corrupt"),
    ])?;
    let approved = store.discover_event_ids(&mut discovery).await?;
    let checked = [event.checked(&fixture.location)?];
    assert!(matches!(
        store
            .publish_events(DrivePublication {
                approved: &approved,
                discovery: &mut discovery,
                events: &checked
            })
            .await,
        Err(NookError::CloudInventoryConflict)
    ));
    assert!(stub.calls().iter().all(|call| call.starts_with("GET")));
    assert!(matches!(
        store
            .publish_events(DrivePublication {
                approved: &Fixture::ids(&[SECOND])?,
                discovery: &mut discovery,
                events: &checked
            })
            .await,
        Err(NookError::Drive(_))
    ));
    assert!(stub.calls().last().is_some_and(|call| call.contains(MEDIA)));
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test callback"
    )
)]
async fn paginated_duplicates_check_every_copy_before_accepting_a_retry() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let store = fixture.store("vault");
    let event = EventFixture::new()?;
    let stub = FetchStub::install(vec![
        Fixture::inventory(
            vec![File::signed("a", &event)],
            InventoryEnd::Next {
                next_page_token: "second",
            },
        )?,
        Fixture::inventory(vec![File::signed("b", &event)], InventoryEnd::Complete {})?,
        FetchRoute::ok("GET", "files/a?alt=media", "junk"),
        FetchRoute::ok("GET", "files/b?alt=media", str::from_utf8(&event.bytes)?),
    ])?;
    store.put_checked(event.checked(&fixture.location)?).await?;
    let calls = stub.calls();
    assert_eq!(calls.len(), 4);
    assert!(
        calls
            .get(1)
            .is_some_and(|call| call.contains("pageToken=second"))
    );
    assert!(calls.iter().all(|call| call.starts_with("GET")));
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test callback"
    )
)]
async fn a_new_junk_duplicate_cannot_replace_a_valid_copy_in_a_later_page() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let store = fixture.store("vault");
    let event = EventFixture::new()?;
    let mut discovery = DriveDiscovery::default();
    let junk = File {
        sha256_checksum: Sha256Hex::from_bytes(b"junk").into_inner(),
        ..File::signed("b", &event)
    };
    let stub = FetchStub::install(vec![
        Fixture::start()?,
        Fixture::inventory(vec![File::signed("a", &event)], InventoryEnd::Complete {})?,
        Fixture::idle("initial")?,
        Fixture::page(
            "warm",
            vec![junk.change()],
            Continuation::NewStartPageToken("copied"),
        )?,
        FetchRoute::ok("GET", "files/a?alt=media", str::from_utf8(&event.bytes)?),
        FetchRoute::ok("GET", "files/b?alt=media", "junk"),
        Fixture::page(
            "copied",
            vec![Delta::remove("a")],
            Continuation::NewStartPageToken("removed"),
        )?,
    ])?;
    for _ in 0..2 {
        assert_eq!(
            store.discover_event_ids(&mut discovery).await?,
            BTreeSet::from([event.event_id.clone()])
        );
    }
    assert!(matches!(
        store.discover_event_ids(&mut discovery).await,
        Err(NookError::Drive(_))
    ));
    assert_eq!(stub.calls().len(), 7);
    Ok(())
}

#[wasm_bindgen_test]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        reason = "framework boundary: wasm-bindgen-test callback"
    )
)]
async fn a_changed_checksum_is_not_a_new_admission_for_the_same_event() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    let mut discovery = DriveDiscovery::default();
    let store = fixture.store("vault");
    let edited = File {
        sha256_checksum: Sha256Hex::from_bytes(b"tampered").into_inner(),
        ..File::event("a", FIRST)
    };
    let _stub = FetchStub::install(vec![
        Fixture::start()?,
        Fixture::list()?,
        Fixture::idle("initial")?,
        Fixture::page(
            "warm",
            vec![edited.change()],
            Continuation::NewStartPageToken("edited"),
        )?,
    ])?;
    assert_eq!(
        store.discover_event_ids(&mut discovery).await?,
        Fixture::ids(&[FIRST])?
    );
    assert!(matches!(
        store.discover_event_ids(&mut discovery).await,
        Err(NookError::Drive(_))
    ));
    Ok(())
}
