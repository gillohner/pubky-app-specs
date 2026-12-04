use super::*;
use crate::traits::{TimestampId, Validatable, PUB_CTX};

const PK: &str = "operrr8wsbpr3ue9d4qj41ge1kcc6r7fdiy6o3ugjrrhi4y77rdo";
const OSM: &str = "https://www.openstreetmap.org/node/123456789";
const GEO: &str = "geo:47.38,8.54;u=1000";
/// 2025-10-09T08:53:20Z, a fixed post id time for the bounds.
const T: i64 = 1_760_000_000_000_000;
const HOUR: i64 = 60 * 60 * 1_000_000;

fn id_at(micros: i64) -> String {
    base32::encode(base32::Alphabet::Crockford, &micros.to_be_bytes())
}

fn owner() -> PubkyId {
    PubkyId::try_from(PK).unwrap()
}

fn at_t(post: &MapsPost) -> Result<(), String> {
    post.validate(Some(&id_at(T)), &PUB_CTX)
}

fn err_at_t(post: &MapsPost) -> String {
    at_t(post).expect_err("expected a validation error")
}

/// A post of `kind` with `content` as written, about the OSM node.
fn raw(kind: MapsPostKind, content: &str) -> MapsPost {
    MapsPost::new(content.to_string(), kind, Some(OSM.into()), None, vec![])
}

fn paid(at: Option<i64>) -> MapsPost {
    MapsPost::new_paid(MapsPaymentMethod::Lightning, at, OSM.into())
}

fn condition(expires_at: i64) -> MapsPost {
    MapsPost::new_condition(
        MapsConditionSubject::Water,
        MapsConditionState::Dry,
        None,
        Some(expires_at),
        OSM.into(),
    )
}

fn review(rating: i64, text: Option<&str>) -> MapsPost {
    MapsPost::new_review(rating, text.map(str::to_string), OSM.into())
}

// ---- kinds ----

#[test]
fn kinds_round_trip_and_unknown_names_read_then_fail() {
    for (kind, wire) in [
        (MapsPostKind::Paid, "paid"),
        (MapsPostKind::Condition, "condition"),
        (MapsPostKind::Found, "found"),
        (MapsPostKind::Access, "access"),
        (MapsPostKind::Review, "review"),
    ] {
        let json = format!("\"{wire}\"");
        assert_eq!(serde_json::to_string(&kind).unwrap(), json);
        assert_eq!(serde_json::from_str::<MapsPostKind>(&json).unwrap(), kind);
        assert_eq!(wire.parse::<MapsPostKind>().unwrap(), kind);
        assert_eq!(kind.to_string(), wire);
        assert!(kind.is_known());
    }
    // The namespace is the path segment, not a prefix; social kinds are not maps kinds
    for other in ["maps.paid", "Paid", "note", "rating", ""] {
        let kind: MapsPostKind = serde_json::from_str(&format!("\"{other}\"")).unwrap();
        assert_eq!(kind, MapsPostKind::Unknown(other.into()));
        assert!(other.parse::<MapsPostKind>().is_err());
        let post = raw(kind, r#"{"rating":4}"#);
        assert!(err_at_t(&post).contains("post kind is unknown"));
    }
}

// ---- builders and paths ----

#[test]
fn builders_write_the_documents_of_the_doc() {
    assert_eq!(paid(None).content, r#"{"method":"lightning"}"#);
    assert_eq!(
        paid(Some(1_796_385_600_000_000)).content,
        r#"{"method":"lightning","at":1796385600000000}"#
    );
    let c = MapsPost::new_condition(
        MapsConditionSubject::Water,
        MapsConditionState::Dry,
        Some("  \u{3000} ".into()),
        Some(1_796_990_400_000_000),
        OSM.into(),
    );
    assert_eq!(
        c.content,
        r#"{"subject":"water","state":"dry","expires_at":1796990400000000}"#
    );
    let f = MapsPost::new_found(
        "  Cantharellus cibarius ".into(),
        Some(" Chanterelle ".into()),
        Some(12),
        GEO.into(),
    );
    assert_eq!(
        f.content,
        r#"{"taxon":"Cantharellus cibarius","common":"Chanterelle","count":12}"#
    );
    assert_eq!(f.parent.as_deref(), Some(GEO));
    let a = MapsPost::new_access(Some(MapsEntrance::Ramp), Some(true), None, OSM.into());
    assert_eq!(a.content, r#"{"entrance":"ramp","toilet":true}"#);
    let r = review(4, Some(" Good coffee, card and Lightning. "));
    assert_eq!(
        r.content,
        r#"{"rating":4,"text":"Good coffee, card and Lightning."}"#
    );
    for post in [paid(None), c, f, a, r] {
        assert_eq!(post.embed, None);
        assert!(post.attachments.is_empty());
        assert!(
            post.validate(Some(&post.create_id()), &PUB_CTX).is_ok(),
            "{post:?}"
        );
    }
}

#[test]
fn a_condition_without_expiry_takes_the_subject_default() {
    for (subject, days) in [
        (MapsConditionSubject::Water, 7),
        (MapsConditionSubject::Toilet, 3),
        (MapsConditionSubject::Trail, 14),
        (MapsConditionSubject::Bench, 30),
        (MapsConditionSubject::Shelter, 14),
        (MapsConditionSubject::Other, 7),
    ] {
        assert_eq!(subject.default_lifetime_micros(), Some(days * DAY_MICROS));
        let before = timestamp();
        let post = MapsPost::new_condition(subject, MapsConditionState::Ok, None, None, OSM.into());
        let MapsDocument::Condition(doc) = post.document().unwrap() else {
            panic!("a condition")
        };
        assert!(doc.expires_at >= before + days * DAY_MICROS);
        assert!(doc.expires_at <= timestamp() + days * DAY_MICROS);
        let v = post.create_version(&owner(), None).unwrap();
        assert!(v.path.starts_with("/pub/maps/v1/posts/"));
    }
    assert_eq!(
        MapsConditionSubject::Unknown("x".into()).default_lifetime_micros(),
        None
    );
}

#[test]
fn versions_are_stored_under_pub_maps() {
    let post = paid(None);
    let v = post.create_version(&owner(), None).unwrap();
    assert_eq!(v.id, v.edit_id);
    assert_eq!(v.path, format!("/pub/maps/v1/posts/{}/{}.json", v.id, v.id));
    assert_eq!(v.path, MapsPost::create_path(&v.id));
    assert_eq!(
        MapsPost::create_path_in(&v.id, &v.id, Some("cafe")),
        format!("/pub/maps/v1/posts/{}/{}-cafe.json", v.id, v.id)
    );
    let edit = post
        .edit_version(&v.id, &v.edit_id, &owner(), Some("cafe"))
        .unwrap();
    assert_eq!(edit.id, v.id);
    assert!(edit.edit_id.as_bytes() > v.edit_id.as_bytes());
    assert!(edit.path.ends_with("-cafe.json"));
    // The builders validate
    let mut bad = paid(None);
    bad.parent = None;
    assert!(bad
        .create_version(&owner(), None)
        .unwrap_err()
        .contains("parent is required"));
    assert!(bad
        .edit_version(&v.id, &v.edit_id, &owner(), None)
        .unwrap_err()
        .contains("parent is required"));
}

#[test]
fn maps_posts_are_public_only() {
    let priv_ctx = ValidationCtx { root: Root::Priv };
    let e = paid(None).validate(Some(&id_at(T)), &priv_ctx).unwrap_err();
    assert_eq!(e, "Validation Error: maps posts live under the public root");
    let e = paid(None)
        .create_version_under(MAPS_NAMESPACE, Root::Priv, &owner(), None)
        .unwrap_err();
    assert!(e.contains("public root"), "{e}");
    // A public post never references a private object
    let mut post = paid(None);
    post.parent = Some(format!("pubky://{PK}/priv/social/v1/posts/0032SSN7Q4EVG"));
    assert!(err_at_t(&post).contains("must not reference a private object"));
}

// ---- envelope-level rules of every kind ----

#[test]
fn every_kind_needs_a_parent() {
    for (kind, content) in [
        (MapsPostKind::Paid, r#"{"method":"both"}"#),
        (
            MapsPostKind::Condition,
            r#"{"subject":"bench","state":"broken","expires_at":1760000000000001}"#,
        ),
        (MapsPostKind::Found, r#"{"taxon":"Morchella esculenta"}"#),
        (MapsPostKind::Access, r#"{"toilet":false}"#),
        (MapsPostKind::Review, r#"{"rating":1}"#),
    ] {
        let mut post = raw(kind.clone(), content);
        assert!(at_t(&post).is_ok(), "{kind}");
        // An embed alone does not name the place
        post.parent = None;
        post.embed = Some(GEO.into());
        let e = err_at_t(&post);
        assert_eq!(
            e,
            format!(
                "Validation Error: parent is required for kind {kind}: the place the post is about"
            )
        );
    }
}

#[test]
fn a_geo_place_link_must_be_well_formed() {
    let mut post = paid(None);
    for ok in [
        "geo:47.37,8.54",
        "geo:47.37,8.54;u=1000",
        "geo:-33.9,18.4,20;crs=wgs84;u=50",
        "https://www.openstreetmap.org/relation/51701",
        "https://maps.example/place/123",
        "pubky://operrr8wsbpr3ue9d4qj41ge1kcc6r7fdiy6o3ugjrrhi4y77rdo/pub/social/v1/posts/0032SSN7Q4EVG",
    ] {
        post.parent = Some(ok.into());
        assert!(at_t(&post).is_ok(), "{ok}");
    }
    for bad in ["geo:91,0", "geo:47.37", "geo:0,0?q=cafe", "geo:0,0;u=-5"] {
        post.parent = Some(bad.into());
        let e = err_at_t(&post);
        assert!(
            e.starts_with("Validation Error: parent must be a geo URI as in RFC 5870"),
            "{bad}: {e}"
        );
        post.parent = Some(OSM.into());
        post.embed = Some(bad.into());
        let e = err_at_t(&post);
        assert!(
            e.starts_with("Validation Error: embed must be a geo URI"),
            "{bad}: {e}"
        );
        post.embed = None;
    }
    // The reference gate runs first: an uppercase scheme is not canonical
    post.parent = Some("GEO:1,2".into());
    let e = err_at_t(&post);
    assert!(
        e.starts_with("Validation Error: parent must be") && e.contains("canonical"),
        "{e}"
    );
}

#[test]
fn content_is_capped_at_2000_code_points_as_stored() {
    // Padding inside an unknown member: the cap counts the whole stored string
    let doc = |pad: usize| format!(r#"{{"rating":3,"x":"{}"}}"#, "\u{1F600}".repeat(pad));
    let base = code_point_len(&doc(0));
    let at_cap = raw(MapsPostKind::Review, &doc(MAPS_CONTENT_MAX_LENGTH - base));
    assert_eq!(code_point_len(&at_cap.content), MAPS_CONTENT_MAX_LENGTH);
    assert!(at_t(&at_cap).is_ok());
    let over = raw(
        MapsPostKind::Review,
        &doc(MAPS_CONTENT_MAX_LENGTH - base + 1),
    );
    assert_eq!(
        err_at_t(&over),
        "Validation Error: content must be at most 2000 code points for kind review"
    );
}

#[test]
fn content_must_be_the_kind_document() {
    for (kind, content) in [
        (MapsPostKind::Paid, ""),
        (MapsPostKind::Paid, "lightning"),
        (MapsPostKind::Paid, r#"["lightning"]"#),
        (MapsPostKind::Paid, r#"{"method":1}"#),
        (MapsPostKind::Paid, r#"{"method":null}"#),
        (MapsPostKind::Paid, r#"{"at":1760000000000000}"#),
        (MapsPostKind::Paid, r#"{"method":"both","at":1.5}"#),
        (
            MapsPostKind::Paid,
            r#"{"method":"both","at":"1760000000000000"}"#,
        ),
        (
            MapsPostKind::Condition,
            r#"{"subject":"water","state":"dry"}"#,
        ),
        (MapsPostKind::Found, r#"{"common":"Chanterelle"}"#),
        (MapsPostKind::Access, r#"{"toilet":"yes"}"#),
        (MapsPostKind::Review, r#"{"rating":4.5}"#),
        (MapsPostKind::Review, r#"{"rating":4,"rating":5}"#),
        (MapsPostKind::Review, r#"{"text":"no rating"}"#),
    ] {
        let e = err_at_t(&raw(kind.clone(), content));
        assert!(
            e.starts_with(&format!(
                "Validation Error: {kind} content must be a JSON document of its kind: "
            )),
            "{content}: {e}"
        );
    }
}

#[test]
fn unknown_document_members_are_kept_and_checked_like_extra() {
    let post = raw(
        MapsPostKind::Review,
        r#"{"rating":5,"ext":{"badge":1},"later":"x"}"#,
    );
    assert!(at_t(&post).is_ok());
    let MapsDocument::Review(doc) = post.document().unwrap() else {
        panic!("a review")
    };
    assert_eq!(doc.extra.len(), 2);
    let out: serde_json::Value = serde_json::to_value(&doc).unwrap();
    assert_eq!(out["ext"]["badge"], 1);
    // A JSON-unsafe integer anywhere is refused
    let post = raw(
        MapsPostKind::Review,
        r#"{"rating":5,"ext":{"n":9007199254740992}}"#,
    );
    assert!(err_at_t(&post).contains("outside the JSON-safe range"));
    // An in-process extra must not shadow a member
    let mut doc = doc;
    doc.extra.insert("text".into(), "x".into());
    assert!(validate_review(&doc)
        .unwrap_err()
        .contains("shadow the field text"));
}

#[test]
fn null_optional_members_read_as_absent() {
    let post = raw(
        MapsPostKind::Condition,
        r#"{"subject":"toilet","state":"closed","note":null,"expires_at":1760000000000001}"#,
    );
    assert!(at_t(&post).is_ok());
    let post = raw(
        MapsPostKind::Access,
        r#"{"entrance":null,"toilet":null,"note":null}"#,
    );
    assert!(err_at_t(&post).contains("at least one of"));
}

// ---- paid ----

#[test]
fn paid_method_is_one_of_three() {
    for method in ["lightning", "onchain", "both"] {
        let post = raw(MapsPostKind::Paid, &format!(r#"{{"method":"{method}"}}"#));
        assert!(at_t(&post).is_ok(), "{method}");
    }
    for bad in ["cash", "Lightning", "", "ln"] {
        let post = raw(MapsPostKind::Paid, &format!(r#"{{"method":"{bad}"}}"#));
        assert_eq!(
            err_at_t(&post),
            format!("Validation Error: paid.method must be lightning, onchain or both: {bad}")
        );
    }
}

#[test]
fn paid_at_is_bounded_by_the_genesis_day_and_the_post_id() {
    assert!(at_t(&paid(None)).is_ok());
    assert!(at_t(&paid(Some(MAPS_PAID_AT_MIN_MICROS))).is_ok());
    assert!(at_t(&paid(Some(T - 365 * DAY_MICROS))).is_ok());
    assert!(at_t(&paid(Some(T + 2 * HOUR))).is_ok());
    assert_eq!(
        err_at_t(&paid(Some(MAPS_PAID_AT_MIN_MICROS - 1))),
        "Validation Error: paid.at must not be before 2009-01-03"
    );
    assert_eq!(
        err_at_t(&paid(Some(T + 2 * HOUR + 1))),
        "Validation Error: paid.at must be at most two hours after the post id's time"
    );
    // Without an id only the id-free bounds apply
    assert!(paid(Some(T + 30 * DAY_MICROS))
        .validate(None, &PUB_CTX)
        .is_ok());
    assert!(paid(Some(0)).validate(None, &PUB_CTX).is_err());
    let e = err_at_t(&raw(
        MapsPostKind::Paid,
        r#"{"method":"both","at":9007199254740992}"#,
    ));
    assert!(e.contains("JSON-safe"), "{e}");
}

// ---- condition ----

#[test]
fn condition_subject_and_state_are_closed_sets() {
    for subject in ["water", "toilet", "trail", "bench", "shelter", "other"] {
        for state in ["ok", "closed", "dirty", "broken", "dry"] {
            let post = raw(
                MapsPostKind::Condition,
                &format!(
                    r#"{{"subject":"{subject}","state":"{state}","expires_at":{}}}"#,
                    T + 1
                ),
            );
            assert!(at_t(&post).is_ok(), "{subject} {state}");
        }
    }
    let post = raw(
        MapsPostKind::Condition,
        &format!(
            r#"{{"subject":"fountain","state":"ok","expires_at":{}}}"#,
            T + 1
        ),
    );
    assert!(
        err_at_t(&post).starts_with("Validation Error: condition.subject must be water, toilet")
    );
    let post = raw(
        MapsPostKind::Condition,
        &format!(
            r#"{{"subject":"water","state":"wet","expires_at":{}}}"#,
            T + 1
        ),
    );
    assert_eq!(
        err_at_t(&post),
        "Validation Error: condition.state must be ok, closed, dirty, broken or dry: wet"
    );
}

#[test]
fn condition_expires_after_the_post_and_within_a_year() {
    assert!(at_t(&condition(T + 1)).is_ok());
    assert!(at_t(&condition(T + 365 * DAY_MICROS)).is_ok());
    for past in [T, T - 1, 0] {
        assert_eq!(
            err_at_t(&condition(past)),
            "Validation Error: condition.expires_at must be later than the post id's time"
        );
    }
    assert_eq!(
        err_at_t(&condition(T + 365 * DAY_MICROS + 1)),
        "Validation Error: condition.expires_at must be at most 365 days after the post id's time"
    );
    // An edit is bounded by the post id, not the edit
    let post = condition(timestamp() + DAY_MICROS);
    let v = post.create_version(&owner(), None).unwrap();
    assert!(post.edit_version(&v.id, &v.edit_id, &owner(), None).is_ok());
    let stale = condition(T + 1);
    assert!(stale.validate(None, &PUB_CTX).is_ok());
    assert!(stale
        .create_version(&owner(), None)
        .unwrap_err()
        .contains("later than"));
}

#[test]
fn condition_note_is_capped_and_not_blank() {
    let with_note = |note: &str| {
        let doc =
            serde_json::json!({"subject":"trail","state":"closed","note":note,"expires_at":T+1});
        raw(MapsPostKind::Condition, &doc.to_string())
    };
    assert!(at_t(&with_note(&"\u{1F600}".repeat(MAPS_NOTE_MAX_LENGTH))).is_ok());
    assert_eq!(
        err_at_t(&with_note(&"a".repeat(MAPS_NOTE_MAX_LENGTH + 1))),
        "Validation Error: condition.note must be at most 280 code points"
    );
    // Padding counts: readers never trim
    assert!(err_at_t(&with_note(&format!(
        " {}",
        "a".repeat(MAPS_NOTE_MAX_LENGTH)
    )))
    .contains("at most"));
    for blank in ["", " ", "\u{3000}\n"] {
        assert_eq!(
            err_at_t(&with_note(blank)),
            "Validation Error: condition.note must not be blank"
        );
    }
}

// ---- found ----

#[test]
fn found_names_and_count() {
    let found = |taxon: &str, common: Option<&str>, count: Option<i64>| {
        let mut doc = serde_json::json!({ "taxon": taxon });
        if let Some(c) = common {
            doc["common"] = c.into();
        }
        if let Some(n) = count {
            doc["count"] = n.into();
        }
        let mut post = raw(MapsPostKind::Found, &doc.to_string());
        post.parent = Some(GEO.into());
        post
    };
    assert!(at_t(&found(
        "Cantharellus cibarius",
        Some("Chanterelle"),
        Some(12)
    ))
    .is_ok());
    assert!(at_t(&found(
        &"\u{1F344}".repeat(MAPS_NAME_MAX_LENGTH),
        Some(&"b".repeat(100)),
        None
    ))
    .is_ok());
    assert_eq!(
        err_at_t(&found(&"a".repeat(MAPS_NAME_MAX_LENGTH + 1), None, None)),
        "Validation Error: found.taxon must be at most 100 code points"
    );
    assert_eq!(
        err_at_t(&found(" ", None, None)),
        "Validation Error: found.taxon must not be blank"
    );
    assert_eq!(
        err_at_t(&found("a", Some(""), None)),
        "Validation Error: found.common must not be blank"
    );
    assert_eq!(
        err_at_t(&found("a", Some(&"b".repeat(101)), None)),
        "Validation Error: found.common must be at most 100 code points"
    );
    for ok in [1, MAPS_FOUND_COUNT_MAX] {
        assert!(at_t(&found("a", None, Some(ok))).is_ok(), "{ok}");
    }
    for bad in [0, -1, MAPS_FOUND_COUNT_MAX + 1] {
        assert_eq!(
            err_at_t(&found("a", None, Some(bad))),
            "Validation Error: found.count must be 1 to 10000",
            "{bad}"
        );
    }
}

#[test]
fn found_takes_its_place_from_the_parent() {
    let mut post = MapsPost::new_found("Boletus edulis".into(), None, None, GEO.into());
    assert!(at_t(&post).is_ok());
    for place in [
        "https://www.openstreetmap.org/relation/2192411",
        "https://www.openstreetmap.org/way/4321",
        "geo:46.5,7.9",
        "https://maps.example/forest",
    ] {
        post.parent = Some(place.into());
        assert!(at_t(&post).is_ok(), "{place}");
    }
    // The old grid cell member is only an unknown member now
    let post = raw(
        MapsPostKind::Found,
        r#"{"taxon":"Boletus edulis","cell":"479009"}"#,
    );
    assert!(at_t(&post).is_ok());
}

// ---- access ----

#[test]
fn access_needs_one_member() {
    assert_eq!(
        err_at_t(&raw(MapsPostKind::Access, "{}")),
        "Validation Error: access must have at least one of entrance, toilet and note"
    );
    // An unknown member alone says nothing a reader knows
    assert!(err_at_t(&raw(MapsPostKind::Access, r#"{"lift":true}"#)).contains("at least one of"));
    for ok in [
        r#"{"entrance":"step_free"}"#,
        r#"{"entrance":"steps"}"#,
        r#"{"entrance":"ramp"}"#,
        r#"{"toilet":true}"#,
        r#"{"toilet":false}"#,
        r#"{"note":"Side door"}"#,
    ] {
        assert!(at_t(&raw(MapsPostKind::Access, ok)).is_ok(), "{ok}");
    }
    assert_eq!(
        err_at_t(&raw(MapsPostKind::Access, r#"{"entrance":"lift"}"#)),
        "Validation Error: access.entrance must be step_free, steps or ramp: lift"
    );
    let long = format!(r#"{{"note":"{}"}}"#, "a".repeat(MAPS_NOTE_MAX_LENGTH + 1));
    assert!(err_at_t(&raw(MapsPostKind::Access, &long)).contains("access.note must be at most 280"));
    assert!(err_at_t(&raw(MapsPostKind::Access, r#"{"note":"  "}"#))
        .contains("access.note must not be blank"));
    // The builder drops a blank note, so an otherwise empty access post fails
    let built = MapsPost::new_access(None, None, Some("  ".into()), OSM.into());
    assert_eq!(built.content, "{}");
    assert!(err_at_t(&built).contains("at least one of"));
}

// ---- review ----

#[test]
fn review_rating_and_text() {
    for ok in 1..=5 {
        assert!(at_t(&review(ok, None)).is_ok(), "{ok}");
    }
    for bad in [0, 6, -1, 100] {
        assert_eq!(
            err_at_t(&review(bad, None)),
            "Validation Error: review.rating must be 1 to 5"
        );
    }
    assert!(at_t(&review(
        5,
        Some(&"\u{2615}".repeat(MAPS_REVIEW_TEXT_MAX_LENGTH))
    ))
    .is_ok());
    assert_eq!(
        err_at_t(&review(
            5,
            Some(&"a".repeat(MAPS_REVIEW_TEXT_MAX_LENGTH + 1))
        )),
        "Validation Error: review.text must be at most 1000 code points"
    );
    assert_eq!(
        err_at_t(&raw(MapsPostKind::Review, r#"{"rating":5,"text":"\t"}"#)),
        "Validation Error: review.text must not be blank"
    );
}

// ---- reading ----

#[test]
fn stored_bytes_read_through_validatable() {
    let json = r#"{"content":"{\"method\":\"lightning\"}","kind":"paid","parent":"https://www.openstreetmap.org/node/123456789","embed":null,"attachments":[]}"#;
    let post =
        <MapsPost as Validatable>::try_from(json.as_bytes(), "0034GTJ9NFM00", &PUB_CTX).unwrap();
    assert_eq!(post.kind, MapsPostKind::Paid);
    assert_eq!(
        post.document().unwrap(),
        MapsDocument::Paid(MapsPaidContent {
            method: MapsPaymentMethod::Lightning,
            at: None,
            extra: Default::default(),
        })
    );
    // Social rules of the envelope still hold
    let bad = json.replace(
        r#""attachments":[]"#,
        r#""attachments":[{"uri":"ipfs://x"}]"#,
    );
    let e =
        <MapsPost as Validatable>::try_from(bad.as_bytes(), "0034GTJ9NFM00", &PUB_CTX).unwrap_err();
    assert!(e.contains("attachments[0].uri"), "{e}");
    assert!(
        MapsPost::new_paid(MapsPaymentMethod::Both, None, OSM.into())
            .document()
            .is_ok()
    );
    assert!(raw(MapsPostKind::Unknown("x".into()), "{}")
        .document()
        .is_err());
}
