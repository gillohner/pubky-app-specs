//! The `maps` namespace (experimental, feature `namespaced-posts`): posts Pubky Maps writes
//! about places, at `/pub/maps/v1/posts/{postId}/{editId}.json`.
//!
//! A `maps` post is the shared [`PostEnvelope`] with its own kind set, [`MapsPostKind`]. Its
//! `content` is the kind's JSON document as a string, `parent` is the place it is about, and
//! it lives under the public root only. The rules are in `docs/namespaces/maps.md`.

use crate::common::{
    check_extra, code_point_len, frozen_trim, json_error, timestamp, trimmed_or_none,
    validate_safe_json_int, MAX_FUTURE_MICROS,
};
use crate::models::post::{MintedVersion, PostEnvelope, PostKind, PubkySocialAttachment};
use crate::traits::{HasIdPath, Root, ValidationCtx};
use crate::types::PubkyId;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

pub mod place;

pub use place::{coarse_geo_uri, MapsOsmElement, MapsPlaceLink, COARSE_UNCERTAINTY_METRES};

/// The namespace path segment: `/pub/maps/v1/posts/...`.
pub const MAPS_NAMESPACE: &str = "maps";

/// The cap on a `maps` post's `content`, the serialized document, in code points.
pub const MAPS_CONTENT_MAX_LENGTH: usize = 2000;
/// The cap on `condition.note` and `access.note`, in code points.
pub const MAPS_NOTE_MAX_LENGTH: usize = 280;
/// The cap on `found.taxon` and `found.common`, in code points.
pub const MAPS_NAME_MAX_LENGTH: usize = 100;
/// The cap on `review.text`, in code points.
pub const MAPS_REVIEW_TEXT_MAX_LENGTH: usize = 1000;
/// The largest `found.count`.
pub const MAPS_FOUND_COUNT_MAX: i64 = 10_000;
/// How far after the post id's time a condition may expire: 365 days.
pub const MAPS_CONDITION_MAX_LIFETIME_MICROS: i64 = 365 * DAY_MICROS;
/// The earliest `paid.at`: 2009-01-03T00:00:00Z, the Bitcoin genesis block's day.
pub const MAPS_PAID_AT_MIN_MICROS: i64 = 1_230_940_800_000_000;

const DAY_MICROS: i64 = 24 * 60 * 60 * 1_000_000;

/// The kind vocabulary of the `maps` namespace. Serialized as the bare name (`"paid"`); a
/// name this version does not know reads into `Unknown` and fails validation.
#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq)]
#[serde(from = "String", into = "String")]
#[non_exhaustive]
pub enum MapsPostKind {
    #[default]
    Paid,
    Condition,
    Found,
    Access,
    Review,
    Unknown(String),
}

wire_names!(MapsPostKind {
    Paid => "paid",
    Condition => "condition",
    Found => "found",
    Access => "access",
    Review => "review",
});

impl fmt::Display for MapsPostKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.wire_name())
    }
}

impl FromStr for MapsPostKind {
    type Err = String;

    /// Known names only; never produces `Unknown`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match MapsPostKind::from(s.to_string()) {
            MapsPostKind::Unknown(_) => Err(format!("Validation Error: Invalid maps kind: {s}")),
            kind => Ok(kind),
        }
    }
}

/// A post of the `maps` namespace.
pub type MapsPost = PostEnvelope<MapsPostKind>;

/// `paid.method`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(from = "String", into = "String")]
#[non_exhaustive]
pub enum MapsPaymentMethod {
    Lightning,
    Onchain,
    Both,
    Unknown(String),
}

wire_names!(MapsPaymentMethod {
    Lightning => "lightning",
    Onchain => "onchain",
    Both => "both",
});

/// `condition.subject`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(from = "String", into = "String")]
#[non_exhaustive]
pub enum MapsConditionSubject {
    Water,
    Toilet,
    Trail,
    Bench,
    Shelter,
    Other,
    Unknown(String),
}

wire_names!(MapsConditionSubject {
    Water => "water",
    Toilet => "toilet",
    Trail => "trail",
    Bench => "bench",
    Shelter => "shelter",
    Other => "other",
});

impl MapsConditionSubject {
    /// How long a condition of this subject stays current when the user does not choose:
    /// water 7 days, toilet 3, trail 14, bench 30, shelter 14, other 7. `None` for `Unknown`.
    pub fn default_lifetime_micros(&self) -> Option<i64> {
        let days = match self {
            Self::Water | Self::Other => 7,
            Self::Toilet => 3,
            Self::Trail | Self::Shelter => 14,
            Self::Bench => 30,
            Self::Unknown(_) => return None,
        };
        Some(days * DAY_MICROS)
    }
}

/// `condition.state`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(from = "String", into = "String")]
#[non_exhaustive]
pub enum MapsConditionState {
    Ok,
    Closed,
    Dirty,
    Broken,
    Dry,
    Unknown(String),
}

wire_names!(MapsConditionState {
    Ok => "ok",
    Closed => "closed",
    Dirty => "dirty",
    Broken => "broken",
    Dry => "dry",
});

/// `access.entrance`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(from = "String", into = "String")]
#[non_exhaustive]
pub enum MapsEntrance {
    StepFree,
    Steps,
    Ramp,
    Unknown(String),
}

wire_names!(MapsEntrance {
    StepFree => "step_free",
    Steps => "steps",
    Ramp => "ramp",
});

/// The `paid` document: the author paid with Bitcoin at the place.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MapsPaidContent {
    pub method: MapsPaymentMethod,
    /// When the payment happened, in microseconds since the Unix epoch. Readers use the post
    /// id's time when it is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// Unknown members, preserved on rewrite.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// The `condition` document: the state of a public amenity until `expires_at`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MapsConditionContent {
    pub subject: MapsConditionSubject,
    pub state: MapsConditionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Microseconds since the Unix epoch. A reader shows an expired condition as past.
    pub expires_at: i64,
    /// Unknown members, preserved on rewrite.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// The `found` document: a species the author found. The location is the post's `parent`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MapsFoundContent {
    /// The scientific name.
    pub taxon: String,
    /// A common name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// Unknown members, preserved on rewrite.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// The `access` document: step-free access and toilet facts. At least one member is present.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MapsAccessContent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrance: Option<MapsEntrance>,
    /// Whether an accessible toilet is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toilet: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Unknown members, preserved on rewrite.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// The `review` document: a rating from 1 to 5 with optional text.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MapsReviewContent {
    pub rating: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Unknown members, preserved on rewrite.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// A parsed `maps` document, one variant per kind.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum MapsDocument {
    Paid(MapsPaidContent),
    Condition(MapsConditionContent),
    Found(MapsFoundContent),
    Access(MapsAccessContent),
    Review(MapsReviewContent),
}

impl MapsPost {
    /// "/pub/maps/v1/posts/{id}/{editId}[-{slug}].json". `maps` posts are public only.
    pub fn create_path_in(id: &str, edit_id: &str, slug: Option<&str>) -> String {
        Self::version_path(MAPS_NAMESPACE, Root::Pub, id, edit_id, slug)
    }

    /// Creation under `/pub/maps/`, see [`PostEnvelope::create_version_under`].
    pub fn create_version(
        &self,
        owner: &PubkyId,
        slug: Option<&str>,
    ) -> Result<MintedVersion, String> {
        self.create_version_under(MAPS_NAMESPACE, Root::Pub, owner, slug)
    }

    /// An edit under `/pub/maps/`, see [`PostEnvelope::edit_version_under`].
    pub fn edit_version(
        &self,
        id: &str,
        head: &str,
        owner: &PubkyId,
        slug: Option<&str>,
    ) -> Result<MintedVersion, String> {
        self.edit_version_under(MAPS_NAMESPACE, id, head, Root::Pub, owner, slug)
    }

    /// A `paid` post about `parent`, the place link.
    pub fn new_paid(method: MapsPaymentMethod, at: Option<i64>, parent: String) -> Self {
        let doc = MapsPaidContent {
            method,
            at,
            extra: Default::default(),
        };
        Self::with_document(MapsPostKind::Paid, &doc, parent)
    }

    /// A `condition` post about `parent`. Trims the note, a blank one becoming absent.
    /// `expires_at: None` sets it from the subject's default lifetime, counted from now.
    pub fn new_condition(
        subject: MapsConditionSubject,
        state: MapsConditionState,
        note: Option<String>,
        expires_at: Option<i64>,
        parent: String,
    ) -> Self {
        let expires_at = expires_at.unwrap_or_else(|| {
            // An unknown subject fails validation anyway; the week keeps the builder total
            timestamp() + subject.default_lifetime_micros().unwrap_or(7 * DAY_MICROS)
        });
        let doc = MapsConditionContent {
            subject,
            state,
            note: note.and_then(trimmed_or_none),
            expires_at,
            extra: Default::default(),
        };
        Self::with_document(MapsPostKind::Condition, &doc, parent)
    }

    /// A `found` post at `parent`, a `geo:` URI or an OpenStreetMap element link. Trims the
    /// names, a blank common name becoming absent. Writers coarsen a point first, see
    /// [`coarse_geo_uri`].
    pub fn new_found(
        taxon: String,
        common: Option<String>,
        count: Option<i64>,
        parent: String,
    ) -> Self {
        let doc = MapsFoundContent {
            taxon: frozen_trim(&taxon).to_string(),
            common: common.and_then(trimmed_or_none),
            count,
            extra: Default::default(),
        };
        Self::with_document(MapsPostKind::Found, &doc, parent)
    }

    /// An `access` post about `parent`. Trims the note, a blank one becoming absent.
    pub fn new_access(
        entrance: Option<MapsEntrance>,
        toilet: Option<bool>,
        note: Option<String>,
        parent: String,
    ) -> Self {
        let doc = MapsAccessContent {
            entrance,
            toilet,
            note: note.and_then(trimmed_or_none),
            extra: Default::default(),
        };
        Self::with_document(MapsPostKind::Access, &doc, parent)
    }

    /// A `review` post about `parent`. Trims the text, a blank one becoming absent.
    pub fn new_review(rating: i64, text: Option<String>, parent: String) -> Self {
        let doc = MapsReviewContent {
            rating,
            text: text.and_then(trimmed_or_none),
            extra: Default::default(),
        };
        Self::with_document(MapsPostKind::Review, &doc, parent)
    }

    fn with_document<D: Serialize>(kind: MapsPostKind, doc: &D, parent: String) -> Self {
        let content = serde_json::to_string(doc).expect("a maps document always serializes");
        Self::new(
            content,
            kind,
            Some(parent),
            None,
            Vec::<PubkySocialAttachment>::new(),
        )
    }

    /// The parsed document of a known kind. It parses the content only: call `validate` (or
    /// read through `Validatable::try_from`) for the rules.
    pub fn document(&self) -> Result<MapsDocument, String> {
        Ok(match &self.kind {
            MapsPostKind::Paid => MapsDocument::Paid(parse_document(self)?),
            MapsPostKind::Condition => MapsDocument::Condition(parse_document(self)?),
            MapsPostKind::Found => MapsDocument::Found(parse_document(self)?),
            MapsPostKind::Access => MapsDocument::Access(parse_document(self)?),
            MapsPostKind::Review => MapsDocument::Review(parse_document(self)?),
            MapsPostKind::Unknown(_) => {
                return Err("Validation Error: post kind is unknown".into());
            }
        })
    }
}

impl HasIdPath for MapsPost {
    const ROOT: Root = Root::Pub;
    const PATH_SEGMENT: &'static str = "posts/";

    fn create_path(id: &str) -> String {
        Self::create_path_in(id, id, None)
    }
}

fn parse_document<D: DeserializeOwned>(post: &MapsPost) -> Result<D, String> {
    serde_json::from_str(&post.content).map_err(|e| {
        format!(
            "Validation Error: {} content must be a JSON document of its kind: {}",
            post.kind,
            json_error(&e)
        )
    })
}

impl PostKind for MapsPostKind {
    fn is_known(&self) -> bool {
        MapsPostKind::is_known(self)
    }

    /// Without the post id's time; see [`PostKind::validate_content_at`].
    fn validate_content(&self, post: &MapsPost, ctx: &ValidationCtx) -> Result<(), String> {
        self.validate_content_at(post, None, ctx)
    }

    fn validate_content_at(
        &self,
        post: &MapsPost,
        id_micros: Option<i64>,
        ctx: &ValidationCtx,
    ) -> Result<(), String> {
        if ctx.root != Root::Pub {
            return Err("Validation Error: maps posts live under the public root".into());
        }
        if code_point_len(&post.content) > MAPS_CONTENT_MAX_LENGTH {
            return Err(format!(
                "Validation Error: content must be at most {MAPS_CONTENT_MAX_LENGTH} code points for kind {self}"
            ));
        }
        let Some(parent) = &post.parent else {
            return Err(format!(
                "Validation Error: parent is required for kind {self}: the place the post is about"
            ));
        };
        // The reference gate already passed; a geo: link must also carry a readable point
        check_place_link("parent", parent)?;
        if let Some(embed) = &post.embed {
            check_place_link("embed", embed)?;
        }
        match post.document()? {
            MapsDocument::Paid(doc) => validate_paid(&doc, id_micros),
            MapsDocument::Condition(doc) => validate_condition(&doc, id_micros),
            MapsDocument::Found(doc) => validate_found(&doc),
            MapsDocument::Access(doc) => validate_access(&doc),
            MapsDocument::Review(doc) => validate_review(&doc),
        }
    }
}

fn check_place_link(field: &str, link: &str) -> Result<(), String> {
    MapsPlaceLink::parse(link)
        .map(|_| ())
        .map_err(|e| format!("Validation Error: {field} {e}"))
}

fn validate_paid(doc: &MapsPaidContent, id_micros: Option<i64>) -> Result<(), String> {
    check_extra(&doc.extra, &["method", "at"])?;
    if !doc.method.is_known() {
        return Err(format!(
            "Validation Error: paid.method must be lightning, onchain or both: {}",
            doc.method.wire_name()
        ));
    }
    if let Some(at) = doc.at {
        validate_safe_json_int(at)?;
        if at < MAPS_PAID_AT_MIN_MICROS {
            return Err("Validation Error: paid.at must not be before 2009-01-03".into());
        }
        if let Some(id) = id_micros {
            if at > id.saturating_add(MAX_FUTURE_MICROS) {
                return Err(
                    "Validation Error: paid.at must be at most two hours after the post id's time"
                        .into(),
                );
            }
        }
    }
    Ok(())
}

fn validate_condition(doc: &MapsConditionContent, id_micros: Option<i64>) -> Result<(), String> {
    check_extra(&doc.extra, &["subject", "state", "note", "expires_at"])?;
    if !doc.subject.is_known() {
        return Err(format!(
            "Validation Error: condition.subject must be water, toilet, trail, bench, shelter or other: {}",
            doc.subject.wire_name()
        ));
    }
    if !doc.state.is_known() {
        return Err(format!(
            "Validation Error: condition.state must be ok, closed, dirty, broken or dry: {}",
            doc.state.wire_name()
        ));
    }
    check_text("condition.note", doc.note.as_deref(), MAPS_NOTE_MAX_LENGTH)?;
    validate_safe_json_int(doc.expires_at)?;
    if let Some(id) = id_micros {
        if doc.expires_at <= id {
            return Err(
                "Validation Error: condition.expires_at must be later than the post id's time"
                    .into(),
            );
        }
        if doc.expires_at > id.saturating_add(MAPS_CONDITION_MAX_LIFETIME_MICROS) {
            return Err(
                "Validation Error: condition.expires_at must be at most 365 days after the post id's time"
                    .into(),
            );
        }
    }
    Ok(())
}

fn validate_found(doc: &MapsFoundContent) -> Result<(), String> {
    check_extra(&doc.extra, &["taxon", "common", "count"])?;
    check_text("found.taxon", Some(&doc.taxon), MAPS_NAME_MAX_LENGTH)?;
    check_text("found.common", doc.common.as_deref(), MAPS_NAME_MAX_LENGTH)?;
    if let Some(count) = doc.count {
        if !(1..=MAPS_FOUND_COUNT_MAX).contains(&count) {
            return Err(format!(
                "Validation Error: found.count must be 1 to {MAPS_FOUND_COUNT_MAX}"
            ));
        }
    }
    Ok(())
}

fn validate_access(doc: &MapsAccessContent) -> Result<(), String> {
    check_extra(&doc.extra, &["entrance", "toilet", "note"])?;
    if doc.entrance.is_none() && doc.toilet.is_none() && doc.note.is_none() {
        return Err(
            "Validation Error: access must have at least one of entrance, toilet and note".into(),
        );
    }
    if let Some(entrance) = &doc.entrance {
        if !entrance.is_known() {
            return Err(format!(
                "Validation Error: access.entrance must be step_free, steps or ramp: {}",
                entrance.wire_name()
            ));
        }
    }
    check_text("access.note", doc.note.as_deref(), MAPS_NOTE_MAX_LENGTH)
}

fn validate_review(doc: &MapsReviewContent) -> Result<(), String> {
    check_extra(&doc.extra, &["rating", "text"])?;
    if !(1..=5).contains(&doc.rating) {
        return Err("Validation Error: review.rating must be 1 to 5".into());
    }
    check_text(
        "review.text",
        doc.text.as_deref(),
        MAPS_REVIEW_TEXT_MAX_LENGTH,
    )
}

/// Present text is not blank and at most `max` code points as stored: readers never trim, so
/// padding counts.
fn check_text(field: &str, text: Option<&str>, max: usize) -> Result<(), String> {
    let Some(text) = text else { return Ok(()) };
    if frozen_trim(text).is_empty() {
        return Err(format!("Validation Error: {field} must not be blank"));
    }
    if code_point_len(text) > max {
        return Err(format!(
            "Validation Error: {field} must be at most {max} code points"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
