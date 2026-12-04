# Namespaced posts

Status: Draft. Experimental, on the `exp/maps-typed-posts` branch only.

A namespaced post is a normal post that an application stores in its own namespace, with kinds
the application defines. It lets an app publish small structured facts, such as "paid with
Bitcoin here" or "this water tap is dry", without changing the closed `social` kind set.

The first namespace is `maps`, used by Pubky Maps. Its kinds are in
[`namespaces/maps.md`](namespaces/maps.md).

## What a namespaced post is

A namespaced post is the [post](../SPEC.md#post) object with every rule of that section,
stored under another namespace:

| | Social post | Namespaced post |
| --- | --- | --- |
| Path | `/pub/social/v1/posts/{postId}/{editId}.json` | `/pub/{namespace}/v1/posts/{postId}/{editId}.json` |
| Reference | `pubky://<owner>/pub/social/v1/posts/{postId}` | `pubky://<owner>/pub/{namespace}/v1/posts/{postId}` |
| `kind` | one of the social kinds | one of the namespace's kinds |
| `content` | text, or an article or collection envelope | the kind's JSON document, as a string |
| `parent`, `embed`, `attachments`, `lock` | reference rules | the same reference rules |
| Ids, versions, labels, size cap | timestamp ids, version files | the same |

Only two things differ:

1. **`kind`** is a kind of the namespace. It is a lowercase name of 1 to 32 characters of
   `a-z`, `0-9` and `_`. The namespace is the path segment, not part of the kind string, so a
   `maps` post has `"kind": "paid"`, not `"kind": "maps.paid"`.
2. **`content`** is the kind's document: a JSON object serialized as a string, like an article
   envelope. Each kind defines its fields and a maximum length. Unknown members in the document
   are kept, as everywhere else in the specification.

A social reader classifies these paths as [foreign](../SPEC.md#uri-grammar) and skips them, so
existing clients and indexers are not affected.

## Validation

A reader that knows the namespace validates the post with that namespace's kind set:

- An unknown kind in a known namespace makes the post invalid, as an unknown social kind does.
- A namespace the reader does not know is opaque: the reader skips the post, or, when it needs
  the post anyway (an indexer that was told to index the namespace), it checks only the
  envelope rules and treats `content` as unread data.
- Social kinds are never valid under another namespace, and namespace kinds are never valid
  under `social`. The crate refuses to write any non-social kind under `social`.

## Library

The crate already has the generic post envelope, `PostEnvelope<K>`, with the builders
`create_version_under` and `edit_version_under` for any namespace other than `social`. This
branch adds, behind the cargo feature `namespaced-posts` (off by default, so a default build is
unchanged):

- the `maps` module: the kind enum `MapsPostKind`, the post type `MapsPost =
  PostEnvelope<MapsPostKind>`, one document type per kind, and their validation;
- a helper that reads a post path, picks the kind set by namespace, and returns either a
  validated post or the opaque envelope;
- conformance vectors for every kind under `vectors/namespaces/maps/`.

## Indexing

An indexer indexes a namespace only when its operator lists it. For a listed namespace it adds
the post with its namespace, kind, author and its `parent` and `embed` edges. It does not store
or index `content`: clients read the document from the homeserver at the post's address. Posts
of a namespace stay out of every default stream, timeline and count; reads that want them
filter by namespace and kind.

## Decisions

- 2026-12-04 **Base the branch on the `v1` branch of `pubky-social-specs`.** It carries the 1.x
  model and the generic post envelope that Pubky Maps builds on; `main` carries the 0.x crate.
- 2026-12-04 **Store posts at `/pub/maps/v1/posts/{postId}/{editId}.json`.** This is the layout
  the crate already builds for any namespace: the same versions, edits, labels and epoch as
  social posts, with no new path code. A flat `/pub/maps/posts/{id}.json` would need its own
  grammar and lose edits.
- 2026-12-04 **The namespace is the path segment, not a kind prefix.** The crate gives each
  namespace its own kind vocabulary, so `paid` under `maps` cannot clash with a social kind.
  Indexer filters take `namespace=maps&kind=paid`.
- 2026-12-04 **Gate the new code behind the `namespaced-posts` feature.** A default build is
  byte-identical to upstream, so dependents only opt in for the experiment.
- 2026-12-04 **Time members are integer microseconds since the Unix epoch.** This matches
  `created_at` and timestamp ids, so one clock unit is used across the model.
- 2026-12-04 **A grid cell is an S2 cell token string, not an integer.** A 64-bit S2 cell id
  exceeds the 2^53 integer limit every JSON object must respect.
- 2026-12-04 **Each `maps` document is at most 2000 code points.** The documents are small
  facts; the note content limit is enough and keeps indexers' reads cheap.
- 2026-12-04 **The `parent` is the place.** A `maps` post replies to the place's link (the same
  normalized place URI the app uses for comments and tags), so an indexer can group posts by
  place with the existing reply edge.
