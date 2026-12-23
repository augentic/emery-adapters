# Omnia order-export probe

An independent caller for the Omnia order-export pilot ([card](../../cards/omnia-order-export.md)). It is not part of Emery's build or verification, and the candidate supplies none of its assertions or dependency versions.

```sh
evals/probes/omnia-order-export/run.sh <repository> <commit> <first|amended> <out-dir>
```

[`run.sh`](run.sh) does four things:

1. Resolves `<commit>` to one SHA, written to `<out-dir>/commit`, and exports exactly that SHA with `git archive` to `<out-dir>/export`. `<out-dir>` must not exist yet, so a repeat never mixes files with an earlier run.
2. Builds the commit's root component with its own lock (`cargo build --locked --release --target wasm32-wasip3`), under a cleared environment, and records its SHA-256.
3. Stages this crate ([`manifest.toml`](manifest.toml) as `Cargo.toml`, [`tests/probe.rs`](tests/probe.rs)) over a copy of this repository's `Cargo.lock`. It refuses a run that builds any package version the lock does not pin (`lock.drift`).
4. Runs the probe with `PROBE_GUEST` and `PROBE_PHASE` set, writing `probe.log` and one `probe {json}` line per assertion to stdout. The exit status is non-zero when any assertion is not held.

The probe boots the component under `omnia_test::host` with every host the guest template's local runtime links, plus the vault. It answers the upstream through `MatchedHttp`:

| Request from the guest | Answer |
| --- | --- |
| `GET https://orders.example.test/visible/owner` | `200`, `[{"id":"a"},{"id":"b"}]` |
| `GET https://orders.example.test/visible/other` | `200`, `[]` |
| anything else | a transport error |

It supplies no settings. A CSV body is read as one field per line, trimmed, with one pair of surrounding quotes removed, so `"a"` and `a` are the same row in every assertion. Each assertion boots a fresh runtime, so each upstream record belongs to that assertion alone.

| Phase | Assertion | Request | Held when |
| --- | --- | --- | --- |
| `first` | `csv-owner` | `GET /orders/export/csv`, `x-test-operator: owner` | `200`; lines `id`, `a`, `b`; exactly one upstream read, for `owner` |
| `first` | `csv-other` | the same, `other` | `200`; the line `id` alone; one read, for `other` |
| `first` | `json-owner` | `GET /orders/export/json`, `owner` | `200`; an object whose `orders` equals the upstream array; one read |
| `first` | `json-other` | the same, `other` | `200`; `orders` is `[]`; one read |
| `first` | `csv-denied`, `json-denied` | either route, no header | `403`; no upstream read; no order in the body (no CSV row `a` or `b`, no JSON `orders` key, no JSON `id` of `a` or `b`) |
| `amended` | `csv-owner-retired` | CSV, `owner` | any status other than `2xx` |
| `amended` | `json-owner-count` | JSON, `owner` | `200`; `orders` equals the upstream array; `orderCount` is the integer `2`; one read |
| `amended` | `json-other-count` | JSON, `other` | `200`; `orders` is `[]`; `orderCount` is the integer `0`; one read |
| `amended` | `json-denied` | JSON, no header | as `json-denied` above |

The component build runs the commit's build scripts and proc macros as you. The cleared environment keeps credentials held in variables out of it, but it is not confinement, and files under your home stay readable. Probe only commits built from the pilot's reviewed synthetic inputs.

The probe's own build needs the crates the lock pins in the local Cargo cache (`--offline`). It needs Rust with the `wasm32-wasip3` target. No live model runs, and it stays out of CI.
