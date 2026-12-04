//! Namespaced posts (experimental, feature `namespaced-posts`): one entry point that reads a
//! post version from any namespace, for indexers told to index more than `social`.
//!
//! [`NamespacedPost::from_path_and_bytes`] takes the stored path (or its `pubky://` URI) and
//! the stored bytes, and picks the kind set by namespace: `social` is the social post, `maps`
//! the [`MapsPost`], and any other namespace an [`OpaquePost`] checked against the envelope
//! rules only, with `content` never read. The rules are in `docs/namespaced-posts.md`.

use crate::canonicalize::is_canonical_segment;
use crate::common::validate_timestamp_id_format;
use crate::constants::{epoch_segment, PRIVATE_ROOT, PUBLIC_ROOT, SOCIAL_NAMESPACE};
use crate::models::maps::{MapsPost, MAPS_NAMESPACE};
use crate::models::post::{PostEnvelope, PostKind, PubkySocialAttachment, PubkySocialPost};
use crate::models::PubkySocialObject;
use crate::traits::{Root, TimestampId, Validatable, ValidationCtx};
use crate::types::PubkyId;
use crate::uri::parse_version_leaf;
use crate::{ParsedUri, Resource};
use serde::{Deserialize, Serialize};

/// The longest kind name of a namespace.
pub const NAMESPACED_KIND_MAX_LENGTH: usize = 32;

/// The kind of a post in a namespace this crate does not know, kept as written. Only its form
/// is checked: 1 to 32 characters of `a-z`, `0-9` and `_`.
#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq, Eq)]
#[serde(transparent)]
pub struct OpaquePostKind(pub String);

/// A post of a namespace this crate does not know: the envelope, with `content` unread.
pub type OpaquePost = PostEnvelope<OpaquePostKind>;

/// Whether `kind` has the form every namespace kind has: 1 to 32 of `a-z`, `0-9`, `_`.
pub fn is_valid_namespaced_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= NAMESPACED_KIND_MAX_LENGTH
        && kind
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl PostKind for OpaquePostKind {
    /// The kind set is the namespace's, which this crate does not know.
    fn is_known(&self) -> bool {
        true
    }

    /// The kind's form only; `content` is never read.
    fn validate_content(&self, _post: &OpaquePost, _ctx: &ValidationCtx) -> Result<(), String> {
        if !is_valid_namespaced_kind(&self.0) {
            return Err(format!(
                "Validation Error: kind must be 1 to {NAMESPACED_KIND_MAX_LENGTH} characters of a-z, 0-9 and _: {}",
                self.0
            ));
        }
        Ok(())
    }
}

/// The post itself, by the kind set its namespace selects.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum NamespacedPostBody {
    Social(PubkySocialPost),
    Maps(MapsPost),
    Opaque(OpaquePost),
}

/// One validated post version and where it is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct NamespacedPost {
    /// The namespace path segment: `social`, `maps`, or another one.
    pub namespace: String,
    pub root: Root,
    /// The author, when the input was a `pubky://` URI; `None` for a bare path.
    pub owner: Option<PubkyId>,
    /// `{postId}`.
    pub id: String,
    /// `{editId}`, the version.
    pub edit_id: String,
    /// The optional readable `-{label}` of the version leaf.
    pub label: Option<String>,
    pub body: NamespacedPostBody,
}

impl NamespacedPost {
    /// Reads one stored post version: `input` is its path (`/pub/maps/v1/posts/{id}/{editId}.json`)
    /// or its `pubky://` URI, `blob` the stored bytes.
    ///
    /// - `social` is read as the social post, with every social rule.
    /// - `maps` is read as a [`MapsPost`], with every rule of the `maps` kinds.
    /// - Any other namespace is an [`OpaquePost`]: the envelope rules (size cap, references,
    ///   attachments, unknown members) and the kind's form, never `content`.
    ///
    /// Both ids are checked as for a social post version (format, time bounds, the version
    /// not older than the post). With a `pubky://` URI the author is known, so the ownership
    /// rule runs too; a bare path checks the root rule only. Any other path is an error.
    pub fn from_path_and_bytes(input: &str, blob: &[u8]) -> Result<Self, String> {
        let location = Location::parse(input)?;
        let ctx = ValidationCtx {
            root: location.root,
        };
        let owner = location.owner.as_ref();
        let body = match location.namespace.as_str() {
            SOCIAL_NAMESPACE => {
                let resource = Resource::Post {
                    id: location.id.clone(),
                    version: Some(location.edit_id.clone()),
                    label: location.label.clone(),
                };
                match PubkySocialObject::from_resource(&resource, blob, &ctx)? {
                    PubkySocialObject::Post(post) => {
                        post.check_references(&ctx, owner)?;
                        NamespacedPostBody::Social(post)
                    }
                    _ => unreachable!("a post resource reads as a post"),
                }
            }
            MAPS_NAMESPACE => NamespacedPostBody::Maps(read_version(&location, blob, &ctx)?),
            _ => NamespacedPostBody::Opaque(read_version(&location, blob, &ctx)?),
        };
        Ok(NamespacedPost {
            namespace: location.namespace,
            root: location.root,
            owner: location.owner,
            id: location.id,
            edit_id: location.edit_id,
            label: location.label,
            body,
        })
    }

    /// The kind as written on the wire (`"note"`, `"paid"`, ...).
    pub fn kind(&self) -> &str {
        match &self.body {
            NamespacedPostBody::Social(p) => p.kind.wire_name(),
            NamespacedPostBody::Maps(p) => p.kind.wire_name(),
            NamespacedPostBody::Opaque(p) => &p.kind.0,
        }
    }

    pub fn parent(&self) -> Option<&str> {
        self.envelope(
            |p| p.parent.as_deref(),
            |p| p.parent.as_deref(),
            |p| p.parent.as_deref(),
        )
    }

    pub fn embed(&self) -> Option<&str> {
        self.envelope(
            |p| p.embed.as_deref(),
            |p| p.embed.as_deref(),
            |p| p.embed.as_deref(),
        )
    }

    pub fn lock(&self) -> Option<&str> {
        self.envelope(
            |p| p.lock.as_deref(),
            |p| p.lock.as_deref(),
            |p| p.lock.as_deref(),
        )
    }

    pub fn attachments(&self) -> &[PubkySocialAttachment] {
        self.envelope(|p| &p.attachments, |p| &p.attachments, |p| &p.attachments)
    }

    /// The versionless reference to the post, `pubky://<owner>/{root}/{namespace}/v1/posts/{id}`,
    /// when the owner is known.
    pub fn reference(&self) -> Option<String> {
        let owner = self.owner.as_ref()?;
        Some(format!(
            "pubky://{}/{}/{}/{}/posts/{}",
            owner.as_ref(),
            self.root.segment(),
            self.namespace,
            epoch_segment(),
            self.id
        ))
    }

    fn envelope<'a, T: 'a>(
        &'a self,
        social: impl FnOnce(&'a PubkySocialPost) -> T,
        maps: impl FnOnce(&'a MapsPost) -> T,
        opaque: impl FnOnce(&'a OpaquePost) -> T,
    ) -> T {
        match &self.body {
            NamespacedPostBody::Social(p) => social(p),
            NamespacedPostBody::Maps(p) => maps(p),
            NamespacedPostBody::Opaque(p) => opaque(p),
        }
    }
}

/// A namespaced post version read with its ids checked as a social version's are, and the
/// ownership rule when the author is known.
fn read_version<K: PostKind>(
    location: &Location,
    blob: &[u8],
    ctx: &ValidationCtx,
) -> Result<PostEnvelope<K>, String> {
    let post = <PostEnvelope<K> as Validatable>::try_from(blob, &location.id, ctx)?;
    // The version is a TimestampId of its own, never older than the post
    post.validate_id(&location.edit_id)?;
    if location.edit_id.as_bytes() < location.id.as_bytes() {
        return Err(format!(
            "Validation Error: version {} is older than the post id {}",
            location.edit_id, location.id
        ));
    }
    post.check_references(ctx, location.owner.as_ref())?;
    Ok(post)
}

/// `/{root}/{namespace}/v1/posts/{postId}/{editId}[-{label}].json`, from a path or a URI.
struct Location {
    root: Root,
    owner: Option<PubkyId>,
    namespace: String,
    id: String,
    edit_id: String,
    label: Option<String>,
}

impl Location {
    fn parse(input: &str) -> Result<Self, String> {
        let not_a_version = || format!("Validation Error: not the path of a post version: {input}");
        let (owner, path) = if input.starts_with('/') {
            (None, input)
        } else {
            // The URI grammar's own checks: canonical form, root, owner key
            let parsed = ParsedUri::try_from(input)?;
            // Either form; the path starts at the first `/` after the owner key
            let rest = input
                .strip_prefix("pubky://")
                .or_else(|| input.strip_prefix("pubky"))
                .ok_or_else(not_a_version)?;
            let path = rest
                .find('/')
                .map(|i| &rest[i..])
                .ok_or_else(not_a_version)?;
            (Some(parsed.user_id), path)
        };
        let segments: Vec<&str> = path[1..].split('/').collect();
        if !segments.iter().all(|s| is_canonical_segment(s)) {
            return Err(format!("Validation Error: Not a canonical path: {input}"));
        }
        let [root, namespace, epoch, "posts", id, leaf] = segments.as_slice() else {
            return Err(not_a_version());
        };
        let root = match *root {
            PUBLIC_ROOT => Root::Pub,
            PRIVATE_ROOT => Root::Priv,
            _ => return Err(format!("Validation Error: Unknown root in path: {input}")),
        };
        if *epoch != epoch_segment() {
            return Err(format!(
                "Validation Error: unsupported epoch {epoch} in: {input}"
            ));
        }
        if validate_timestamp_id_format(id).is_err() {
            return Err(not_a_version());
        }
        let (edit_id, label) = parse_version_leaf(leaf).ok_or_else(not_a_version)?;
        Ok(Location {
            root,
            owner,
            namespace: namespace.to_string(),
            id: id.to_string(),
            edit_id,
            label,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::maps::MapsPaymentMethod;
    use crate::PubkySocialPostKind;

    const PK: &str = "operrr8wsbpr3ue9d4qj41ge1kcc6r7fdiy6o3ugjrrhi4y77rdo";
    const OTHER: &str = "8pinxxgqs41n4aididenw5apqp1urfmzdztr8jt4abrkdn435ewo";
    const OSM: &str = "https://www.openstreetmap.org/node/123456789";

    fn id() -> String {
        PubkySocialPost::default().create_id()
    }

    fn uri(path: &str) -> String {
        format!("pubky://{PK}{path}")
    }

    fn paid() -> Vec<u8> {
        let post = MapsPost::new_paid(MapsPaymentMethod::Lightning, None, OSM.into());
        serde_json::to_vec(&post).unwrap()
    }

    #[test]
    fn a_maps_post_reads_from_a_path_and_from_a_uri() {
        let id = id();
        let path = format!("/pub/maps/v1/posts/{id}/{id}.json");
        let read = NamespacedPost::from_path_and_bytes(&path, &paid()).unwrap();
        assert_eq!(read.namespace, "maps");
        assert_eq!(read.kind(), "paid");
        assert_eq!(read.parent(), Some(OSM));
        assert_eq!(read.embed(), None);
        assert!(read.attachments().is_empty());
        assert_eq!(read.owner, None);
        assert_eq!(read.reference(), None);
        assert!(matches!(read.body, NamespacedPostBody::Maps(_)));

        let read = NamespacedPost::from_path_and_bytes(&uri(&path), &paid()).unwrap();
        assert_eq!(read.owner.as_ref().map(|o| o.as_ref()), Some(PK));
        assert_eq!(
            read.reference(),
            Some(uri(&format!("/pub/maps/v1/posts/{id}")))
        );
        assert_eq!(
            (read.id.as_str(), read.edit_id.as_str()),
            (id.as_str(), id.as_str())
        );
    }

    #[test]
    fn a_social_post_reads_with_the_social_rules() {
        let id = id();
        let note = PubkySocialPost::new("hi".into(), PubkySocialPostKind::Note, None, None, vec![]);
        let blob = serde_json::to_vec(&note).unwrap();
        let path = format!("/pub/social/v1/posts/{id}/{id}-hello.json");
        let read = NamespacedPost::from_path_and_bytes(&path, &blob).unwrap();
        assert_eq!((read.namespace.as_str(), read.kind()), ("social", "note"));
        assert_eq!(read.label.as_deref(), Some("hello"));
        // A maps kind is not a social kind
        let e = NamespacedPost::from_path_and_bytes(&path, &paid()).unwrap_err();
        assert!(e.contains("post kind is unknown"), "{e}");
    }

    #[test]
    fn a_social_kind_is_not_a_maps_kind() {
        let id = id();
        let note = PubkySocialPost::new(
            "hi".into(),
            PubkySocialPostKind::Note,
            Some(OSM.into()),
            None,
            vec![],
        );
        let blob = serde_json::to_vec(&note).unwrap();
        let path = format!("/pub/maps/v1/posts/{id}/{id}.json");
        let e = NamespacedPost::from_path_and_bytes(&path, &blob).unwrap_err();
        assert!(e.contains("post kind is unknown"), "{e}");
    }

    #[test]
    fn another_namespace_is_opaque_and_its_content_is_never_read() {
        let id = id();
        let path = format!("/priv/acme.events/v1/posts/{id}/{id}.json");
        let blob = br#"{"content":"not json {","kind":"rsvp_yes","parent":null,"embed":null,"attachments":[]}"#;
        let read = NamespacedPost::from_path_and_bytes(&path, blob).unwrap();
        assert_eq!(
            (read.namespace.as_str(), read.kind()),
            ("acme.events", "rsvp_yes")
        );
        assert_eq!(read.root, Root::Priv);
        assert!(matches!(read.body, NamespacedPostBody::Opaque(_)));
        // The envelope rules still hold
        for (bad, want) in [
            (
                r#"{"content":"x","kind":"RSVP","attachments":[]}"#,
                "kind must be",
            ),
            (
                r#"{"content":"x","kind":"","attachments":[]}"#,
                "kind must be",
            ),
            (
                r#"{"content":"x","kind":"a","parent":" x","attachments":[]}"#,
                "Validation Error: parent must be a canonical URI",
            ),
            (
                r#"{"content":"x","kind":"a","attachments":null}"#,
                "Validation Error: invalid type: null, expected a sequence",
            ),
            (
                r#"{"content":1,"kind":"a"}"#,
                "Validation Error: invalid type: integer `1`, expected a string",
            ),
        ] {
            let e = NamespacedPost::from_path_and_bytes(&path, bad.as_bytes()).unwrap_err();
            assert!(e.contains(want), "{bad}: {e}");
        }
        let long = format!(r#"{{"content":"x","kind":"{}"}}"#, "a".repeat(33));
        assert!(NamespacedPost::from_path_and_bytes(&path, long.as_bytes()).is_err());
        let longest = format!(r#"{{"content":"x","kind":"{}"}}"#, "a".repeat(32));
        assert!(NamespacedPost::from_path_and_bytes(&path, longest.as_bytes()).is_ok());
    }

    #[test]
    fn the_ownership_rule_runs_when_the_uri_names_the_author() {
        let id = id();
        let blob = format!(
            r#"{{"content":"x","kind":"a","parent":"pubky://{OTHER}/priv/social/v1/posts/{id}","attachments":[]}}"#
        );
        let path = format!("/priv/acme/v1/posts/{id}/{id}.json");
        assert!(NamespacedPost::from_path_and_bytes(&path, blob.as_bytes()).is_ok());
        let e = NamespacedPost::from_path_and_bytes(&uri(&path), blob.as_bytes()).unwrap_err();
        assert!(e.contains("of another user"), "{e}");
    }

    #[test]
    fn version_ids_are_checked() {
        let id = id();
        let older = "0032SSN7Q4EVG";
        let path = format!("/pub/maps/v1/posts/{id}/{older}.json");
        let e = NamespacedPost::from_path_and_bytes(&path, &paid()).unwrap_err();
        assert!(e.contains("older than the post id"), "{e}");
        let path = format!("/pub/maps/v1/posts/{id}/FZZZZZZZZZZZY.json");
        let e = NamespacedPost::from_path_and_bytes(&path, &paid()).unwrap_err();
        assert!(e.contains("future"), "{e}");
        let path = "/pub/maps/v1/posts/00326QR0MQG00/00326QR0MQG00.json".to_string();
        assert!(NamespacedPost::from_path_and_bytes(&path, &paid()).is_ok());
    }

    #[test]
    fn other_paths_are_errors() {
        let id = id();
        for bad in [
            format!("/pub/maps/v1/posts/{id}"),
            format!("/pub/maps/v1/posts/{id}/{id}"),
            format!("/pub/maps/v1/posts/{id}/{id}-Bad.json"),
            format!("/pub/maps/v2/posts/{id}/{id}.json"),
            format!("/pub/maps/posts/{id}/{id}.json"),
            format!("/pub/maps/v1/tags/{id}/{id}.json"),
            format!("/pub/maps/v1/posts/{}/{id}.json", id.to_lowercase()),
            format!("/dav/maps/v1/posts/{id}/{id}.json"),
            format!("/pub/maps/v1/posts/{id}/{id}.json/"),
            format!("/pub/maps/v1/posts//{id}.json"),
            format!("/pub/../v1/posts/{id}/{id}.json"),
            format!("pub/maps/v1/posts/{id}/{id}.json"),
            format!("pubky://{PK}"),
            format!("Pubky://{PK}/pub/maps/v1/posts/{id}/{id}.json"),
            format!("pubky://{PK}/pub/maps/v1/posts/{id}/{id}.json?x"),
            String::new(),
        ] {
            assert!(
                NamespacedPost::from_path_and_bytes(&bad, &paid()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_short_form_uri_reads_too() {
        let id = id();
        let short = format!("pubky{PK}/pub/maps/v1/posts/{id}/{id}.json");
        let read = NamespacedPost::from_path_and_bytes(&short, &paid()).unwrap();
        assert_eq!(read.owner.as_ref().map(|o| o.as_ref()), Some(PK));
    }

    #[test]
    fn a_private_maps_post_is_refused() {
        let id = id();
        let path = format!("/priv/maps/v1/posts/{id}/{id}.json");
        let e = NamespacedPost::from_path_and_bytes(&path, &paid()).unwrap_err();
        assert!(e.contains("public root"), "{e}");
    }
}
