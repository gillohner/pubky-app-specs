# The `maps` namespace

Status: Draft. Experimental, on the `exp/maps-typed-posts` branch only.

Posts that Pubky Maps writes about places. Each one is a [namespaced post](../namespaced-posts.md)
at `/pub/maps/v1/posts/{postId}/{editId}.json`. Its `content` is one of the documents below,
serialized as a JSON string of at most 2000 code points.

Unless a kind says otherwise, `parent` is the place link the post is about, and the post is
public (`/pub/` only).

## Kinds

| Kind | What it says |
| --- | --- |
| `paid` | The author paid with Bitcoin at this place. |
| `condition` | The current state of a public amenity, valid until a time. |
| `found` | The author found a species in an area. |
| `access` | Step-free access and toilet facts for a place. |
| `review` | A rating of a place, with optional text. |

Time members are integers, microseconds since the Unix epoch, as `created_at` elsewhere in the
specification. Strings are trimmed by writers and must not be blank when present. Optional
members are omitted when they have no value.

### `paid`

| Field | Type | No value | Rules |
| --- | --- | --- | --- |
| `method` | String | (required) | `lightning`, `onchain` or `both`. |
| `at` | Integer | omitted | When the payment happened. At most two hours after the post id's time and not before 2009-01-03. Readers use the post id's time when it is absent. |

`parent` is required.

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

`parent` is required. A reader shows an expired condition as past, never as current.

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
| `cell` | String | (required) | An S2 cell token of level 13 (about 1 km²): lowercase hex of the cell id with trailing zeros removed. |
| `count` | Integer | omitted | 1 to 10000. |

A `found` post never carries an exact point. `parent` is optional and, when set, names an area
(for example the OpenStreetMap relation of a forest), never a spot. `attachments` must not carry
location metadata; writers strip it before upload.

```json
{ "taxon": "Cantharellus cibarius", "common": "Chanterelle", "cell": "479009", "count": 12 }
```

### `access`

| Field | Type | No value | Rules |
| --- | --- | --- | --- |
| `entrance` | String | omitted | `step_free`, `steps` or `ramp`. |
| `toilet` | Boolean | omitted | Whether an accessible toilet is available. |
| `note` | String | omitted | At most 280 code points. |

At least one member is present. `parent` is required.

```json
{ "entrance": "ramp", "toilet": true }
```

### `review`

| Field | Type | No value | Rules |
| --- | --- | --- | --- |
| `rating` | Integer | (required) | 1 to 5. |
| `text` | String | omitted | At most 1000 code points. |

`parent` is required.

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

## Decisions

- 2026-12-04 **`paid.at` is optional.** The post id already records when the post was made; `at`
  is only for a payment logged later.
- 2026-12-04 **`found` uses a level-13 S2 cell and an optional area parent.** Exact foraging
  spots are sensitive and `/pub/` is world-readable, so the stored location is never finer than
  about 1 km².
- 2026-12-04 **`access` needs at least one member.** An empty document says nothing and would
  only add noise to counts.
