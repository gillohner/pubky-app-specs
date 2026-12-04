# The `maps` namespace

Status: Draft. Experimental, on the `exp/maps-typed-posts` branch only.

Posts that Pubky Maps writes about places. Each one is a [namespaced post](../namespaced-posts.md)
at `/pub/maps/v1/posts/{postId}/{editId}.json`. Its `content` is one of the documents below,
serialized as a JSON string of at most 2000 code points, counted as stored.

Every `maps` post is public (`/pub/` only) and has a `parent`: the place link the post is about.

## Place links

A place link is any reference the [post rules](../../SPEC.md#references) allow in `parent` or
`embed`. Two spellings carry a location that readers can use:

- A `geo:` URI as in [RFC 5870](https://www.rfc-editor.org/rfc/rfc5870), such as
  `geo:47.38,8.54;u=1000`. The coordinate reference system is WGS-84 (the default; `crs=wgs84`
  may be written), latitude is -90 to 90 and longitude -180 to 180. An uncertainty `;u=<metres>`
  is allowed and recommended.
- An OpenStreetMap element URL: `https://www.openstreetmap.org/{node|way|relation}/{id}`.

A `parent` or `embed` that starts with `geo:` must be a valid `geo:` URI as above. Any other
link, such as a pubky object or a link from another map app, only follows the post rules.

Readers must not assume a point is exact. They honour `u`, and treat a point without `u` as of
unknown precision.

## Kinds

| Kind | What it says |
| --- | --- |
| `paid` | The author paid with Bitcoin at this place. |
| `condition` | The current state of a public amenity, valid until a time. |
| `found` | The author found a species at this place. |
| `access` | Step-free access and toilet facts for a place. |
| `review` | A rating of a place, with optional text. |

Time members are integers, microseconds since the Unix epoch, as `created_at` elsewhere in the
specification. Strings are trimmed by writers and must not be blank when present; readers never
trim, so a length counts the string as stored. Optional members are omitted when they have no
value, and a `null` reads as absent. Every enum below is a closed set: an unknown value makes the
post invalid.

### `paid`

| Field | Type | No value | Rules |
| --- | --- | --- | --- |
| `method` | String | (required) | `lightning`, `onchain` or `both`. |
| `at` | Integer | omitted | When the payment happened. At most two hours after the post id's time and not before 2009-01-03. Readers use the post id's time when it is absent. |

```json
{ "method": "lightning", "at": 1796385600000000 }
```

### `condition`

| Field | Type | No value | Rules |
| --- | --- | --- | --- |
| `subject` | String | (required) | `water`, `toilet`, `trail`, `bench`, `shelter` or `other`. |
| `state` | String | (required) | `ok`, `closed`, `dirty`, `broken` or `dry`. |
| `note` | String | omitted | At most 280 code points. |
| `expires_at` | Integer | (required) | Later than the post id's time, at most 365 days after it. |

A reader shows an expired condition as past, never as current.

Writers set `expires_at` from the subject when the user does not choose: `water` 7 days,
`toilet` 3 days, `trail` 14 days, `bench` 30 days, `shelter` 14 days, `other` 7 days.

```json
{ "subject": "water", "state": "dry", "expires_at": 1796990400000000 }
```

### `found`

| Field | Type | No value | Rules |
| --- | --- | --- | --- |
| `taxon` | String | (required) | The scientific name, 1 to 100 code points. |
| `common` | String | omitted | A common name, at most 100 code points. |
| `count` | Integer | omitted | 1 to 10000. |

The place is the `parent`, as for every kind: a `geo:` URI or an OpenStreetMap element, such as
the relation of the forest. Any other place link is accepted as for the other kinds. `embed` may
also point at such a link.

`/pub/` is world-readable, so writers should not publish the exact spot. By default a writer
rounds a `geo:` point to about 1 km (two decimal places) and adds `;u=1000`, or uses an area
element instead of a point. `attachments` must not carry location metadata; writers strip it
before upload.

```json
{ "taxon": "Cantharellus cibarius", "common": "Chanterelle", "count": 12 }
```

with `"parent": "geo:47.38,8.54;u=1000"`.

### `access`

| Field | Type | No value | Rules |
| --- | --- | --- | --- |
| `entrance` | String | omitted | `step_free`, `steps` or `ramp`. |
| `toilet` | Boolean | omitted | Whether an accessible toilet is available. |
| `note` | String | omitted | At most 280 code points. |

At least one of `entrance`, `toilet` and `note` is present.

```json
{ "entrance": "ramp", "toilet": true }
```

### `review`

| Field | Type | No value | Rules |
| --- | --- | --- | --- |
| `rating` | Integer | (required) | 1 to 5. |
| `text` | String | omitted | At most 1000 code points. |

```json
{ "rating": 4, "text": "Good coffee, card and Lightning." }
```

## Example post

`/pub/maps/v1/posts/0034GTJ9NFM00/0034GTJ9NFM00.json`

```json
{
  "content": "{\"method\":\"lightning\"}",
  "kind": "paid",
  "parent": "https://www.openstreetmap.org/node/123456789",
  "embed": null,
  "attachments": []
}
```

The conformance vectors for every kind are in
[`vectors/namespaces/maps/`](../../vectors/namespaces/maps/).

## Decisions

- 2026-12-04 **`paid.at` is optional.** The post id already records when the post was made; `at`
  is only for a payment logged later.
- 2026-12-04 **`found` carries its place in `parent`, like every other kind (owner decision).** A
  `geo:` URI or an OpenStreetMap element replaces the S2 cell member, so a reader finds every
  kind's place the same way. Keeping a spot private moves from the format to the writer, which
  coarsens a point to about 1 km with `;u=1000` or names an area, because `/pub/` is
  world-readable. (Replaces: `found` used a level-13 S2 cell and an optional area parent.)
- 2026-12-04 **`access` needs at least one known member.** An empty document says nothing and
  would only add noise to counts; an unknown member alone says nothing a reader can show.
- 2026-12-04 **Every kind requires `parent`; an `embed` alone does not name the place.** Indexers
  group posts by place through the reply edge.
- 2026-12-04 **A `geo:` place link must be a valid RFC 5870 URI, in every kind.** Readers take the
  point and `u` from it, so a malformed one is a place no reader can show. Other links keep the
  plain reference rules, so links pasted from other map apps still work.
- 2026-12-04 **Only the WGS-84 reference system is accepted in a `geo:` link.** It is the RFC's
  default and the only one a map can place without a projection library.
- 2026-12-04 **The enums are closed: an unknown `method`, `subject`, `state` or `entrance` makes
  the post invalid.** They are the fact the post states, so a reader that cannot read the value
  has nothing to show.
- 2026-12-04 **Bounds relative to the post id apply when the id is known.** `validate` without
  an id (a draft before its id is minted) skips them; the builders and every read by path pass
  the id, so no stored post skips them.
- 2026-12-04 **Time bounds count from the post id, in an edit too.** A later fact, such as
  another payment or a new state, is a new post with its own id, not an edit; an edit corrects
  the fact the post already states.
- 2026-12-04 **A `lock` follows the post rules, and `content` stays the kind's document.** The
  document is the fact readers index and show, so a locked `maps` post cannot hide it behind a
  teaser.
