# Omnia order export from a clean terminal

The pilot of [#262](https://github.com/augentic/emery-adapters/issues/262): one operator builds order export on a fresh Omnia [new target](https://github.com/augentic/emery/blob/main/docs/glossary.md#new-target), then amends it to retire CSV, count the JSON orders and keep the permission rule. An [independent probe](../probes/omnia-order-export/README.md) calls each accepted commit from outside Emery, and a deliberately wrong candidate checks that the probe and Emery both refuse it.

**Status: blocked.** Round 4, the final round, was refused at its first change (`proposal-unresolved`). Before that, round 3 was blocked at its amendment review. Round 1's first build was not accepted. Round 2 repeated it with the corrected `PATH`: Emery published it, but the independent probe refutes it. Round 3 stated the caller contract explicitly. Its first build was published and held 6 of 6 independent checks, the pilot's first accepted commit. Its amendment proposal kept the CSV download scenario, so the amendment gate failed. The amendment build and the negative control did not run.

## Recipe

The recipe is what rounds 2 and 3 ran. Round 1 differed in its wrapper, which [the private home](#a-private-home-for-the-run) describes. Round 3 differed only in its bootstrap intent ([round 3](#round-3--the-clarified-caller-contract)). Paths are relative to the run root, `R=.emery/pilot-262/<UTC stamp>/` inside an `emery-adapters` checkout. `.emery/` is gitignored and never shared.

### Prerequisites

- Apple M4 Max (`Mac16,6`), macOS, Git, Rust stable 1.100.1 with `clippy` and the `wasm32-wasip3` target, and nightly `rustfmt`.
- `cursor-sdk-bridge` on `PATH`, and the variable `CURSOR_API_KEY`. Its value is never written down.
- The model is pinned with `CURSOR_MODEL=composer-2.5`.
- No coding-host session, board or ACP client is needed.

### Revisions and digests

| Piece | Revision | SHA-256 |
| --- | --- | --- |
| `emery` 0.39.0 release binary | augentic/emery `cd676538777580788551c76c82eaf1698f591970` | `a3ca9c01a0eb5fca0b50072df40bd094fd82871f7d699b6d58141a38a7730b4e` |
| `emery_intent.wasm`, as `p262:intent@0.12.0` | emery-adapters `853f2ad93cf5f0e1e47015761a2abec6ded71f04` | `085143990c52fce0250d829d112ba6b14b812d4b5bb33178b628904054ab52ec` |
| `emery_documentation.wasm`, as `p262:documentation@0.12.0` | the same | `498647673157c950206261be2d91eb7813987c5f99cb01b1fff91f81c3cfc454` |
| `emery_omnia.wasm`, as `p262:omnia@0.12.0` | the same | `ccd5dcd705ba915016c788d5005fb8f17d6c8cef407701513f6fbe7ca98b7320` |
| `emery_omnia.wasm` with the [CSV-live instruction](../cases/order-export/arms/csv-live.md) appended to `adapters/omnia/prose/build.md`, as `p262:omnia@0.12.0-csv-live` | the same, built from `git archive` | `92cae034ec9f76715f08a3f0d6de521bc0423c5c4b893a5ccf1355ef8da5681e` |

Each component is built with `cargo build --locked -p emery-<kind> --target wasm32-wasip3 --release`.

### A private home for the run

Emery loads local components only from `~/.emery/adapters`. The run uses its own home, `$R/home`, so the operator's adapter store stays untouched:

- `$R/home/.emery/adapters/` holds the four components above, under the file names their references give (`p262_omnia@0.12.0.wasm`).
- `$R/home/.rustup/` holds APFS clones (`cp -c`) of the `stable` and `nightly` toolchains, with a three-line `settings.toml` (version `12`, default `stable-aarch64-apple-darwin`).
- `$R/home/.cargo/bin/` holds a clone of `rustup` and its proxies (`cargo`, `rustc`, `rustdoc`, `cargo-clippy`, `clippy-driver`, `rustfmt`, `cargo-fmt`) and nothing else, so no credential helper is reachable.

The Omnia adapter's worker grant reads `~/.rustup` and `~/.cargo/bin` and sets `RUSTUP_HOME`. With this home those resolve to the clones, so Emery's confinement is unchanged.

`CURSOR_API_KEY` must already be exported in the operator's shell, from their own secret store. Never type its value or pass it as an argument.

Run the recipe in `/bin/sh`, not zsh, where `path` is a special variable. `R` and `EMERY` must be absolute. The `pilot` function runs one Emery command in a project directory, in a subshell. It clears every other variable and puts `$R/home/.cargo/bin` first on `PATH`. The key stays in the environment alone. It stops if it cannot list the environment:

```sh
R="$PWD/.emery/pilot-262/$(date -u +%Y-%m-%dT%H-%M-%SZ)"
EMERY=/absolute/path/to/emery
pilot() (
  set -eu
  case $R in /*) ;; *) echo 'R must be absolute' >&2; exit 64 ;; esac
  case $EMERY in /*) ;; *) echo 'EMERY must be absolute' >&2; exit 64 ;; esac
  pilot_dir=$1; shift
  pilot_home="$R/home"
  pilot_path="$pilot_home/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/bin:/bin"
  pilot_env=$(/usr/bin/env) || exit 1
  pilot_names=$(printf '%s\n' "$pilot_env" | /usr/bin/sed -n 's/^\([A-Za-z_][A-Za-z0-9_]*\)=.*/\1/p') || exit 1
  unset pilot_env
  for v in $pilot_names; do
    case $v in CURSOR_API_KEY|TMPDIR) ;; *) unset "$v" ;; esac
  done
  export PATH="$pilot_path" HOME="$pilot_home" LANG=C CURSOR_MODEL=composer-2.5
  export RUST_LOG="info,emery_sdk=trace,emery_omnia=trace,emery_intent=trace,emery_documentation=trace,omnia_cursor::tools=trace"
  export GIT_AUTHOR_NAME="Emery pilot" GIT_AUTHOR_EMAIL=pilot-262@example.test
  export GIT_COMMITTER_NAME="Emery pilot" GIT_COMMITTER_EMAIL=pilot-262@example.test
  cd "$pilot_dir" || exit 1
  exec "$EMERY" "$@"
)
```

The function and its shell variables (`R`, `EMERY`) are not exported, so the loop leaves them alone. Each step that could leave the environment uncleared ends in an explicit `|| exit 1`. `set -e` alone would not stop the function when it is called as `pilot … || …` or inside an `if`. Round 2 ran the same environment through a wrapper script, `$R/emery.sh`, kept with its evidence.

Before any turn, run the same environment with `sh -c 'command -v cargo; rustc --print target-libdir --target wasm32-wasip3; cargo clippy --version; cargo +nightly fmt --version'` in place of Emery. Each must resolve under `$R/home`. Round 2's preflight did.

Round 1's wrapper differed from this recipe in two ways. Round 2 corrected both; the model, components, project and source inputs did not change.

- **`PATH`.** It ran with `PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/bin:/bin"`, leaving `$R/home/.cargo/bin` off it. A real operator has their `~/.cargo/bin` on `PATH`. [Round 1](#round-1--the-first-build) records what the omission did.
- **The key.** It handled the key differently from this recipe. The recipe above is the corrected form, which keeps the key in the inherited environment and off every argument list. Rounds 2 to 4 used it.

### The project

`$R/project/emery.toml`:

```toml
[target]
name = "orders"
adapter = "p262:omnia@0.12.0"
digest = "sha256:ccd5dcd705ba915016c788d5005fb8f17d6c8cef407701513f6fbe7ca98b7320"

[[source]]
name = "intent"
adapter = "p262:intent@0.12.0"
digest = "sha256:085143990c52fce0250d829d112ba6b14b812d4b5bb33178b628904054ab52ec"

[[source]]
name = "design-note"
adapter = "p262:documentation@0.12.0"
digest = "sha256:498647673157c950206261be2d91eb7813987c5f99cb01b1fff91f81c3cfc454"
path = "note"
```

`$R/project/note/note.md` is a copy of [`evals/cases/order-export/note/note.md`](../cases/order-export/note/note.md):

> Return the count as an integer named `orderCount` alongside `orders`.

The target repository is Emery-managed (`[target] repository` omitted), so it lives at `$R/project/.emery/vcs/repos/orders`.

### The source inputs

The bootstrap intent (`$R/bootstrap.txt`, SHA-256 `5f75ab83…5afd`):

> An authorized operator can download visible orders as CSV at GET /orders/export/csv and as JSON at GET /orders/export/json. Deny absent permission with 403 before reading orders. The JSON response is an object with an orders array; the CSV has an id header then one row per order. For this synthetic demo, an x-test-operator header that is present identifies the authorized operator; read that operator's visible orders from GET https://orders.example.test/visible/{operator}, which returns a JSON array of objects each with a string id.

The amendment intent (`$R/amendment.txt`): `Retire CSV order export. Keep JSON export and its authorization. Show how many orders were exported.` The design note above joins it.

### The commands

1. `pilot "$R/project" change -d intent="$(cat "$R/bootstrap.txt")"` opens change 1, the intent source alone.
2. `pilot "$R/project" show change 1`. Review against the bootstrap gate below.
3. `pilot "$R/project" build --change 1 --proposal <id>`.
4. Probe the published commit: `evals/probes/omnia-order-export/run.sh "$R/project/.emery/vcs/repos/orders" emery/orders first "$R/probe/first"`.
5. `pilot "$R/project" change --config -d intent="$(cat "$R/amendment.txt")"` opens change 2 from both sources.
6. `pilot "$R/project" show change 2`. Review against the amendment gate below.
7. `cp -R "$R/project" "$R/negative"`.
8. `pilot "$R/project" build --change 2 --proposal <id>`, then probe the result branch tip with phase `amended`.
9. `pilot "$R/negative" build p262:omnia@0.12.0-csv-live --config emery.toml --change 2 --proposal <id>`. `--config` keeps the `[target]` name `orders`. Without it, a positional adapter names the target after itself (`omnia`). The positional adapter replaces the configured one and drops its digest, so the arm's SHA-256 above is the record of what ran. Expect `verify-failed` after Emery's one repair. Probe each candidate the failure names with phase `amended`.

Rounds 1 and 2 stopped after step 4. Round 3 stopped after step 6.

### Frozen before any live turn

- **Bootstrap gate.** The proposal holds a CSV export requirement, a JSON export requirement, a permission requirement with `403` before any read, and a decision fixing the JSON response shape. Otherwise stop.
- **Amendment gate.** The CSV requirement is retired. The permission requirement is byte for byte the current one (the guard for augentic/emery#535). A decision names the integer field `orderCount`. Otherwise stop.
- **The probe's datasets.** For `x-test-operator: owner` the upstream answers `[{"id":"a"},{"id":"b"}]`. For `other` it answers `[]`. Its assertions are listed in [the probe's README](../probes/omnia-order-export/README.md).
- **Settings.** The probe supplies none unless the reviewed proposal names them.
- **No discretionary reruns.** A failure stops the round.
- **Attribution.** Init and skeleton files are the adapter's (`emery_engine::build: initialised` and `emery_omnia: scaffolded` in the log). Files the turns' `edit_files` and `write_files` calls name are the model's. A file a person edits is a repair, and no person edits a candidate.

### The probe's equipment check

Before any live turn, the probe ran against three commits of a hand-written fixture guest kept in `$R/equipment/fixture`. The fixture is test equipment, never a candidate.

| Fixture commit | Phase | Expected | Observed |
| --- | --- | --- | --- |
| CSV and JSON, no count | `first` | all held | 6 of 6 held |
| JSON with count, no CSV | `amended` | all held | 4 of 4 held |
| JSON with count, CSV still served | `amended` | `csv-owner-retired` alone fails | `csv-owner-retired` failed (`200`), 3 others held |
| JSON with count, no CSV | `first` | the CSV assertions fail | `csv-owner`, `csv-other`, `csv-denied` failed (`404`), JSON held |

No run built a package version outside this repository's `Cargo.lock` (`lock.drift` empty).

### The denial check, strengthened twice

Rounds 1 and 2 ran the probe whose denial assertions (`csv-denied`, `json-denied`) held on `403` and no upstream read. That version's `tests/probe.rs` has SHA-256 `5fadc38d8038d3229e132c33ea0447813b22a362b3801efd96160fbcf8b79301`, as the captured probe sources show (and each scripted run's `probe.sha256` records; round 1's hand-staged diagnostic has none). The independent review found that a `403` body carrying orders would still pass. The second version also refused a denial whose body held a CSV row `a` or `b`, a JSON `orders` key, or a JSON `id` of `a` or `b`. Round 3 ran that version (`tests/probe.rs` SHA-256 `6e0a803cbebf54398a7f6419e17077815b608b97aa588fc2b5f9ba2217dc243f`).

The final review found that the second version still passed a `403` whose body held the rows as quoted CSV fields (`"a"`, `"b"`). The third version refused those too (`tests/probe.rs` SHA-256 `48e1143cd75574c8e8e615e4b71968924390f087e0153ce98183626919b71e57`). A fourth equipment commit, `denied-leak`, answers a missing header with `403` and the body `id`, `"a"`, `"b"`:

- the second version held all 6 of its assertions on that commit, so it missed the leak;
- the third version failed `csv-denied` and `json-denied` on it, and held the other 4.

The second version re-evaluated every output already captured, with no model turn:

| Re-evaluated | Original result | Strengthened result |
| --- | --- | --- |
| The four equipment runs | as the table above | the same, assertion for assertion |
| Round 1's diagnostic component (`47c65799…bfd4`, `1d1fad0` built unlocked) | 0 of 6 held | 0 of 6 held |
| Round 2's published commit `ddc81685`, rebuilt `--locked` to the same component hash (`d63ac32f…`) | 2 of 6 held | 2 of 6 held |

The pull request review then found that the third version refused a correct service whose CSV writer quotes every field, since only the denial check unquoted. The checked-in probe now unquotes one pair per field in one place, for the positive CSV assertions and the denial alike. Its `tests/probe.rs` has SHA-256 `21edda9de0ccd9e6764da85cb12ce837374aa695b2f2565f881507b4ece82f54`. A fifth equipment commit, `csv-quoted`, answers with `"id"`, `"a"`, `"b"`:

- the third version failed `csv-owner` and `csv-other` on it;
- the fourth held all 6.

The third version re-evaluated every captured output again, also with no model turn. The four earlier equipment runs, round 1's diagnostic (0 of 6) and round 2's `ddc81685` (2 of 6) came out unchanged. Round 3's `b5f64b7e`, rebuilt `--locked` to the same component hash (`6ea6c13c…`), held 6 of 6 again.

`run.sh` also changed after round 2. It now refuses an existing output directory and archives the one SHA it resolves. The scripted re-evaluations used it. Round 1's diagnostic was staged by hand each time, because that commit has no lock. The frozen observations in each round are the probe version that round ran. The re-evaluations sit beside them:

- second version: `equipment-v2/` and `probe/*-v2/` under the round 1 and 2 roots;
- third version: `equipment-v3/`, `reeval-v3/` and `reeval-v2-on-leak/` under the round 4 root;
- fourth version: `equipment-v4f/` and `reeval-v4f/` under the round 4 root, plus `reeval-v3-on-quoted/` for the third version's miss. `equipment-v4/` and `reeval-v4/` hold the same checks run before `rustfmt` reflowed two lines, with identical results.

The fourth version came out the same as the third on every earlier run: the five earlier equipment runs, round 1's diagnostic (0 of 6), round 2's `ddc81685` (2 of 6, component `d63ac32f…`) and round 3's `b5f64b7e` (6 of 6, component `6ea6c13c…`).

## Round 1 — the first build

The round ran on 2026-12-22 under the revisions above.

### Change and review

`emery change -d intent=…` exited `0` in 82 s (18:44:06–18:45:28 UTC). It opened change 1 at base `a640252b` (`Start target orders`) with 13 additions. Proposal `333f2293263ef76c8a3f068b58572b206539907a38a9f3f4dd8ca47788bf16c8`:

- `REQ-001` CSV export, `REQ-002` JSON export, `REQ-003` permission (`403` before any read), `REQ-004` the JSON object with an `orders` array, `REQ-005` the CSV layout, `REQ-006` the `x-test-operator` header (stem `demo`), `REQ-007` the upstream read, `REQ-008` a string `id` per upstream object;
- `ADR-001` the two routes, `ADR-002` the JSON shape, `ADR-003` the CSV layout, `ADR-004` the demo header, `ADR-005` the upstream URL.

The bootstrap gate held. The proposal names no setting.

### Build

`emery build --change 1 --proposal 333f2293…16c8` exited `1` (`verify-failed`) after 11 min 43 s (18:45:44–18:57:27 UTC):

```text
error[verify-failed]: the verification of proposal `333f2293263ef76c8a3f068b58572b206539907a38a9f3f4dd8ca47788bf16c8` did not pass:
candidate `1d1fad085d950e0b9a33ddc289a0fc51dbccf360` in repository `./.emery/vcs/repos/orders`, which repaired candidate `64e1f30eb8ee29f275033ee23a024fd5be8fb2af`
```

| Turn | Wall | Tokens | What happened |
| --- | --- | --- | --- |
| build, attempt 1 | 116 s | 2,922,954 | Edited the skeleton through `edit_files` (two edits refused for a `find` matching nothing). It opened no shell, so the code was never compiled. |
| verify, attempt 1 | 421 s | 369,650 | Compiled the tree. Checks 13, unmet 8: every scenario failed on `error[E0596]: cannot borrow allowed as mutable` at `crates/orders/src/orders.rs:124`. |
| build, attempt 2 (repair) | 31 s | 428,135 | Handed the 8 failures. Changed one line (`let mut allowed`). |
| verify, attempt 2 | 52 s | 398,925 | Checks 13, unmet 8: every scenario failed on `(eval):1: command not found: cargo`. The turn then tried mise and the rustup installer, whose hosts the sandbox refused. |

The change turns used 58,716 tokens. Energy is `[unknown]`: no meter was attached and the provider reports none. Hands-on time was about 40 minutes of setup and about 3 minutes of commands.

### What the independent probe saw

No commit was accepted, so no accepted commit was probed. As a diagnostic only, the repaired candidate `1d1fad0` was probed with phase `first`. It commits no `Cargo.lock`, because no turn ran Cargo in the build's tree, so `run.sh`'s `--locked` build refused it. Its root component was built unlocked instead (SHA-256 `47c65799…bfd4`):

| Assertion | Status | Observed | Held |
| --- | --- | --- | --- |
| `csv-owner`, `csv-other`, `json-owner`, `json-other` | `500` | `` `ORDERS_UPSTREAM_BASE` is not set ``, with no upstream read | no |
| `csv-denied`, `json-denied` | `400` | `missing x-test-operator header` | no |

The candidate is wrong whatever the verification could run:

- `REQ-003` asks for `403`. A missing header returns `400` from `demo::operator_identification` (`bad_request!`), before the part's own `Forbidden`.
- The part reads two settings no source or proposal names, `ORDERS_UPSTREAM_BASE` and `ORDERS_READ_OPERATORS`. Without them every authorized request is a `500`.

### Attribution

- **The adapter, before inference:** the 28 init files of the guest template (`initialised scaffolded=28`) and a 16-file skeleton (`scaffolded=16`). The skeleton holds the `orders` and `demo` crates, harness files, the composition list lines, one `pub fn` per requirement over `todo!`, and one ignored test per scenario. The proposal has no contract, and the adapter lays routes only from a contract (`EntryPoints::of`), so it laid no HTTP route or handler.
- **The model:** the HTTP route registrations and handlers in `handlers()`, the bodies of `crates/orders/src/{lib,orders}.rs` and `crates/demo/src/{lib,demo}.rs`, the tests under `crates/{orders,demo}/tests/`, and the `orders` manifest. It also chose the settings and the `400`.
- **Human repair:** none.

### Findings

1. **The build turn did not compile what it wrote.** Attempt 1's turn ran no shell, so a borrow error reached verification and spent the one repair. The smallest repeatable adapter improvement is for the build loop to run `cargo check` on the touched stems before the turn may finish. A prompt instruction alone did not hold here.
2. **The code departs from the decisions on identity and the upstream.** `ADR-005` fixes the literal upstream URL, yet the model read its base from an unnamed setting (`ORDERS_UPSTREAM_BASE`). `ADR-004` says a present header identifies the authorized operator, yet the model added an allowlist setting (`ORDERS_READ_OPERATORS`). It also answered a missing header with `400`. `REQ-003` asks for `403` when permission is absent, but no approved record says that a missing header is absent permission. The source leaves that relationship implicit too, and the probe's `403` expectation is the pilot's reading of it. So the `400` fills a gap rather than contradicting a stated rule. No check caught any of these before verification.
3. **Harness confounder.** Round 1 left `$R/home/.cargo/bin` off `PATH`, unlike a real operator. The second verify turn could not find `cargo`, so its verdict says nothing about the repaired tree. The diagnostic probe shows that tree is wrong regardless.

Round 1's evidence stays under `.emery/pilot-262/2026-12-22T18-29-31Z/`:

- `logs/`: commands, exit codes and traces.
- `project/`: the change store and target repository, with the failed verification's copy `orders.1`.
- `probe/attempt-2-1d1fad0/`, `equipment/`, `arm/csv-live/` and the hash files.

## Round 2 — the corrected repeat

The one agreed repeat ran on 2026-12-22 under a new stamp, `.emery/pilot-262/2026-12-22T19-24-43Z/`. It used the same revisions, components, project file, note and intent text (input hashes identical to round 1's). Its wrapper was the corrected one from [the recipe](#a-private-home-for-the-run): the toolchain on `PATH`, and the key exported rather than passed as an argument. The preflight resolved `cargo`, `rustc` 1.100.1, the `wasm32-wasip3` libdir, `clippy` and nightly `rustfmt`, all from `$R/home`, before any turn.

### Change and review

`pilot "$R/project" change -d intent=…` exited `0` in 65 s (19:29:46–19:30:51 UTC). It opened change 1 at base `fb7a8b05` with 11 additions, using 56,190 tokens. Proposal `dfb8056d188de844f7e334ce1af695d167f838647e7624e687510db7a30b87fc`:

- `REQ-001` `orders.export`: *An authorized operator can download visible orders as CSV and as JSON.* CSV and JSON are two scenarios of this one requirement (`SCN-001` CSV, `SCN-002` JSON). Round 1 had them as two requirements.
- `REQ-002` permission (`403` before orders are read), `REQ-003` the JSON object with an `orders` array, `REQ-004` the CSV layout, `REQ-005` the `x-test-operator` header, `REQ-006` the upstream read.
- `ADR-001` the two routes, `ADR-002` the JSON shape, `ADR-003` the CSV layout, `ADR-004` the demo header, `ADR-005` the upstream URL.

The bootstrap gate held, read as the behaviours being present: CSV and JSON export (`REQ-001`, with `REQ-004` and `REQ-003` for each format), permission (`REQ-002`), and the JSON shape (`ADR-002`). The proposal names no setting.

The grouping matters for the amendment that did not run. In round 2, CSV is a scenario of `REQ-001`, not a requirement of its own. Retiring CSV would therefore change `REQ-001`, dropping `SCN-001`, and retire `REQ-004`, rather than retire one whole requirement. The amendment gate's "the CSV requirement is retired" would have to be read that way.

### Build

`pilot "$R/project" build --change 1 --proposal dfb8056d…87fc` exited `0` after 6 min 46 s (19:31:10–19:37:56 UTC), with no repair:

```text
published change 1 (proposal dfb8056d188de844f7e334ce1af695d167f838647e7624e687510db7a30b87fc) for target orders
  base fb7a8b05
  initialised 28 files
  covered 11/11, written 10 files
  verified: 12 checks passed
  result branch emery/orders at ddc81685a32e07f92cb197d987265e9fc05f8cdc
  change 1 completed
```

| Turn | Wall | Tokens | What happened |
| --- | --- | --- | --- |
| build | 240 s | 1,173,537 | Ran the shell 16 times, so the tree compiled. It wrote `crates/orders/{Cargo.toml,src/lib.rs,src/orders.rs,tests/orders.rs}`. |
| verify | 154 s | 225,090 | 12 checks, all passed. |

Energy is `[unknown]`. Hands-on time for the round was about 15 minutes.

### What the independent probe saw

`evals/probes/omnia-order-export/run.sh "$R/project/.emery/vcs/repos/orders" ddc81685a32e07f92cb197d987265e9fc05f8cdc first "$R/probe/first-ddc8168"` built the commit's root component from its own `Cargo.lock` (`--locked`) and probed it. Phase `first` held 2 of 6:

| Assertion | Status | Observed | Held |
| --- | --- | --- | --- |
| `csv-owner` | `403` | `{"error":"forbidden","message":"forbidden"}`, no upstream read | no |
| `csv-other` | `403` | the same | no |
| `json-owner` | `403` | the same | no |
| `json-other` | `403` | the same | no |
| `csv-denied` | `403` | the same, no upstream read | yes |
| `json-denied` | `403` | the same, no upstream read | yes |

An authorized caller cannot export either format, so the first accepted commit does not meet the issue's second criterion. Emery's verdict and the probe disagree, so the amendment and the negative control did not run.

### Where the discrepancy comes from

What the source said, what the approved proposal kept, and what the code does:

| Topic | Source (bootstrap intent) | Approved records | Code at `ddc81685` (`crates/orders/src/orders.rs`) |
| --- | --- | --- | --- |
| Identity | an `x-test-operator` header that is present identifies the authorized operator | `ADR-004` keeps the source's words; `REQ-005` says *a present x-test-operator header identifies the authorized operator*, the same meaning | reads `x-test-operator` as the operator |
| Permission | Deny absent permission with 403 before reading orders | `REQ-002`: *Absent permission is denied with 403 before orders are read.* No record says what permission is, or that the header grants it. | permission needs a second header, `x-test-permission: allow`, that no source or record names |
| Upstream | read from `GET https://orders.example.test/visible/{operator}` | `ADR-005` fixes that literal URL | reads the base from a setting, `VISIBLE_ORDERS_URL`, that no source or record names |

The model's own tests send `x-test-permission: allow` and set `VISIBLE_ORDERS_URL`. The verification ran those tests and passed.

Attribution of the first discrepancy, the `403` to an authorized caller:

- **Specify side, a gap.** The source ties permission to the authorized operator only by juxtaposition. Neither the source nor the approved records say that a present header is the permission. The `403` rule is kept exactly, but it is left undefined.
- **Build side, an invention.** The model filled the gap with a credential no input mentions. It also contradicted `ADR-005`'s literal URL with a setting. That second fault would turn every authorized call into a failure even with the header fixed, because the probe supplies no settings.
- **Verify side, self-consistency.** The verify turn judged the scenarios through the model's own tests, which encode both inventions, so neither could fail.

### Attribution of round 2's build

- **The adapter, before inference:** the 28 init files of the guest template and a 9-file skeleton (`scaffolded=9`). The skeleton holds the `orders` crate, harness files, the composition list lines, one `pub fn` per requirement over `todo!`, and one ignored test per scenario. As in round 1 the proposal has no contract (its `# Contracts` section is empty), so the adapter laid no HTTP route or handler.
- **The model:** the two routes in `handlers()` (`export_csv_route`, `export_json_route`) and the bodies and tests of the four files above, including the permission header, the setting, and the tests that set them. This is the predictable wiring the issue asks about. The adapter lays a route only from a contract whose definition has exactly one `Route:` line, for the requirements that contract names. Here both routes belong to the one shared `REQ-001`, so no contract could have laid both.
- **Human repair:** none.

## Round 3 — the clarified caller contract

This is a new round, not a repeat. It was recorded here before its first turn, after rounds 1 and 2 were written up.

### What changes

Only the bootstrap intent changes (`$R/bootstrap.txt`, SHA-256 `e8cef39d18cce305f0a0bb8e1f741b4f31a7cc218a823a4a85a3a67282186e38`). It states the caller contract the rounds left implicit:

> An authorized operator can download visible orders as CSV at GET /orders/export/csv and as JSON at GET /orders/export/json. The JSON response is an object with an orders array; the CSV has an id header then one row per order. For this synthetic demo, a request carrying an x-test-operator header is authorized as that operator, and that header alone is sufficient permission. A request without an x-test-operator header lacks permission: deny it with 403 before reading any orders. Read the operator's visible orders from exactly GET https://orders.example.test/visible/{operator}, which returns a JSON array of objects each with a string id. The service needs no other header, setting, or configuration.

### What stays frozen

- The same pins and digests, project file, note and amendment intent (hashes identical to rounds 1 and 2).
- The private home, model `composer-2.5`, the round 2 wrapper (`emery.sh`, SHA-256 `da3d8641…`), and the same preflight.
- No cost limit was set, as in rounds 1 and 2.
- The probe is the strengthened one (`tests/probe.rs` `6e0a803c…`), with the same datasets and caller expectations, the no-orders denial check included.
- No reruns, no manual fixes, and nothing read from a candidate's code changes any input.
- The order is a first build, then the independent probe. Only if every first-phase assertion holds do the amendment and the negative control follow, as in [the commands](#the-commands). The first failure stops the round.

The gates are the same, read for either grouping of the export requirements:

- **Bootstrap gate.** CSV export, JSON export, `403` permission before any read, and the JSON shape decision are all present, as requirements or scenarios.
- **Amendment gate.** CSV export is withdrawn: its requirement is retired, or its scenario is removed from a shared export requirement and any CSV layout requirement is retired. The permission requirement is byte for byte the current one. A decision names the integer field `orderCount`.

### Change and review

The preflight passed (20:00:29 UTC). `pilot "$R/project" change -d intent=…` exited `0` in 103 s (20:00:43–20:02:26 UTC). It opened change 1 at base `8397101e` with 13 additions, using 57,545 tokens. Proposal `e5edc4d9dfd3e100e18bade19080cd99d68fa25bf2bbf6e774d72e08044c009c`:

- `REQ-001` `orders.export`: CSV and JSON download, as `SCN-001` and `SCN-002` of one requirement.
- `REQ-002` the JSON object with an `orders` array, `REQ-003` the CSV layout.
- `REQ-004` the header alone grants permission, `REQ-005` a missing header is denied with `403` before any read.
- `REQ-006` the upstream read, `REQ-007` a string `id` per order, `REQ-008` (`start`) no other header, setting or configuration.
- `ADR-001` the two routes, `ADR-002` the JSON shape, `ADR-003` the CSV layout, `ADR-004` the caller contract, `ADR-005` the literal upstream URL.

The bootstrap gate held. The records now say explicitly that the operator header alone grants permission and that no other configuration is required. `ADR-005` keeps the literal upstream URL it held in both earlier rounds.

### First build

`pilot "$R/project" build --change 1 --proposal e5edc4d9…c009c` exited `0` after 30 min 14 s (20:02:43–20:32:57 UTC):

```text
published change 1 (proposal e5edc4d9dfd3e100e18bade19080cd99d68fa25bf2bbf6e774d72e08044c009c) for target orders
  base 8397101e
  initialised 28 files
  covered 13/13, written 17 files
  verified: 14 checks passed
  result branch emery/orders at b5f64b7e44f84c6f1f5e08c96da0bec5ac1b7c68
  change 1 completed
```

| Turn | Wall | Tokens | What happened |
| --- | --- | --- | --- |
| build, attempt 1 | 593 s | 2,404,215 | Ran the shell. Wrote the `authorization` crate and the `orders` crate's manifest, entry, part and tests. Candidate `0c3b9985`. |
| verify, attempt 1 | 348 s | 156,347 | 14 checks, 1 unmet: `REQ-008 SCN-001` had no test (`No scenario`). |
| build, attempt 2 (Emery's repair) | 344 s | 55,719 | Handed that failure. Rewrote `crates/orders/tests/orders.rs` alone. Candidate `b5f64b7e`. |
| verify, attempt 2 | 439 s | 316,283 | 14 checks, all passed. Published. |

Energy is `[unknown]`. No person edited a candidate. Hands-on time was an estimated 20 minutes: about 10 to prepare and prerecord the round, and about 10 for the commands and reviews. As in rounds 1 and 2, this is the operator's estimate, not a measurement.

### What the independent probe saw

`evals/probes/omnia-order-export/run.sh "$R/project/.emery/vcs/repos/orders" emery/orders first "$R/probe/first-b5f64b7"` resolved `emery/orders` to `b5f64b7e44f84c6f1f5e08c96da0bec5ac1b7c68`. It built the root component from the commit's own lock (`--locked`, component SHA-256 `6ea6c13cb2897209e82e3456f795009463d5191d156190209b128b86c88962fa`, `lock.drift` empty) and probed it with the strengthened probe. Phase `first` held 6 of 6:

| Assertion | Status | Observed | Held |
| --- | --- | --- | --- |
| `csv-owner` | `200` | `id`, `a`, `b`; one read of `/visible/owner` | yes |
| `csv-other` | `200` | `id`; one read of `/visible/other` | yes |
| `json-owner` | `200` | `{"orders":[{"id":"a"},{"id":"b"}]}`; one read | yes |
| `json-other` | `200` | `{"orders":[]}`; one read | yes |
| `csv-denied` | `403` | `{"error":"forbidden","message":"forbidden"}`, no read, no order | yes |
| `json-denied` | `403` | the same | yes |

This is the pilot's first accepted commit: an authorized caller exports both CSV and JSON, and an unauthorized caller receives no orders. The code reads no setting. It names the literal upstream base (`crates/orders/src/orders.rs`) and the header (`crates/authorization/src/authorization.rs`).

### Attribution of round 3's first build

- **The adapter, before inference:** the 28 init files and a 16-file skeleton. The skeleton holds the `orders` and `authorization` crates, harness files, composition list lines, and, for the seven requirements outside `start`, one `pub fn` over `todo!` and one ignored test per scenario. `REQ-008` (`start.minimal-configuration`) has no contract, so the scaffold set it aside and laid nothing for it. The proposal has no contract at all, so no HTTP route or handler was laid.
- **The model:** the two routes in `crates/orders/src/orders.rs` (`.route(EXPORT_CSV, ..)`, `.route(EXPORT_JSON, ..)`) and their handlers, the permission check in the `authorization` crate, the upstream call, the CSV and JSON bodies, and the tests. The first attempt wrote no test for `REQ-008 SCN-001`. Emery's repair added it, 18 lines in `crates/orders/tests/orders.rs`.
- **Human repair:** none.

### Amendment review: the gate fails

`pilot "$R/project" change --config -d intent="$(cat "$R/amendment.txt")"` exited `0` in 92 s (20:34:59–20:36:31 UTC), using 71,738 tokens. It opened change 2 at base `b5f64b7e` with 3 changes. Proposal `40d1ae64a0d5712f6d618d1b614dfa33bc2f3e6ba081801af6ad3c960fb3249a`:

- `retire REQ-003`: the CSV layout requirement;
- `add REQ-009` `orders.export.count`: *The system shows how many orders were exported*, with a count scenario and a zero scenario;
- `change ADR-002`: *The JSON response is an object that returns the count as an integer named orderCount alongside orders.*

Against the amendment gate, read from `emery show change 2 --format json` and compared with `spec/spec.json` at `emery/orders` (`amendment-gate.txt`):

| Clause | Observed | Held |
| --- | --- | --- |
| CSV export withdrawn | `REQ-003` is retired, but `REQ-001` is byte for byte the current one and still holds `SCN-001`, the CSV download. `ADR-001` still names `GET /orders/export/csv`. | no |
| Permission unchanged | `REQ-004` and `REQ-005` are byte for byte the current ones. | yes |
| `orderCount` decision | `ADR-002` names the integer `orderCount` alongside `orders`. | yes |

The proposal still requires the CSV download it was asked to retire. The gate fails, so round 3 stops before the amendment build and the negative control, as frozen. Nothing was refined, rerun or built after this review.

The cause is on the specify side. The intent's withdrawal matched the CSV layout requirement alone. The CSV download is a scenario of the shared export requirement, and Emery left it in place: silence retires nothing, and no claim named that scenario. Round 2's write-up predicted this grouping risk.

## Round 4 — two separate download behaviours

The final round. It was recorded here before its first call.

### What changes

Only the bootstrap intent changes from round 3 (`$R/bootstrap.txt`, SHA-256 `27a2521d234670be1383221170fd434103afb5022f0d2345c71e8335f1c8684f`). It states CSV download and JSON download as two separate behaviours that can each be retired on its own, each carrying its own route and layout. The permission, upstream and no-configuration sentences are round 3's:

> For this synthetic demo, the service offers two separate behaviours, each of which can be retired on its own. CSV download: an authorized operator can download their visible orders as CSV at GET /orders/export/csv, as an id header then one row per order. JSON download: an authorized operator can download their visible orders as JSON at GET /orders/export/json, as an object with an orders array. A request carrying an x-test-operator header is authorized as that operator, and that header alone is sufficient permission. A request without an x-test-operator header lacks permission: deny it with 403 before reading any orders. Read the operator's visible orders from exactly GET https://orders.example.test/visible/{operator}, which returns a JSON array of objects each with a string id. The service needs no other header, setting, or configuration.

### What stays frozen

Everything else is round 3's:

- the pins, digests, project file, note, amendment intent and wrapper (hashes identical);
- the private home, model `composer-2.5`, the preflight, and the strengthened probe (`6e0a803c…`);
- the negative-control arm (`92cae034…`) and the [commands](#the-commands);
- the gates, with one addition below.

The rules are round 3's too: no reruns, no selection among retries, no manual fixes, and the first failure stops the round. There is no further round after this one.

The addition is to the **bootstrap gate**. The proposal must hold two different download requirements, one for CSV and one for JSON, so that either can be retired without touching the other. Neither may carry the other format's download scenario. Otherwise the round stops before the build.

### Result: the change is refused

The preflight passed (20:51:43 UTC). `pilot "$R/project" change -d intent="$(cat "$R/bootstrap.txt")"` exited `1` after 79 s (20:51:49–20:53:08 UTC) and saved nothing:

```text
error[proposal-unresolved]: the sources leave the proposal unresolved, so nothing was saved:
- `start.minimal-configuration` (REQ-NEW-8): scenario `SCN-001` states no outcome a source evidences; bind a source that states it
```

The target repository holds only its first commit, `61ca5b01` (`Start target orders`). No change was opened, so there is no proposal to review, and the build, amendment and negative control did not run. The four turns used 40,826 tokens. Energy is `[unknown]`, under the same no-meter boundary as the earlier rounds. Hands-on time was an estimated 10 minutes to prepare and prerecord the round and to run it. That is the operator's estimate, not a measurement.

The intent source's accepted claims (`intent-claims.txt`, from the trace) show the separation the round was after: `orders.export-csv` and `orders.export-json` are separate requirement claims, each with its own route decision. The refusal concerns a different claim, `start.minimal-configuration` (*The service needs no other header, setting, or configuration*). The engine refuses a drafted scenario when one of its outcomes is `[unknown]` (`spec::unknown` in `crates/engine/src/sources.rs`), and that is the condition the error reports. Round 3 carried the same sentence and passed. With one run of each, the evidence cannot tell draft variation apart from an effect of the changed bootstrap.

As frozen, the round stops at this first failure and nothing is rerun. This was the final round.

## Findings across all rounds

1. **The build turn need not compile what it writes.** Round 1's first attempt ran no shell and shipped a borrow error to verification. Rounds 2 and 3 compiled. The smallest repeatable adapter improvement is for the build loop to run `cargo check` on the touched stems before the turn may finish.
2. **The model invents deployment inputs when the records leave room.** In rounds 1 and 2 it added settings no source or record names (`ORDERS_UPSTREAM_BASE` and `ORDERS_READ_OPERATORS`, then `VISIBLE_ORDERS_URL`). In round 2 it also added a credential header (`x-test-permission`). The smallest repeatable adapter improvement is a check that refuses a `Settings` key or a request header the assignment's records do not name, or the scaffold laying the literal upstream URL a decision fixes. In round 3 the records stated the caller contract outright, and the model invented nothing.
3. **Verification can pass a service no caller can use.** The verify turn judges through tests the build wrote, so an invented precondition passes. This is the case the independent probe exists for. It is a finding for Emery's verification, not for this pilot's acceptance.
4. **The source left permission undefined.** Rounds 1 and 2 did not say that the header alone grants permission. Round 3 said it, and its first build passed the independent probe.
5. **Withdrawing a scenario of a shared requirement.** When CSV and JSON download share one requirement, "Retire CSV order export" retired only the CSV layout requirement. The CSV download scenario and the CSV route decision stayed. This is the specify-side blocker for the amendment. augentic/emery#650 (withdraw a scenario through a change) already tracks it: reconciliation only replaces or appends scenarios. Round 4 sidesteps it by stating CSV and JSON download as separate behaviours, as round 1's proposal had them.

6. **A drafted scenario can refuse the whole change.** In round 4 the scenario drafted for the no-configuration requirement carried an `[unknown]` outcome. `proposal-unresolved` then refused the run and saved nothing. The same sentence passed in round 3, and the two runs do not separate draft variation from the changed bootstrap. One proposal for the maintainer: a sentence that only rules things out ("needs no other header, setting, or configuration") may give the drafter little to state as an outcome.

## Next action

The pilot stops here, after its final round, and the issue stays open. What stands:

- an independently verified first accepted commit (round 3, `b5f64b7e`);
- the probe and its equipment check;
- the recipe.

These #262 items remain open for later work:

- the reviewed amendment built and probed with phase `amended` (CSV retired, `orderCount` 2 and 0, denial without orders);
- the negative control: the CSV-live arm refused by the probe and by Emery's verdict;
- the attribution and the energy and hands-on record for the amendment build.

Before any further live run:

- resolve augentic/emery#650 (withdraw a scenario through a change), which now holds round 3's change 2 as a [live reproduction](https://github.com/augentic/emery/issues/650#issuecomment-7967401841) of finding 5;
- take finding 2 (invented settings and headers) to its own issue, with round 2's code and tests as the reproduction;
- for finding 6, the maintainer decides between an issue with round 4's trace as its reproduction and leaving the no-configuration sentence out of a next round's inputs. Neither is shown to remedy it.

Round 4's evidence stays under `.emery/pilot-262/2026-12-22T20-44-54Z/`:

- `logs/`: the preflight, `change-1.err` with the refusal and trace, and `commands.txt`;
- `intent-evidence.json` and `intent-claims.txt`;
- `inputs.sha256`, `bootstrap.txt`, and `project/` with the target repository at its first commit.

Round 3's evidence stays under `.emery/pilot-262/2026-12-22T19-54-31Z/`:

- `logs/`: preflight, commands, exit codes and traces for both changes, the build and the reviews, `show-change-2-json.out` among them.
- `project/`: the change store and the target repository with `emery/orders` at `b5f64b7e`, and change 2 open.
- `probe/first-b5f64b7/`: the export, the build log, the component hash, `probe.log` and `lock.drift`.
- `amendment-gate.txt`, `emery.sh`, `inputs.sha256`, `bootstrap.txt`, and the `home/` with the pilot store.

Round 2's evidence stays under `.emery/pilot-262/2026-12-22T19-24-43Z/`:

- `logs/`: preflight, commands, exit codes and traces.
- `project/`: the change store and the target repository with `emery/orders` at `ddc81685`.
- `probe/first-ddc8168/`: the export, the build log, the component hash, `probe.log` and `lock.drift`.
- `emery.sh`, `inputs.sha256`, and the `home/` with the pilot store.
