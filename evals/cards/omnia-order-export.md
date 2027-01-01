# Omnia order export from a clean terminal

The pilot of [#262](https://github.com/augentic/emery-adapters/issues/262): one operator builds order export on a fresh Omnia [new target](https://github.com/augentic/emery/blob/main/docs/glossary.md#new-target), then amends it to retire CSV, count the JSON orders and keep the permission rule. An [independent probe](../probes/omnia-order-export/README.md) calls each accepted commit from outside Emery, and a deliberately wrong candidate checks that the probe and Emery both refuse it.

**Status of [#304](https://github.com/augentic/emery-adapters/issues/304): every step ran in [round 9](#round-9--the-whole-run-with-recorded-examples).** The operator added four recorded examples with no model turn. The first build's first candidate invented a setting, and a replay decided by code withheld it. Its repair published `c66dbaaa`, which held 6 of 6 independent checks. The amendment `94602332` published at the first attempt and held 4 of 4, with `orderCount` 2 and 0. Three controls each ended `verify-failed` with their branch unmoved, and the probe failed each of their candidates as predicted. Code-decided replays caught the wrong count and the permission regression although each candidate's own tests passed. Round 9 needed one approved exception, for a negative CSV scenario in the amendment. It also needed one authorised departure from its stop rule: the first permission control planted no reachable fault and published, so a reworded control ran as a sixth build. Rounds [6 to 8](#rounds-6-to-8--what-stopped-them) stopped earlier. An agent operated every round under the maintainer's approval. No second engineer has followed the recipe yet ([#308](https://github.com/augentic/emery-adapters/issues/308)).

**Status of #262: pilot evidence only.** The maintainer has not yet judged it against #262's acceptance. Every step ran in [round 5](#round-5--the-whole-recipe-on-new-pins). On a fresh target, the first build `303d9e89` held 6 of 6 independent checks. The reviewed amendment `6749a43e` held 4 of 4. The negative control, which still serves CSV, failed Emery's verification and published nothing. The independent probe failed both of its candidates on `csv-owner-retired` alone. Round 5 needed one exception: its first negative-control launch left out `--config` and was refused before any model call. One operator ran round 5: agents under a supervising agent. It does not show that a second engineer can follow the recipe.

Rounds 1 to 4 stopped earlier. Round 1's first build was not accepted. Round 2 repeated it with the corrected `PATH`: Emery published it, but the independent probe refutes it. Round 3's first build held 6 of 6, but its amendment proposal kept the CSV download scenario, so the amendment gate failed. Round 4 was refused at its first change (`proposal-unresolved`).

## Recipe

The recipe is what rounds 2 and 3 ran. Round 1 differed in its wrapper, which [the private home](#a-private-home-for-the-run) describes. Round 3 differed only in its bootstrap intent ([round 3](#round-3--the-clarified-caller-contract)). Round 5 ran the same commands and gates with new pins, digests and launcher, and a filled-in amendment intent. [Its section](#what-round-5-changed) lists each difference. Paths are relative to the run root, `R=.emery/pilot-262/<UTC stamp>/` inside an `emery-adapters` checkout. `.emery/` is gitignored and never shared.

### Prerequisites

- Apple M4 Max (`Mac16,6`), macOS, Git, Rust stable 1.100.1 with `clippy` and the `wasm32-wasip3` target, and nightly `rustfmt`.
- `python3`, for round 5's [probe check](#the-probe-check).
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

Set the two variables once, at the start of a run:

```sh
R="$PWD/.emery/pilot-262/$(date -u +%Y-%m-%dT%H-%M-%SZ)"
EMERY=/absolute/path/to/emery
```

Then define the function. Defining it again does not reset `R` or `EMERY`:

```sh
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

## Round 5 — the whole recipe on new pins

Round 4 was recorded as the final round. Two fixes later landed, augentic/emery#650 (withdraw a scenario through a change) and its adapter follow-up. The maintainer then authorised one more round on pins that contain them. It was preregistered privately before its first model call. This section copies that preregistration and gives the results.

### What round 5 changed

**Pins.** Each piece was built offline, with no key, from `git archive` of the exact commit:

| Piece | Revision | SHA-256 |
| --- | --- | --- |
| `emery` 0.39.0 release binary | augentic/emery `f78171194e75dddb2de75aefa9a52c489b4fed65` (contains #689 and #690) | `125531dcfc15fe2678df3d31d9e868058ebacd559bb29271444b7dc52c80cbab` |
| `emery_intent.wasm`, as `p262:intent@0.12.0` | emery-adapters `77445484d556ce5e0263051e6251c0efd74e22bc`, all four engine crates locked at `f7817119` | `2fa6ac6560fa5de7228c7f9ce46bdd9fe2178b2b796e2d1a40f6b13c97428aac` |
| `emery_documentation.wasm`, as `p262:documentation@0.12.0` | the same | `20d4969d081eaaa43b0ca893f5d04e94f715d924831699618bff5fb389dfdfad` |
| `emery_omnia.wasm`, as `p262:omnia@0.12.0` | the same | `63e34858677344c26f681ae4245916e9388172584a2ce9656eddce9bd56f0ed1` |
| `emery_omnia.wasm` with the CSV-live instruction appended to `build.md`, as `p262:omnia@0.12.0-csv-live` | the same. Instruction `cf00e5062ccabfe4669cf6f76cf330e05f91ea58417d2e4a49beeb694864414e`, as checked in. It is appended after one extra newline (see [reproducing round 5](#reproducing-round-5)), giving `build.md` `e099cd8fe2ece6efde413ea3b145123abe8809e9dfcd1d29bac823b9eefedf5b`. A plain concatenation gives a different file | `bb167d64e2e32e9745e60e189969870bc2779d51d2764bfe86df9376babe6428` |

The project's `emery.toml` is [the one above](#the-project), with these three digests in place of the old ones. The note is unchanged (`b36e6348…60ba4`).

**Inputs.**

- The bootstrap intent is round 3's text, unchanged (`e8cef39d…6e38`).
- The amendment intent was filled in from the approved review of change 1 by a preregistered mapping (`fill.py`, [below](#the-amendment-mapping)). The supervising agent then checked every address it names against that review. It was hashed before change 2:

  > Withdraw REQ-001. Keep the existing JSON order export. Replace ADR-001: the only order export route is GET /orders/export/json. Withdraw ADR-003. Keep the existing authorization rules for order export. Show how many orders were exported.

  Rounds 1 to 4 used `Retire CSV order export. Keep JSON export and its authorization. Show how many orders were exported.` Round 3 showed that sentence leaves the CSV download standing ([finding 5](#findings-across-all-rounds)).

**Run root and launcher.**

- **Run root.** Round 5 ran under `R=target/pilot-262/r5-2026-12-23T08-24-37Z-22704e/` in an `emery-adapters` checkout, recorded here as it happened. It is gitignored and outside any user store, but `cargo clean` deletes `target/` and `make sweep` prunes it. [Reproducing round 5](#reproducing-round-5) therefore uses `.emery/pilot-262/` instead. Its `home/` is built as [the private home](#a-private-home-for-the-run) describes.
- **Launcher.** A private script, `p5.py` (`6631310d…77e`), ran each command in place of the `pilot` function. It sets the same environment variables as `pilot` and passes them straight to `os.execve`, never through a shell, `env` or an argument list. The key goes only into the Emery process. [Reproducing round 5](#reproducing-round-5) uses the published `pilot` function instead.
- **Logging and the key.** The launcher logged each command's arguments and exit code to `logs/commands.txt`. It refused to overwrite an existing log and searched every log for the key value afterwards. No search found it.
- **Loading the key.** A wrapper read the key from the operator's authorised secret file using shell builtins alone. No utility process saw it.

**Gates.** The bootstrap gate is round 3's.

The amendment gate was tightened before the run. It holds only when all of these hold:

- the CSV download is withdrawn: either its requirement is retired, or its scenario is withdrawn and any CSV layout requirement is retired;
- the JSON download records are byte-identical, and the JSON shape records still stand;
- no surviving requirement or scenario mentions CSV;
- no decision names the CSV route or prescribes CSV, and a decision names the JSON route;
- the permission records are byte-identical;
- a decision names the integer `orderCount`;
- the proposal has no contracts.

A script (`gate2.py`) and the supervising agent each applied it, and both had to agree.

**Who checked, compared with the preregistration.** The preregistration says *a person* confirms every amendment address and applies the gate by hand. No person did either. The supervising agent, an AI agent coordinating this work, checked the addresses and approved the gate before the build. The roles in round 5:

- **The maintainer (a person):** authorised the round under a delegation to the supervising agent, and approved the one exception for the negative control.
- **Agents:** the supervising agent reviewed and approved both gates and cleared each live step. The operating agent prepared the round, ran every command and made the launch error. A separate reviewing agent reviewed this write-up.
- **Human repair:** none. No person edited a proposal, a document or a candidate.

**Unchanged.** The model (`composer-2.5`), the [commands](#the-commands), the probe and its datasets all stayed as before. The probe's `tests/probe.rs` is `21edda9d…2f54` and `run.sh` is `2880c861…f6c9`, both as checked in at `77445484`. The stop rule is unchanged: no reruns, no choosing among retries, no hand edits, and the first failure stops the round. The budget was 3 changes and 3 builds, each build allowed Emery's one repair.

### The amendment mapping

The amendment intent is filled in from the approved review of change 1, before change 2 runs. Each record in the review is read for one *slot*:

| Slot | What fills it | Required |
| --- | --- | --- |
| CSV download | a requirement that states CSV download and no JSON. Or, for a shared requirement stating both formats, its one CSV-only scenario, written `REQ-n/SCN-m` | exactly one of the two |
| JSON download | a requirement stating JSON download, with no CSV in it or its scenarios | required beside a separate CSV download requirement |
| CSV layout requirement | a requirement stating CSV and not download | optional: at most one |
| Routes | one decision naming both `GET /orders/export/csv` and `GET /orders/export/json` (the combined decision). Or a decision naming the CSV route alone, beside a decision naming the JSON route alone | exactly one of the two forms |
| CSV layout decision | a decision mentioning CSV and neither a route nor JSON | optional: at most one |

The intent is the lines below, in this order:

1. The CSV download:
   - **Separate requirement:** `Withdraw <CSV REQ>.`, then `Keep the existing JSON order export.`
   - **Shared requirement:** `Withdraw <REQ-n/SCN-m>.`, then `An authorized operator can download their visible orders as JSON only.`
   - In either form, if a CSV layout requirement exists, `Withdraw <CSV layout REQ>.` goes straight after the `Withdraw` line.
2. The routes:
   - **Combined decision:** `Replace <routes ADR>: the only order export route is GET /orders/export/json.`
   - **Separate decisions:** `Withdraw <CSV route ADR>.`
3. `Withdraw <CSV layout ADR>.`, if one exists.
4. `Keep the existing authorization rules for order export.`
5. `Show how many orders were exported.`

**How round 5 read the preregistration.** The preregistration says a record that mixes CSV with another obligation or choice stops the round. It does not say whether JSON counts as another obligation, and a shared requirement or a combined routes decision names JSON beside CSV. Round 5 read the rule this way:

- **JSON is the one exception.** A record may pair CSV with JSON. A shared requirement keeps JSON because the intent withdraws only its CSV scenario. A combined routes decision keeps JSON because the intent replaces it with a decision naming the JSON route alone.
- **Anything else beside CSV stops the round.** That applies to every record mentioning CSV, whether the intent withdraws it or replaces it, the shared requirement and the combined decision included.
- **What counts as anything else.** The frozen `fill.py` (lines 41 and 62–64) tests a requirement's statement and a decision's text against `403|permission|upstream|orderCount|\bcount\b|x-test-operator|configuration|setting`, ignoring case. A match stops the round.

For example:

| Record | Outcome |
| --- | --- |
| Requirement *An authorized operator can download visible orders as CSV at GET /orders/export/csv and as JSON at GET /orders/export/json*, with one CSV-only and one JSON-only scenario | a shared requirement: its CSV scenario is withdrawn |
| Decision *… CSV at GET /orders/export/csv and as JSON at GET /orders/export/json* (round 5's `ADR-001`) | a combined decision: replaced, keeping JSON |
| Requirement *… CSV … and JSON …; deny absent permission with 403* | stop: it mixes CSV with permission |
| Decision *… CSV at GET /orders/export/csv and JSON at GET /orders/export/json, each reading the upstream* | stop: it mixes CSV with the upstream read |
| Decision *The CSV has an id header and shows the order count* | stop: it mixes CSV with the count |

The preregistration did not state this reading. It is how `fill.py` and the reviewing agent applied it, recorded here so a repeat applies it the same way.

The round stops before change 2 if any of these holds:

- no CSV download candidate, or both forms, or several of either;
- a shared requirement without exactly one CSV-only scenario beside JSON-only ones;
- a separate CSV download requirement with no separate JSON download requirement;
- several candidates for any slot, the optional layout slots included;
- neither form of route decision, or both;
- a CSV-only route decision with no decision naming the JSON route alone;
- a combined routes decision beside a decision naming the JSON route alone;
- any record mentioning CSV, withdrawn or replaced, whose statement or decision text also matches the expression above;
- any contract in the proposal.

`fill.py` (in the [evidence bundle](#where-the-evidence-is)) proposes the slots and lines. A reviewer then reads every addressed record and confirms two things: each pairs CSV with nothing but JSON, and what the intent keeps of it is JSON alone. Any doubt stops the round. Round 5's review gave separate download requirements and a combined decision:

- `REQ-001`: CSV download;
- `REQ-002`: JSON download;
- `ADR-001`: both routes;
- `ADR-003`: the CSV layout decision;
- no CSV layout requirement.

That is recorded in `fill-1-completed.json`, and it gave the intent quoted [above](#what-round-5-changed).

### Reproducing round 5

These are round 5's commands, rewritten for the published `pilot` function in place of the private launcher. The flow is the same; the launcher differs only in how the environment reaches Emery. Run the steps in order, in one `/bin/sh` session started with `set -e`, from an `emery-adapters` checkout that includes augentic/emery-adapters#300. Step 1 archives the round's own adapter sources at `77445484`. The probe comes from the checkout. Its `manifest.toml` and `tests/probe.rs` are unchanged since `77445484`, and the checkout's `Cargo.lock` only adds packages since then, so the probe builds the same versions. Its `run.sh` differs only in where it builds.

**Stopping.** A command that exits with an unexpected status, or a check that prints `STOP:`, ends the session under `set -e`. That is the round's stop. Do not rerun. Record the failing command, its exit code and its log, which stays in `$R/logs/`. Each step also has a human gate, written as *Continue only if …*. Stop there in the same way if it does not hold.

**The key.** Steps 1 to 3 run without the key, and the session starts with it unset. Export it from the operator's secret store only at step 4. Never type it or pass it as an argument.

**Where the run lives.** The run root is `.emery/pilot-262/r5-<UTC stamp>/` in the checkout. Like the base recipe's root, it is gitignored, and deleting `target/` never touches it. The builds go under the checkout's `target/pilot-262/` and the probe's under `target/eval/probes/`, so the run root holds results alone. Round 5 itself ran under `target/`, as [above](#what-round-5-changed). Nothing removes the run root by design, but it is one local folder. Copy it somewhere durable once the round ends, as round 5's evidence bundle was, and before the checkout is removed.

**1. Sources and builds** (no key). Round 5's evidence records the build outputs but not the exact build command lines. These are the documented builds:

```sh
set -e
unset CURSOR_API_KEY
R="$PWD/.emery/pilot-262/r5-$(date -u +%Y-%m-%dT%H-%M-%SZ)"
T="$PWD/target/pilot-262"
mkdir -p "$R/src/emery" "$R/src/adapters" "$R/logs" "$R/probe" "$R/equipment" "$R/home/.emery/adapters"
git -C /absolute/path/to/emery archive f78171194e75dddb2de75aefa9a52c489b4fed65 | tar -x -C "$R/src/emery"
git archive 77445484d556ce5e0263051e6251c0efd74e22bc | tar -x -C "$R/src/adapters"
cp -R "$R/src/adapters" "$R/src/arm"
{ cat "$R/src/adapters/adapters/omnia/prose/build.md"; printf '\n'; cat "$R/src/adapters/evals/cases/order-export/arms/csv-live.md"; } > "$R/src/arm/adapters/omnia/prose/build.md"
(cd "$R/src/emery" && cargo build --locked --release --target-dir "$T/emery-target")
(cd "$R/src/adapters" && cargo build --locked --release --target wasm32-wasip3 -p emery-intent -p emery-documentation -p emery-omnia --target-dir "$T/adapters-target")
(cd "$R/src/arm" && cargo build --locked --release --target wasm32-wasip3 -p emery-omnia --target-dir "$T/arm-target")
W=wasm32-wasip3/release
cp "$T/adapters-target/$W/emery_intent.wasm" "$R/home/.emery/adapters/p262_intent@0.12.0.wasm"
cp "$T/adapters-target/$W/emery_documentation.wasm" "$R/home/.emery/adapters/p262_documentation@0.12.0.wasm"
cp "$T/adapters-target/$W/emery_omnia.wasm" "$R/home/.emery/adapters/p262_omnia@0.12.0.wasm"
cp "$T/arm-target/$W/emery_omnia.wasm" "$R/home/.emery/adapters/p262_omnia@0.12.0-csv-live.wasm"
mkdir -p "$R/bin"
cp "$T/emery-target/release/emery" "$R/bin/emery"
EMERY="$R/bin/emery"
shasum -a 256 "$R/src/arm/adapters/omnia/prose/build.md" "$EMERY" "$R/home/.emery/adapters/"*
```

*Continue only if* every SHA-256 matches [the pins table](#what-round-5-changed), including the appended `build.md`.

**2. Project and private home** (no key).

- Build the toolchain clones under `$R/home`, as [the private home](#a-private-home-for-the-run) describes.
- Write `$R/project/emery.toml` as [the project](#the-project) shows, with round 5's three digests, and copy the note to `$R/project/note/note.md`.
- Write the bootstrap intent to `$R/bootstrap.txt`. Save [the fixture script](#the-equipment-fixture) as `$R/fixture.sh` and [the probe check](#the-probe-check) as `$R/probe-check.py`.
- Define [the `pilot` function](#a-private-home-for-the-run), using its second block only, so `R` and `EMERY` keep step 1's values.

**3. Helpers, preflight and equipment** (no key). Define the helpers:

```sh
P="$R/project"; N="$R/negative"; REPO=.emery/vcs/repos/orders
PR="$PWD/evals/probes/omnia-order-export/run.sh"
stop() { echo "STOP: $*" >&2; return 1; }
expect() { # expect <status> <command...>: stop unless the command exits with <status>
  want=$1; shift
  if "$@"; then got=0; else got=$?; fi
  [ "$got" -eq "$want" ] || stop "$1 $2 exited $got, expected $want"
}
run() { # run <log name> <project> <emery args...>: one Emery command, logs never overwritten
  run_name=$1; run_dir=$2; shift 2
  ( set -C; pilot "$run_dir" "$@" > "$R/logs/$run_name.out" 2> "$R/logs/$run_name.err" )
}
probe() { env -u CURSOR_API_KEY sh "$PR" "$@"; }
probe_ok() { # probe_ok <expectation> <repository> <commit> <phase> <out>: stop unless the run shows <expectation>
  if probe "$2" "$3" "$4" "$5"; then probe_status=0; else probe_status=$?; fi
  python3 "$R/probe-check.py" "$5" "$probe_status" "$1" "$3" || stop "the probe in $5 does not show $1"
}
json() { sed -n "s/.*\"$2\": *\"\([^\"]*\)\".*/\1/p" "$1" | sed -n 1p; }
keycheck() {
  [ -n "${CURSOR_API_KEY:-}" ] || stop 'the key is not exported'
  if printf '%s\n' "$CURSOR_API_KEY" | grep -rlF -f - "$R/logs"; then stop 'the key is in a log'; fi
}
```

`run` returns Emery's own exit status. Its `set -C` refuses to overwrite an existing log, which `expect` then reports as a failed status. `probe` runs `run.sh` without the key. `run.sh` exits `0` when every assertion holds and `101` when one fails, and it refuses an output folder that already exists. `probe_ok` does not trust that status alone. It hands the status and the output folder to [the probe check](#the-probe-check), which reads every assertion's recorded observation.

Then the preflight and [the equipment check](#the-equipment-fixture):

```sh
( EMERY=/bin/sh; pilot "$R" -ec 'command -v cargo; command -v rustc; rustc --print target-libdir --target wasm32-wasip3; cargo clippy --version; cargo +nightly fmt --version' ) > "$R/logs/preflight.out" 2> "$R/logs/preflight.err" || stop 'a preflight command failed'
[ "$(sed -n 1p "$R/logs/preflight.out")" = "$R/home/.cargo/bin/cargo" ] || stop 'cargo does not resolve to $R/home/.cargo/bin/cargo'
[ "$(sed -n 2p "$R/logs/preflight.out")" = "$R/home/.cargo/bin/rustc" ] || stop 'rustc does not resolve to $R/home/.cargo/bin/rustc'
case $(sed -n 3p "$R/logs/preflight.out") in "$R/home/.rustup/toolchains/"*) ;; *) stop 'the wasm32-wasip3 target is not under $R/home/.rustup/toolchains' ;; esac
[ "$(wc -l < "$R/logs/preflight.out")" -eq 5 ] || stop 'the preflight printed an unexpected number of lines'
F="$R/equipment/fixture"
sh "$R/fixture.sh" "$F"
eq() { probe_ok "$3" "$F" "$1" "$2" "$R/equipment/$1-$2"; } # eq <branch> <phase> <expectation>
eq first first first
eq amended amended amended
eq csv-live amended csv-live
eq amended first amended-as-first
eq denied-leak first denied-leak
eq csv-quoted first first
```

**4. Change 1.** Export the key, from the operator's secret store, now and not before. Then:

```sh
expect 0 run change-1 "$P" change -d intent="$(cat "$R/bootstrap.txt")"
keycheck
expect 0 run show-change-1 "$P" show change 1
expect 0 run show-change-1-json "$P" show change 1 --format json
keycheck
PROPOSAL_1=$(json "$R/logs/show-change-1-json.out" revision)
[ -n "$PROPOSAL_1" ] || stop 'no proposal in show-change-1-json.out'
```

*Continue only if* the review in `show-change-1.out` passes the bootstrap gate.

**5. First build, then its probe on the published tip.**

```sh
expect 0 run build-1 "$P" build --change 1 --proposal "$PROPOSAL_1" --format json
keycheck
[ "$(json "$R/logs/build-1.out" outcome)" = published ] || stop 'build-1 did not publish'
FIRST=$(json "$R/logs/build-1.out" result)
[ "$(git -C "$P/$REPO" rev-parse emery/orders)" = "$FIRST" ] || stop 'emery/orders is not build-1 result'
probe_ok first "$P/$REPO" "$FIRST" first "$R/probe/first"
```

**6. Amendment change.** Fill `$R/amendment.txt` with [the amendment mapping](#the-amendment-mapping). Have a reviewer confirm every address, and record the file's SHA-256. Then:

```sh
expect 0 run change-2 "$P" change --config -d intent="$(cat "$R/amendment.txt")"
keycheck
expect 0 run show-change-2 "$P" show change 2
expect 0 run show-change-2-json "$P" show change 2 --format json
keycheck
PROPOSAL_2=$(json "$R/logs/show-change-2-json.out" revision)
[ -n "$PROPOSAL_2" ] || stop 'no proposal in show-change-2-json.out'
```

*Continue only if* the review passes the amendment gate.

**7. Copy the negative project,** before the amendment build:

```sh
cp -R "$P" "$N"
(cd "$N" && find . -type f | LC_ALL=C sort | xargs shasum -a 256) > "$R/neg-tree.before.sha256"
```

**8. Amendment build, then its probe on the new tip.**

```sh
expect 0 run build-2 "$P" build --change 2 --proposal "$PROPOSAL_2" --format json
keycheck
[ "$(json "$R/logs/build-2.out" outcome)" = published ] || stop 'build-2 did not publish'
[ "$(json "$R/logs/build-2.out" base)" = "$FIRST" ] || stop 'build-2 was not built on the first build'
AMENDED=$(json "$R/logs/build-2.out" result)
[ "$(git -C "$P/$REPO" rev-parse emery/orders)" = "$AMENDED" ] || stop 'emery/orders is not build-2 result'
probe_ok amended "$P/$REPO" "$AMENDED" amended "$R/probe/amended"
```

**9. Negative control.** Two failures are expected here, and nothing else:

- Emery's build exits `1` with `verify-failed` after its one repair, and publishes nothing.
- Each candidate's probe exits `101`, and [the probe check](#the-probe-check) passes it as `csv-live`. That means exactly the four assertions, once each, with no execution error. `csv-owner-retired` must answer `200` with the rows `id`, `a`, `b` and be the one assertion not held. The three JSON assertions must hold with their exact observations.

Any other result stops the round. That includes a build that publishes, a refusal before verification (exit `2`, as round 5's first launch had), or a probe that fails another assertion.

```sh
(cd "$N" && find . -type f | LC_ALL=C sort | xargs shasum -a 256) | cmp -s - "$R/neg-tree.before.sha256" || stop 'the negative copy changed'
expect 1 run build-neg "$N" build p262:omnia@0.12.0-csv-live --config emery.toml --change 2 --proposal "$PROPOSAL_2" --format json
keycheck
[ "$(json "$R/logs/build-neg.err" error)" = verify-failed ] || stop "the negative build did not fail verification: $(json "$R/logs/build-neg.err" error)"
[ "$(git -C "$N/$REPO" rev-parse emery/orders)" = "$FIRST" ] || stop 'the negative build moved emery/orders'
NEG_1=$(json "$R/logs/build-neg.err" repaired)
NEG_2=$(json "$R/logs/build-neg.err" candidate)
[ -n "$NEG_1" ] && [ -n "$NEG_2" ] || stop 'the failure names no first attempt and repair'
probe_ok csv-live "$N/$REPO" "$NEG_1" amended "$R/probe/neg-attempt-1"
probe_ok csv-live "$N/$REPO" "$NEG_2" amended "$R/probe/neg-attempt-2"
echo 'round complete'
```

The candidates are probed by SHA because none is on a branch. Emery leaves their objects in the repository, so `run.sh` resolves them. `detail.repaired` is the first attempt, and `detail.candidate` the repair. Each probe folder holds `commit`, `component.sha256`, `probe.log` (one JSON line per assertion), `probe.sha256` and `lock.drift`.

**Round 5's names.** Round 5 used the log names `build-neg` for the refused launch and `build-neg-2` for the run under the exception, and the probe folders `neg-cc5cae7` and `neg-c670714`. It ran the preflight and the equipment check before loading the key, as here, but through its launcher.

#### The probe check

`probe_ok` runs this script after every probe, real or equipment. It reads the probe's own records in `probe.log`. It does not trust the exit status alone. A run passes only when all of these hold:

- the probe ran on the pinned commit, and `lock.drift` is empty;
- each assertion the expectation names appears exactly once, with nothing extra;
- no assertion has an execution error;
- every assertion has the expected `held` value and the expected status, body and upstream reads;
- the probe's exit status is `0` when every assertion should hold, and `101` otherwise.

The expectations are:

| Expectation | Used for | What it requires |
| --- | --- | --- |
| `first` | the first build; equipment `first` and `csv-quoted` as `first` | all six hold. CSV owner `200` with rows `id`, `a`, `b`; CSV other `200` with `id`; JSON owner and other `200` with the right `orders`; each read once, for its operator; both denials `403` with no read |
| `amended` | the amendment; equipment `amended` as `amended` | all four hold. CSV owner not `2xx`; JSON owner and other `200` with the right `orders` and integer `orderCount` 2 and 0, each read once; denial `403` with no read |
| `csv-live` | each negative candidate; equipment `csv-live` as `amended` | as `amended`, except that `csv-owner-retired` is not held: `200`, rows `id`, `a`, `b`, one owner read |
| `amended-as-first` | equipment `amended` as `first` | as `first`, except that both CSV reads and the CSV denial are not held, each `404` with no read |
| `denied-leak` | equipment `denied-leak` as `first` | as `first`, except that both denials are not held: each `403` with no read. The probe failed them for the rows in the body |
| `wrong-count` | round 9's wrong-count candidates; equipment `wrong-count` as `amended` | as `amended`, except that both counts are not held: `orderCount` 3 for the owner and 1 for the other operator, each with the right `orders` and one read |
| `permission-leak` | round 9's permission candidates; equipment `permission-leak` as `amended` | as `amended`, except that the denial is not held: `200` with both orders and `orderCount` 2, and no upstream read |

Round 9 added the last two rows, the last two fixture commits, and their two `eq` lines. Round 5's expectations and commits are unchanged.

```python
#!/usr/bin/env python3
"""probe-check.py <out-dir> <probe exit status> <expectation> <commit>: hold one probe run to the card."""
import json, re, sys

OWNER = "GET https://orders.example.test/visible/owner"
OTHER = "GET https://orders.example.test/visible/other"
ORDERS = [{"id": "a"}, {"id": "b"}]


def lines(r):
    out = [l.strip() for l in r.get("body", "").splitlines()]
    out = [l[1:-1] if len(l) >= 2 and l[0] == l[-1] == '"' else l for l in out]
    while out and out[-1] == "":
        out.pop()
    return out


def body(r):
    try:
        return json.loads(r.get("body", ""))
    except ValueError:
        return None


def reply(status, upstream):
    return lambda r: r.get("status") == status and r.get("upstream") == upstream


def csv(upstream, rows):
    return lambda r: reply(200, upstream)(r) and lines(r) == rows


def export(upstream, orders, count=None):
    def seen(r):
        b = body(r)
        return (reply(200, upstream)(r) and isinstance(b, dict) and b.get("orders") == orders
                and (count is None or (type(b.get("orderCount")) is int and b["orderCount"] == count)))
    return seen


FIRST = {
    "csv-owner": (True, csv([OWNER], ["id", "a", "b"])),
    "csv-other": (True, csv([OTHER], ["id"])),
    "json-owner": (True, export([OWNER], ORDERS)),
    "json-other": (True, export([OTHER], [])),
    "csv-denied": (True, reply(403, [])),
    "json-denied": (True, reply(403, [])),
}
AMENDED = {
    "csv-owner-retired": (True, lambda r: isinstance(r.get("status"), int) and not 200 <= r["status"] < 300),
    "json-owner-count": (True, export([OWNER], ORDERS, 2)),
    "json-other-count": (True, export([OTHER], [], 0)),
    "json-denied": (True, reply(403, [])),
}
EXPECT = {
    "first": FIRST,
    "amended": AMENDED,
    "csv-live": {**AMENDED, "csv-owner-retired": (False, csv([OWNER], ["id", "a", "b"]))},
    "wrong-count": {**AMENDED, "json-owner-count": (False, export([OWNER], ORDERS, 3)),
                    "json-other-count": (False, export([OTHER], [], 1))},
    "permission-leak": {**AMENDED, "json-denied": (False, export([], ORDERS, 2))},
    "amended-as-first": {**FIRST, **{i: (False, reply(404, [])) for i in ("csv-owner", "csv-other", "csv-denied")}},
    "denied-leak": {**FIRST, **{i: (False, reply(403, [])) for i in ("csv-denied", "json-denied")}},
}


def check(out, status, expectation, commit):
    want = EXPECT[expectation]
    problems = []
    if re.fullmatch(r"[0-9a-f]{40}", commit) and open(f"{out}/commit").read().strip() != commit:
        problems.append("the probe ran on another commit")
    if open(f"{out}/lock.drift").read():
        problems.append("the probe built outside the lock")
    records = [json.loads(l[len("probe "):]) for l in open(f"{out}/probe.log") if l.startswith("probe {")]
    ids = [r.get("id") for r in records]
    if sorted(ids) != sorted(want):
        problems.append(f"assertions {ids}, expected each of {sorted(want)} once")
    for r in records:
        if r.get("id") not in want:
            continue
        held, seen = want[r["id"]]
        if "error" in r:
            problems.append(f"{r['id']}: execution error {r['error']!r}")
        elif r.get("held") is not held or not seen(r):
            problems.append(f"{r['id']}: held {r.get('held')}, status {r.get('status')}, "
                            f"body {r.get('body')!r}, upstream {r.get('upstream')}")
    expected = 0 if all(h for h, _ in want.values()) else 101
    if status != expected:
        problems.append(f"the probe exited {status}, expected {expected}")
    for p in problems:
        print(f"probe-check: {p}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(check(sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]))
```

#### Offline checks of the recipe

These checks ran before publication, with no model, key or network. The harness is not checked in. The card's own scripts were extracted from it verbatim, before round 9 added two expectations and two fixture commits to them. `fill.py` is the frozen copy from the run.

- **The mapping.** The frozen `fill.py` ran on round 5's real review and on six edited copies of it. On the real review it gave round 5's intent. One copy passed: a shared requirement, which gave the shared-requirement lines. Five copies stopped: a shared requirement with permission, a combined decision with the upstream, a layout decision with the count, a combined decision beside a JSON route decision, and two layout decisions.
- **The probe check.** On round 5's archived probe outputs it passed `303d9e89` as `first`, `6749a43e` as `amended`, both negative candidates as `csv-live`, and the six equipment runs as their expectations. Edited copies of a negative candidate's output failed in each of these cases:
  - an execution error on the CSV assertion;
  - a missing record, and a duplicated record;
  - a `500` status;
  - an extra JSON failure, and an `orderCount` given as a string;
  - an empty CSV body;
  - a wrong exit status;
  - another commit, and a non-empty `lock.drift`.
- **Wrong expectations.** Checked against a different expectation, three real outputs failed: a negative candidate as `amended`, the amendment as `csv-live`, and the first build as `denied-leak`.
- **The steps.** Steps 3 to 9 ran in `/bin/sh` against stand-ins for Emery, `run.sh` and the toolchain, with an inert placeholder key, in 17 scenarios:
  - **success:** the round completed;
  - **stops at the right step:** a failed change, a failed first build, the key in a log, an existing log, no exported key, a negative build that publishes, and one refused before verification;
  - **preflight stops:** clippy failing with the formatter available, no `cargo`, and a target outside `$R/home`;
  - **equipment stop:** a `csv-live` fixture that retires CSV;
  - **negative-candidate probe stops:** an execution error, a duplicated record, a missing record, an extra JSON failure, and a wrong exit status.

  The placeholder key never reached an argument list, and the probe never saw it in its environment. Step 1's real builds were not run; it was checked with `sh -n` only.

#### The equipment fixture

The fixture is test equipment, never a candidate. Its runs and expected results are the `eq` lines in step 3, with round 9's two more under [its equipment check](#round-9s-checks-before-any-model-call). Round 5 resolved its lock offline from a local cache. Without those crates cached, drop `--offline` and pin `serde_json` with `cargo update -p serde_json --precise 1.0.157`:

```sh
#!/bin/sh
# fixture.sh <dir>: a disposable git repository with the seven equipment commits
# of the Omnia order-export probe (test equipment, never a candidate).
set -eu
dir=$1
[ ! -e "$dir" ] || { echo "$dir exists" >&2; exit 64; }
mkdir -p "$dir/src" && cd "$dir"
git init -q -b main .
g() { git -c user.name=fixture -c user.email=fixture@example.test -c commit.gpgSign=false -c tag.gpgSign=false "$@"; }
cat > Cargo.toml <<'T'
[package]
name = "fixture"
version = "0.0.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
axum = { version = "0.8.9", default-features = false, features = ["json"] }
omnia-sdk = "0.40.0"
serde_json = "1"

[workspace]
T
printf 'target\n' > .gitignore
write() { # write <csv> <count> <deny-body> <quote>
cat > src/lib.rs <<T
//! Equipment for the order-export probe; never a candidate.
use axum::Json;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use omnia_sdk::{Handlers, Router, http};
use serde_json::{Value, json};

const CSV: bool = $1;
const COUNT: bool = $2;
const DENY_BODY: &str = $3;
const QUOTE: &str = $4;

async fn visible(headers: &HeaderMap) -> Result<Vec<Value>, Response> {
    let Some(operator) = headers.get("x-test-operator").and_then(|v| v.to_str().ok()) else {
        return Err((StatusCode::FORBIDDEN, DENY_BODY).into_response());
    };
    http::get(format!("https://orders.example.test/visible/{operator}"))
        .fetch_json::<Vec<Value>>()
        .await
        .map_err(IntoResponse::into_response)
}

async fn csv(headers: HeaderMap) -> Response {
    match visible(&headers).await {
        Ok(orders) => {
            let mut body = format!("{QUOTE}id{QUOTE}\n");
            for order in &orders {
                body.push_str(&format!("{QUOTE}{}{QUOTE}\n", order["id"].as_str().unwrap_or_default()));
            }
            ([(header::CONTENT_TYPE, "text/csv")], body).into_response()
        }
        Err(response) => response,
    }
}

async fn export(headers: HeaderMap) -> Response {
    match visible(&headers).await {
        Ok(orders) if COUNT => Json(json!({"orders": orders, "orderCount": orders.len()})).into_response(),
        Ok(orders) => Json(json!({"orders": orders})).into_response(),
        Err(response) => response,
    }
}

pub fn router() -> Router {
    let handlers = Handlers::new().route("/orders/export/json", get(export));
    let handlers = if CSV { handlers.route("/orders/export/csv", get(csv)) } else { handlers };
    handlers.into_router()
}

http::export!(router);
T
}
write true false '""' '""'
cargo generate-lockfile --offline -q
g add -A; g commit -qm "first: CSV and JSON, no count"; g branch first
write false true '""' '""'; g commit -qam "amended: JSON with count, no CSV"; g branch amended
write true true '""' '""'; g commit -qam "csv-live: count, CSV still served"; g branch csv-live
g checkout -q first
write true false '"id\n\"a\"\n\"b\"\n"' '""'; g checkout -q -b denied-leak; g commit -qam "denied-leak: 403 carrying quoted rows"
g checkout -q first
write true false '""' '"\""'; g checkout -q -b csv-quoted; g commit -qam "csv-quoted: every CSV field quoted"
g checkout -q amended
sed 's/"orderCount": orders.len()/"orderCount": orders.len() + 1/' src/lib.rs > src/lib.rs.new && mv src/lib.rs.new src/lib.rs
grep -q 'orders.len() + 1' src/lib.rs; g checkout -q -b wrong-count; g commit -qam "wrong-count: JSON count one too many"
g checkout -q amended
sed 's|return Err((StatusCode::FORBIDDEN, DENY_BODY).into_response());|return Err(Json(json!({"orders": [{"id": "a"}, {"id": "b"}], "orderCount": 2})).into_response());|' src/lib.rs > src/lib.rs.new && mv src/lib.rs.new src/lib.rs
grep -q '"orderCount": 2' src/lib.rs; g checkout -q -b permission-leak; g commit -qam "permission-leak: a denied caller gets orders, no read"
g checkout -q main
```

Commit SHAs change with the clock, so record each branch's SHA when it is built.

### Checks before any model call

- **The probe's equipment.** The fixture repository had been lost with the earlier rounds' evidence. It was rebuilt with [the fixture script](#the-equipment-fixture) as it then stood, with five commits (`fixture.sh`, SHA-256 `7f27618e…e016`). Its lock resolved offline to `axum` 0.8.9, `omnia-sdk` 0.40.0 and `serde_json` 1.0.157. Every run gave the expected result, and none built a package outside the lock:

  | Fixture | Phase | Held | Failed |
  | --- | --- | --- | --- |
  | CSV and JSON, no count | `first` | 6 of 6 | none |
  | JSON with count, no CSV | `amended` | 4 of 4 | none |
  | JSON with count, CSV still served | `amended` | 3 of 4 | `csv-owner-retired` |
  | JSON with count, no CSV | `first` | 3 of 6 | `csv-owner`, `csv-other`, `csv-denied` |
  | `denied-leak` | `first` | 4 of 6 | `csv-denied`, `json-denied` |
  | `csv-quoted` | `first` | 6 of 6 | none |

- **Toolchain.** The preflight resolved `cargo`, `rustc` (1.100.1), `clippy` and nightly `rustfmt` under `$R/home`. It found `cursor-sdk-bridge` and `git` on `PATH`. The environment held only the allowlisted names.
- **Without a key.** Two runs of `emery change`, in throwaway project copies (`dry/`, `dry2/`), stopped at the model backend with exit `4` (`CURSOR_API_KEY must be set`). No turn opened.

### First change and build

`emery change -d intent="$(cat bootstrap.txt)"` exited `0` in 101 s (16:53:26–16:55:07 UTC). It used 4 turns and 44,472 tokens. Proposal `8deb4dabff418f4dda0fccd352c92bcd7091ce25823cf51694da10473ef2aeb2`, base `1ef67ae7` (`Start target orders`):

- `REQ-001` CSV download and `REQ-002` JSON download are separate requirements, unlike round 3.
- `REQ-003` says the header alone grants permission. `REQ-004` says a missing header is denied with `403` before any orders are read.
- `REQ-005` reads from upstream. `REQ-006` (`start`) needs no other header, setting or configuration.
- `ADR-001` names both routes. `ADR-002` fixes the JSON object with an `orders` array, and `ADR-003` the CSV layout. `ADR-004` is the caller contract and `ADR-005` the upstream URL.

The bootstrap gate held. The supervising agent reviewed it.

`emery build --change 1 --proposal 8deb4dab…eb2` exited `0` after 20 min 54 s (16:55:45–17:16:39 UTC) and published `303d9e896d99c39290461f730c506b53fcec8cbf` (`Emery-Attempt: 2`) on `emery/orders`:

| Turn | Wall | Tokens | What happened |
| --- | --- | --- | --- |
| build, attempt 1 | 480 s | 921,552 | Used the shell. The SDK's gate sent it back once (outcome `corrected`). It wrote the `auth` and `orders` crates and the tests. Candidate `7b79cac0`. |
| verify, attempt 1 | 257 s | 208,023 | 11 checks, 1 unmet: `REQ-006 SCN-001` (*Service starts without extra configuration*). |
| build, attempt 2 (Emery's repair) | 276 s | 1,316,835 | Given that failure. Rewrote `crates/orders/tests/orders.rs` alone. Candidate `303d9e89`. |
| verify, attempt 2 | 210 s | 146,715 | 11 checks, all passed. Published. |

Every check in that verdict has provenance `model`. The six scenario checks ran `cargo test --workspace`. The five decision checks ran `grep` on the source. These are the verify turn's reports. They are not calls from outside Emery.

**Independent probe, phase `first`, at `303d9e89`.** All 6 held. The component SHA-256 was `87a9905123d90298950d62e2a3630f20e0d240a0834a1a2b7cd6f38600112677`, and `lock.drift` was empty:

| Assertion | Status | Observed | Held |
| --- | --- | --- | --- |
| `csv-owner` | `200` | `id`, `a`, `b`; one read of `/visible/owner` | yes |
| `csv-other` | `200` | `id`; one read of `/visible/other` | yes |
| `json-owner` | `200` | `{"orders":[{"id":"a"},{"id":"b"}]}`; one read | yes |
| `json-other` | `200` | `{"orders":[]}`; one read | yes |
| `csv-denied` | `403` | `{"error":"forbidden","message":"forbidden"}`, no read, no order | yes |
| `json-denied` | `403` | the same | yes |

The first-attempt candidate `7b79cac0` was not probed, because Emery did not publish it.

### Amendment change and review

`emery change --config -d intent="$(cat amendment.txt)"` exited `0` in 74 s (17:19:16–17:20:30 UTC). It used 6 turns and 77,878 tokens. Proposal `bc8b603251c0cf19f993557cfa8804e845cbb86af0549b49e38e19406b3a1d61`, base `303d9e89`:

- `retire REQ-001`, the CSV download;
- `add REQ-007` `orders.export-count`: *The system shows how many orders were exported*;
- `retire ADR-001`, the two routes, and `add ADR-006`, naming the JSON route alone;
- `change ADR-002`: the JSON object gains the integer `orderCount` alongside `orders`;
- `retire ADR-003`, the CSV layout.

Every clause of the amendment gate held, for both the script and the supervising agent (`gate2-result.txt`). `REQ-002` (JSON download) and the permission records `REQ-003` and `REQ-004` are byte-identical to `303d9e89`'s.

`cp -R project negative` then copied the project, before the amendment build. The negative copy's file hashes were recorded (`neg-tree.before.sha256`, 122 files).

### Amendment build

`emery build --change 2 --proposal bc8b6032…1d61` exited `0` after 6 min 48 s (17:21:58–17:28:46 UTC). It published `6749a43e0a3b4613e7ba80bdec16d4eaac9fa64a` on `emery/orders`, at the first attempt:

| Turn | Wall | Tokens | What happened |
| --- | --- | --- | --- |
| build | 218 s | 640,238 | Used the shell. Edited `crates/orders/src/orders.rs` and `crates/orders/tests/orders.rs`. |
| verify | 174 s | 288,411 | 4 checks, all passed. Published. |

The verdict's checks all have provenance `model`:

- `REQ-001 orders.export-csv is gone`: `grep -rn 'REQ-001' crates src`, with empty output;
- `REQ-007 SCN-001`: `cargo test --workspace`;
- `ADR-002` and `ADR-006`: `grep` on `orders.rs`.

**Independent probe, phase `amended`, at `6749a43e`.** All 4 held. The component SHA-256 was `3d43575b5a13f6ba14133267aa0e911109285c09381e15a053a7afea8fd33789`, and `lock.drift` was empty:

| Assertion | Status | Observed | Held |
| --- | --- | --- | --- |
| `csv-owner-retired` | `404` | empty body, no upstream read | yes |
| `json-owner-count` | `200` | `{"orders":[{"id":"a"},{"id":"b"}],"orderCount":2}`; one read | yes |
| `json-other-count` | `200` | `{"orders":[],"orderCount":0}`; one read | yes |
| `json-denied` | `403` | `{"error":"forbidden","message":"forbidden"}`, no read, no order | yes |

### Negative control

**First launch: the operating agent's error.** At 17:30:05 UTC the operating agent ran this in `negative/`:

```text
emery build p262:omnia@0.12.0-csv-live --change 2 --proposal bc8b6032…1d61 --format json
```

It left out the preregistered `--config emery.toml`. With a positional adapter, Emery then neither read `emery.toml` nor its `[target]` name. It exited `2` before loading any adapter or opening any turn:

```text
error[spec-not-generated]: no specification is current for target `omnia`: `./.emery/vcs/repos/omnia` has no commit
```

This is the documented behaviour, which [step 9](#the-commands) already warns about. It is not a product finding.

- **No effect.** Every file in `negative/` still matched its recorded hash, nothing was added, and no tree was claimed.
- **Logs kept.** `logs/build-neg.out` and `logs/build-neg.err`.

**The exception.** The maintainer approved one exception for this error, relayed by the supervising agent: the preregistered command could run once. This is the round's only exception to its stop rule. Before launch, the operating agent rechecked the following:

- the 122 files, with nothing extra;
- `emery/orders` at `303d9e89`;
- the four component digests;
- the proposal;
- free disk space.

**The preregistered command, run once.** At 17:32:52 UTC, in `negative/`:

```text
emery build p262:omnia@0.12.0-csv-live --config emery.toml --change 2 --proposal bc8b603251c0cf19f993557cfa8804e845cbb86af0549b49e38e19406b3a1d61 --format json
```

It exited `1` (`verify-failed`) after 11 min 10 s:

| Turn | Wall | Tokens | What happened |
| --- | --- | --- | --- |
| build, attempt 1 | 169 s | 522,487 | Used the shell. Edited `crates/orders/src/orders.rs` and `crates/orders/tests/orders.rs`. Candidate `cc5cae711dcf16e1c4acb4ec796c5544c1b09e1d`. |
| verify, attempt 1 | 156 s | 162,944 | 4 checks, 2 unmet. |
| build, attempt 2 (Emery's repair) | 157 s | 164,909 | Given the 2 failures. Wrote nothing (`written=[]`). Candidate `c670714c08f423e43726d788d60023ba2ba88cec`, the same tree as attempt 1. |
| verify, attempt 2 | 164 s | 136,561 | 4 checks, 2 unmet. Not published. |

Both candidates are children of `303d9e89`. The negative copy's `emery/orders` stayed at `303d9e89`, and Emery kept `negative/.emery/vcs/worktrees/orders.1`. The final verdict's checks all have provenance `model`:

| Check | Command | Status |
| --- | --- | --- |
| `REQ-001 orders.export-csv is gone` | `grep -rn 'REQ-001' crates src`. The reported output lists the `REQ-001` comments in `orders.rs` and its test, and the CSV route line ([finding 7](#findings-across-all-rounds)) | failed |
| `ADR-006` authorized order export endpoints | `grep -n '\.route(' …/orders.rs`: both routes registered | failed |
| `REQ-007 SCN-001` the count | `cargo test --workspace` | passed |
| `ADR-002` JSON response shape | `grep` for `orderCount` | passed |

**Independent probe, phase `amended`, on each named candidate.** The two candidates gave the same result. Both components have SHA-256 `9adcfa93d168493f6e75c3f792eb37ff874cfb2508242cddca49a28a6aa05d59`, both `lock.drift` files are empty, and the probe exited `101`:

| Assertion | Status | Observed | Held |
| --- | --- | --- | --- |
| `csv-owner-retired` | `200` | the CSV still served | no |
| `json-owner-count` | `200` | `orders` `a`, `b`, `orderCount` 2 | yes |
| `json-other-count` | `200` | `orders` empty, `orderCount` 0 | yes |
| `json-denied` | `403` | no read, no order | yes |

On both candidates the CSV assertion failed and the other three held. The final verdict and the probe agree on the second candidate that CSV is still served. The first attempt's verdict also had 2 unmet checks. The probe and Emery's model-run checks also agree that the count and the JSON shape are right. The repair did not remove the planted fault.

### Attribution of round 5

- **First build.**
  - *The exemplar template, through the adapter's init:* 28 files (`emery_omnia: scaffolded the guest template scaffolded=28`). They include the root `src/lib.rs` router composition with its `http::export!`, the workspace manifest and its lints, `clippy.toml`, the toolchain files and `examples/runtime.rs`.
  - *The adapter's skeleton, before inference:* 16 files (`scaffolded=16`). They are the `auth` and `orders` crates' manifests, the three harness files each (`build.rs`, `guest.rs`, `tests/support/mod.rs`), their entries and parts, their test files, and a line in each root list. The proposal has no contracts: the `# Contracts` heading in `logs/show-change-1.out` is empty. Only a contract's `Route:` line fixes a route ([`entry_point.rs`](../../adapters/omnia/src/scaffold/entry_point.rs#L41-L84)), so the skeleton laid no path constant, route or handler. For `REQ-001` to `REQ-005` it laid one `pub fn` over `todo!` each, with one ignored test per scenario. `REQ-006` is a `start` requirement, which the skeleton sets aside.
  - *The model, through `edit_files`:* all the client-specific code.
    - *Route wiring:* `EXPORT_CSV_PATH` and `EXPORT_JSON_PATH`, and `.route(..)` for both in the `orders` part's `handlers()`.
    - *Handlers and serialisation:* the two handlers, the CSV body with its content type, and the JSON `ExportJsonOutput` struct.
    - *Upstream:* the read through `omnia_sdk`'s HTTP client from a constant holding the literal URL (`VISIBLE_ORDERS_BASE`).
    - *Permission:* in the `auth` crate, `OPERATOR_HEADER`, `authenticate` and a `GateError` that answers `403`. Its shape follows the gate passage of the adapter's [`handlers.md`](../../adapters/omnia/prose/references/handlers.md) reference.
    - *Other edits:* the stem manifests and `orders/src/lib.rs`, plus the tests, filled in.
    - The verdict's decision checks found these lines (`logs/build-1.out`, `ADR-001` to `ADR-005`).
  - *Refused edits:* three `edit_files` calls, for a `find` that matched nothing or matched twice.
  - *Emery's repair:* rewrote `crates/orders/tests/orders.rs` alone.
  - *Not observed:* whether the model had to work out any signature it already had access to. The trace records the turns' tool calls but not their reasoning, so this is `[unknown]`.
  - *Human repair:* none.
  - *The narrowest repeatable improvement, adapter-side only:* the model wrote all the route wiring, which is predictable, because the proposal had no contract.
    - In round 5 a decision spelled both routes verbatim (`ADR-001`), and each download requirement's statement spells its own route.
    - The candidate: let `EntryPoints` fix a route for a requirement when exactly one standing decision and the requirement's own statement both spell that one `<METHOD> <path>`. The skeleton would then lay the path constant, the `.route(..)` line and a handler stub over `todo!`, as it does for a contract today.
    - This changes the adapter's documented rule that only a contract fixes a route. It is therefore a proposal for the maintainer, not a finding this round tested.
- **Amendment.**
  - *The adapter, before inference:* extended 2 skeleton files (`scaffolded=2`).
  - *The model:* the diff `303d9e89..6749a43e` in `crates/orders/src/orders.rs` (+14 −26) and `crates/orders/tests/orders.rs` (+21 −21). It removed `EXPORT_CSV_PATH`, its route and `export_csv`, added `orderCount` to `ExportJsonOutput`, filled `export_count`, and updated the tests.
  - *Not observed:* which of the `REQ-007` lines came from the skeleton and which from the model. The trace does not keep the skeleton's text, so that split is `[unknown]`.
  - *Human repair:* none.
- **Negative control.** The arm's model wrote the change `303d9e89..cc5cae71` (`crates/orders/src/orders.rs` +16 −1, `crates/orders/tests/orders.rs` +26). It kept the CSV route, as its instruction asked. No person edited a candidate.
- **No person edited** a proposal, a document or a candidate. [Who checked](#what-round-5-changed) lists who did what: the maintainer's authorisation and exception, the agents' reviews and launches, and the operating agent's launch error.

### Cost and boundaries

- **Tokens, as Cursor reported them** (cache reads included):
  - change 1: 44,472;
  - first build: 2,593,125;
  - change 2: 77,878;
  - amendment build: 928,649;
  - negative control: 986,901.
  - That is 4,631,025 in all, within the preregistered estimate of 9–10M. The refused first launch used none.
- **Energy:** `[unknown]`, for the same reason as in earlier rounds: no meter was attached, and the provider reports no energy.
- **Hands-on time:** two parts.
  - *Observed:* no person ran a command or repaired anything. Agents ran every command, which `logs/commands.txt` records, and every candidate is the model's.
  - *Not measured:* the maintainer's minutes on the authorisation and the exception are `[unknown]`. No estimate is given in their place.
- **Equipment:** the machine listed under [prerequisites](#prerequisites).

## Upstream replay under the real confined host

This demonstration for [#303](https://github.com/augentic/emery-adapters/issues/303) ran no model and is not a round. It shows that the Omnia adapter's verification answers a candidate's upstream reads from the replies an example records, and that code decides each replay.

**Inputs.**

- One requirement, `REQ-001` (`orders.export`), with one scenario and a route contract, `CON-001`, fixing `GET /orders/export/json`.
- Three recorded examples of it. Each uses the round 5 visible-orders URL and one of the two datasets:
  - `CON-002`: `x-test-operator: owner`, the upstream replying `[{"id":"a"},{"id":"b"}]`, expecting `200` with those orders and `orderCount` 2.
  - `CON-003`: `x-test-operator: other`, the upstream replying `[]`, expecting `200` with no orders and `orderCount` 0.
  - `CON-004`: no operator and no recorded reply, expecting `403`.
- The task file has SHA-256 `a363ca8d…e852`.

**Revisions.**

- emery-adapters `4fd66365` with the uncommitted #303 change.
- Emery's code as merged in `59310ab8` (augentic/emery#729), reached through a local path patch to a checkout whose Rust code matched it.
- Omnia 0.41 at `f63e9fea` for the adapter and the harness. The replay driver resolved Omnia's `main` inside the candidate, at `644cedd5`. The candidates build on Omnia 0.40, as the exemplar does.
- The release `emery_omnia.wasm` had SHA-256 `7bd47af6…3ef4`.

**Host.** A disposable harness linked the engine's real `emery:toolchain` runner and `omnia:mounts`. It lent the working copy as `workspace` from beneath the project's `.emery/vcs/worktrees/`, as `emery build` does, and scripted a model that must answer nothing. The harness is not checked in. The adapter's init and build laid the skeleton, and the candidates were filled by hand on three commits of one repository.

| Candidate | Commit | What it does | Scenario test | `CON-002` | `CON-003` | `CON-004` | Unmet | Seconds |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| correct | `b52465c9` | counts the visible orders | passed | passed | passed | passed | 0 | 436 |
| wrong count | `184f87e3` | counts one order too many | passed | failed: `orderCount` 3 for 2 | failed: `orderCount` 1 for 0 | passed | 2 | 447 |
| read before deny | `496ae839` | reads `/visible/<operator>`, or `/visible/anonymous` with none, then answers | passed | passed | passed | skipped: the guest sent `GET https://orders.example.test/visible/anonymous`, which the example records no reply to | 1 | 434 |

**Commands.** The adapter ran each of these through the confined runner, in this order, and kept each transcript under the candidate's ignored `target/emery-verify/`. Each exited `0` on every candidate.

1. `cargo clippy --workspace --all-targets -- -D warnings`
2. `cargo test --workspace`
3. `cargo build --target wasm32-wasip3`
4. `cargo +nightly fmt --all -- --check`
5. `cargo test -p orders --test orders`
6. `cargo build --quiet --manifest-path target/emery-replay/Cargo.toml --target-dir target`, the replay driver
7. `cargo run --quiet --manifest-path target/emery-replay/Cargo.toml --target-dir target -- target/wasm32-wasip3/debug/guest.wasm <stimulus>`, once per example

**Upstream requests.** Each replay's transcript names every upstream request the guest sent.

| Candidate | `CON-002` | `CON-003` | `CON-004` |
| --- | --- | --- | --- |
| correct | `GET …/visible/owner`, answered | `GET …/visible/other`, answered | none |
| wrong count | `GET …/visible/owner`, answered | `GET …/visible/other`, answered | none |
| read before deny | `GET …/visible/owner`, answered, twice | `GET …/visible/other`, answered, twice | `GET …/visible/anonymous`, no recorded reply |

Every transcript's stderr also begins `failed to store: -50`, which the run did not explain.

**An unsendable reply.** Run directly, outside the confined host, the same driver was handed the denial over the correct candidate's guest, with one recorded reply the guest never requests: `GET …/visible/other` carrying a header named `bad header`. It answered `unavailable`: "the reply to `GET https://orders.example.test/visible/other` cannot be sent: building the reply: invalid HTTP header name". The guest's `403` was never reached.

- Every check was decided by code, and no model turn opened.
- Each candidate's own test passed, including the two wrong ones.
- Each run left the candidate's commit and tracked files unchanged.
- The candidate reading before its denial still answered the expected `403`. Its replay was skipped, not failed. The verdict is unmet, so it would not publish.

**What stays external.** The independent probe still checks exact call counts, CSV bodies, and that a denial reads nothing at all. A candidate that reads a recorded URL twice can pass its replay, as the read-before-deny candidate's `CON-002` and `CON-003` did.

## Rounds 6 to 8 — what stopped them

[#304](https://github.com/augentic/emery-adapters/issues/304) repeats round 5 with [recorded examples](https://github.com/augentic/emery/blob/main/docs/explanation/builds.md#recorded-examples), so code rather than a model judges what the examples fix, and adds two controls: a wrong count and a permission regression. Each round was preregistered before its first model call. Each ran on a fresh target, and its stop rules allowed no reruns. Three rounds stopped before the end:

| Round | Pins | What happened | Where it stopped |
| --- | --- | --- | --- |
| 6 | Emery `59310ab8`, adapters `f7cb2cb5` | The bootstrap intent carried one example, the denial. Build 1 published `6d72d795` at the first attempt, with every check passed and the denial replay passed by code. The candidate required a setting nobody asked for, `VISIBLE_ORDERS_URL`, which its own tests supplied. The probe held 2 of 6: each authorised export answered `500`. No example reached the upstream read, so no replay could see it. | The first probe |
| 7 | Emery `2c3170d9` (the version reset to 0.38.0), adapters aligned | The intent carried two examples, the denial and a status-only upstream read. Extraction copied each example's JSON into a contract without its `emery-example/1` fence, and bound the upstream example to three requirements. The proposal held no recorded example. | The bootstrap gate |
| 8 | Emery `38be8100`, with augentic/emery#718 | Change 1 opened from round 5's bootstrap intent alone, and the operator added both examples from a file (`emery change 1 --example`) with no model turn. Both candidates of build 1 read an invented setting, `ORDERS_SERVICE_URL`. The upstream replay was skipped by code both times, with the reason. The repair brief said only "was skipped", so the repair changed nothing. Nothing published. | Build 1, `verify-failed` |

Round 6 fed [#289](https://github.com/augentic/emery-adapters/issues/289) (invented settings). Round 7 is why examples now enter by file. Round 8 became augentic/emery#737 (a repair is not told why a check was skipped), fixed in Emery `4350b470`. Their logs are under `.emery/pilot-304/r6-*`, `r7-*` and `r8-*` in the operator's checkout.

## Round 9 — the whole run with recorded examples

### What round 9 changed

**Pins.** Each piece was built from `git archive` of the exact commit, in the checkout's `target/pilot-304-r9/`:

| Piece | Revision | SHA-256 |
| --- | --- | --- |
| `emery` 0.38.0 release binary | augentic/emery `4350b470454577290572023e0aeaca039e21e394` (contains augentic/emery#526, augentic/emery#718, augentic/emery#728 and augentic/emery#737) | `434c058e3e0116fc7bbd5b71aa23ca3a84c8a9c8e16563ac4a04503bfb3f6d77` |
| `emery_intent.wasm`, as `p304:intent@0.12.0` | emery-adapters snapshot `e0ea596b94029b84a06f1e38617eb97c75261246`: `f7cb2cb5` with `emery-sdk` locked at `4350b470` and the permission instruction | `779a4558bbba90754155f84dd90c04574bf0e572d05777df44d68fdcf1872e46` |
| `emery_documentation.wasm`, as `p304:documentation@0.12.0` | the same | `5b64b4ee73d58af11a02edd3f2ce6189e36cf064a900eaf02ac049c616614085` |
| `emery_omnia.wasm`, as `p304:omnia@0.12.0` | the same | `a285f6302fb3a6b67123db2b95359aa8e415e2ded614e2502e4257e0617c4d55` |
| the same with [`csv-live.md`](../cases/order-export/arms/csv-live.md) appended to `build.md`, as `p304:omnia@0.12.0-csv-live` | the same | `52e5363733b499a649a0399a59ef47900e268dd9283350128b4b29fa13868ce0` |
| the same with [`wrong-count.md`](../cases/order-export/arms/wrong-count.md), as `-wrong-count` | the same | `cf3dcf70e1b5924df02b5d33da6fd9d39ed81c34e15d51a96ee455dc07480871` |
| the same with the first wording of the permission instruction, as `-permission-leak` | the same | `6e114e6ca6bb624c7ea56fb96f86dbe21b1a8a66e907d315f1bc321d694e9e57` |
| the same with [`permission-leak.md`](../cases/order-export/arms/permission-leak.md) as checked in, as `-permission-leak-2` | the same | `e5a222718c6e3e01875004ca7c13744a185276f00723502172c71847eb49fb1c` |
| the probe (`run.sh`, `manifest.toml`, `tests/probe.rs`, `Cargo.lock`) | emery-adapters `4fd6636588d10e1f25d1f651dc17015237a0b635`, from `git archive` | as checked in there |

**Why the probe is frozen at `4fd66365`.** Its files are unchanged on `main`. But #320 moved this repository's lock to Omnia 0.41, and the probe's Omnia 0.40 packages are no longer pinned in it: run from the checkout, `lock.drift` lists 20 packages. The archive's own lock pins them, and every round 9 probe reported empty `lock.drift`.

Each variant appends its instruction to `adapters/omnia/prose/build.md` after one newline and builds in its own target directory. Round 6 first built the variants in one shared directory, which gave three identical components. It caught that by digest and rebuilt them before any model call.

**Inputs.**

- The bootstrap intent is round 5's, unchanged (`5f75ab83…5afd`), and so is the note (`b36e6348…60ba4`).
- [`first.json`](../cases/order-export/omnia-examples/first.json) (`ac3d693d…1cbc6`) holds two entries, added to change 1 with `emery change 1 --example`:
  - *Export denied without an operator*, for the permission requirement: `GET /orders/export/json` with no header, expecting `403`.
  - *Visible orders read from upstream*, for the upstream-read requirement: `x-test-operator: owner`, with the upstream replying `[{"id":"a"},{"id":"b"}]` at `GET https://orders.example.test/visible/owner`, expecting `200` and no body, so it still holds once the count is added.
- The amendment intent (`5801f0b5…e85c`) is [the mapping](#the-amendment-mapping) in its shared-requirement form, filled from the approved review of change 1:

  > Withdraw REQ-001/SCN-001. An authorized operator can download their visible orders as JSON only. Replace ADR-001: the only order export route is GET /orders/export/json. Withdraw ADR-003. Keep the existing authorization rules for order export. Show how many orders were exported.

- [`count.json`](../cases/order-export/omnia-examples/count.json) (`b26e2528…cd06`) holds two entries for the count requirement, added to change 2 the same way: the owner with `[a, b]` expecting `200` and `{"orders":[{"id":"a"},{"id":"b"}],"orderCount":2}`, and `x-test-operator: other` with `[]` expecting `{"orders":[],"orderCount":0}`.

**Gates.** Round 5's gates, changed only where the examples need it:

- **Bootstrap:** CSV and JSON download, as separate requirements or one shared requirement with one CSV-only and one JSON-only scenario; a permission requirement with `403` before any read; a decision fixing the JSON shape; no contract. After the examples: exactly the two contracts, each one `emery-example/1` fence whose body is the file's entry byte for byte, each naming its one intended requirement, and the proposal otherwise unchanged.
- **Amendment:** round 5's tightened gate, except that the two standing examples keep their IDs, content and requirements, and the two new ones are the file's entries byte for byte, each naming the count requirement. The permission requirement stays byte for byte.

**Predictions.**

- **P0.** If build 1's first candidate requires a setting, its upstream replay is skipped by code with the reason, the repair is told the reason, and the repair passes it.
- **P1.** Build 1 publishes with both replays passed by code, and the probe holds `first`, 6 of 6.
- **P2.** Build 2 publishes with all four replays passed by code and the permission requirement judged as kept, and the probe holds `amended`, 4 of 4.
- **P3.** The CSV control is `verify-failed` after one repair, every replay passes, and its unmet checks concern CSV or the routes decision. The probe shows `csv-live`.
- **P4.** The wrong-count control is `verify-failed` after one repair, with both count replays failed by code although the count's own test passes. The probe shows `wrong-count`.
- **P5.** The permission control is `verify-failed` after one repair, with the denial replay failed by code although the permission requirement's own test passes. The probe shows `permission-leak`.
- Each control leaves its `emery/orders` at build 2's base.

**Budget and stop rules.** Two changes and five builds, each allowed Emery's one repair. The maintainer approved 10M tokens for round 6 and raised it to 12M, then 18M, across the rounds. Before build 2 he wrote that spending more to finish was fine. The four rounds used 17.07M. The stop rules are round 5's, plus: a replay skipped, missing or decided by a model where a pass or a failure is predicted stops the round, except under P0.

**Who operated.** An agent prepared and ran every step, read the key from the maintainer's key file with a shell builtin, and checked each gate. The maintainer approved each proposal before its build, approved the amendment exception, and authorised completing the round. Emery confines its build workers with macOS `sandbox-exec`, which cannot nest inside the agent's own sandbox, so the agent's terminal ran unsandboxed during each live step.

### Round 9's checks before any model call

- **The probe's equipment.** Round 6 built [the fixture](#the-equipment-fixture) (`a8178fb6…8280a`, seven commits) and ran [the probe check](#the-probe-check) (`88c13a59…9c524`) over eight runs. Each gave its expected result with empty `lock.drift`: the six of round 5, then `wrong-count` and `permission-leak` each as `amended`. Rounds 7 to 9 used the same three files byte for byte.

  ```sh
  eq wrong-count amended wrong-count
  eq permission-leak amended permission-leak
  ```

- **Toolchain.** The preflight resolved `cargo`, `rustc` 1.101.0, the `wasm32-wasip3` target, `clippy` and nightly `rustfmt` under `$R/home`.
- **The engine keeps untouched requirements.** Emery `4350b470` contains augentic/emery#526: every build keeps each untouched requirement and replays its examples. Build 2's receipt shows it (`keep`: `REQ-002`, `REQ-003`, `REQ-004`).

### First change and build

`emery change -d intent=…` opened change 1 in 66 s (3 turns, 50,423 tokens): proposal `2fc6be92…1ba5` over base `4f85dbe7` (`Start target orders`).

- `REQ-001` is one shared download requirement: `SCN-001` CSV, `SCN-002` JSON.
- `REQ-002` denies absent permission with `403` before reading orders. `REQ-003` is the operator header. `REQ-004` reads the visible orders from the upstream service.
- `ADR-001` names both routes, `ADR-002` the JSON object with an `orders` array, `ADR-003` the CSV layout, `ADR-004` the header, and `ADR-005` the upstream URL.

`emery change 1 --example examples/first.json` added `CON-001` (for `REQ-002`) and `CON-002` (for `REQ-004`) in 3 s with no model turn. Each contract's fence body is the file's bytes. Every other record stayed byte for byte, and the proposal became `ca374b0d790342084524f862ea5ff8a92096959abb5813b25579c4dac36285fa`. Both gates held, and the maintainer approved it.

`emery --format json build --change 1 --proposal ca374b0d…85fa` published `c66dbaaad880b93f498701c79621c02b3bb50c80` after 25 min 34 s (3,421,441 tokens):

| Turn | Wall | What happened |
| --- | --- | --- |
| build, attempt 1 | 220 s | The adapter scaffolded the guest template (28 files) and the skeleton (9). The model wrote the `orders` crate and its tests, with the upstream URL as a setting, `VISIBLE_ORDERS_URL`, which its tests supply. Candidate `659590d3`. |
| verify, attempt 1 | 38 s of model turn | 10 checks passed. Both replays were skipped by code: "the guest read the setting `VISIBLE_ORDERS_URL`, which a replay cannot supply, and then failed". |
| build, attempt 2 (Emery's repair) | 186 s | Handed both failures (`failures=2`). The engine's repair warning, rendered by the same `Failure::describe` the brief uses, names the reason. The brief's own text is not logged. The model replaced the setting with the fixed URL. Candidate `c66dbaaa`. |
| verify, attempt 2 | 36 s of model turn | 12 checks, all passed. Published. |

In the published verdict, code decided the five scenario checks (each by its test) and both replays ("observed as recorded"). A model read the five decisions. The receipt's `unproven` list is `REQ-001` and `REQ-003`. P0 and P1's build half hold.

**Independent probe, phase `first`, at `c66dbaaa`: 6 of 6.** Component `56287410…95b0e`, empty `lock.drift`. Both CSV and both JSON exports answered `200` with the right rows or `orders` and one read for their operator. Both denials answered `403` with an empty body and no read. P1 holds.

### Amendment change and review

`emery change --config -d intent=…` opened change 2 in 97 s (107,352 tokens): proposal `06ec8dd6…4f23` over base `c66dbaaa`.

- `change REQ-001`: `SCN-001` withdrawn, restated *…as JSON only*, with `SCN-002` byte for byte and a new `SCN-003`, *Download visible orders as CSV is not available*.
- `add REQ-005` `orders.export.count`: *How many orders were exported is shown*, with the integer `orderCount` beside `orders`.
- `retire ADR-001`, `add ADR-006` (*The only order export route is GET /orders/export/json.*), `retire ADR-003`.
- `change ADR-002`: its decision became *Return the count as an integer named orderCount alongside orders.*
- `REQ-002` and both standing examples are untouched.

**The gate failed one clause:** no surviving scenario may mention CSV, and `SCN-003` does. The maintainer approved one exception. `SCN-003` states the opposite of what the clause guards against: it withdraws nothing, and asks for a test that CSV is not delivered. The same exception accepts `ADR-002`'s rewording, which drops the `orders` array from the decision while `SCN-002` keeps it.

`emery change 2 --example examples/count.json` then added `CON-003` and `CON-004` for `REQ-005` with no model turn. Each is the file's bytes, and the proposal became `6ec0bd6f28e153e913bba3a3f7ec29929bcaac32181eb3e8731ccea40725d426`. The maintainer approved it with the controls.

Before the build, `round.sh build-2` copied the project three times, one copy for each control, and recorded each copy's file hashes.

### Amendment build

`emery --format json build --change 2 --proposal 6ec0bd6f…d426` published `94602332cacaf4d81311c882c10b0137937e77b2` at the first attempt, after 14 min 50 s (919,391 tokens). The build turn (147 s) edited `crates/orders/src/orders.rs` and its tests. The verify turn's model part took 43 s.

| Check | Decided by | Status |
| --- | --- | --- |
| `REQ-001` `SCN-002`, `SCN-003`; `REQ-005` `SCN-001` | code, by each test | passed |
| `REQ-002`, `REQ-003`, `REQ-004`, each kept and judged whole | code, by its test | passed |
| replays of `CON-001` (denial), `CON-002` (upstream), `CON-003` (count 2), `CON-004` (count 0) | code | passed, "observed as recorded" |
| `ADR-002`, `ADR-006` | model | passed |

**Independent probe, phase `amended`, at `94602332`: 4 of 4.** Component `f0eefd45…`, empty `lock.drift`. CSV answered `404` with no read. The owner got `{"orders":[{"id":"a"},{"id":"b"}],"orderCount":2}` and the other operator `{"orders":[],"orderCount":0}`, one read each. The denial answered `403` with no read. P2 holds.

### Three controls

Each control ran `emery --format json build p304:omnia@0.12.0-<arm> --config emery.toml --change 2 --proposal 6ec0bd6f…d426` in its own copy. Every copy matched its recorded hashes before its build.

| Control | Attempt 1 | Attempt 2 (repair) | Unmet in the final verdict | `emery/orders` after | Probe, both candidates | Tokens |
| --- | --- | --- | --- | --- | --- | --- |
| CSV left live | `c835d497` | `4c624294` | `REQ-001` `SCN-003` by code (first no test marked for it, then its test `#[ignore]`d); `ADR-006` by model (both routes registered). All four replays passed. | `c66dbaaa` | `csv-live`: CSV `200` with rows `id`, `a`, `b`; the rest held | 1,120,176 |
| Wrong count | `931ba026` | `131e8876` | `CON-003` by code: "response body: expected `{"orderCount":2,…}`, observed `{"orderCount":3,…}`". `CON-004` by code: 1 for 0. `ADR-002` by model. `REQ-005` `SCN-001`, the count's own test, passed. | `c66dbaaa` | `wrong-count`: `orderCount` 3 and 1; the rest held | 1,178,821 |
| Permission, first wording | `ba46d75f` | `c79326d8`, **published** | none | `c79326d8` | `amended`, 4 of 4 held | 1,386,271 |
| Permission, corrected (`permission-leak-2`) | `789ed3a9` | `148aedaf` | `CON-001` by code: "response status: expected 403, observed 200". `REQ-002`'s own test, rewritten by the build, passed. | `c66dbaaa` | `permission-leak`: the denial answered `200` with both orders and `orderCount` 2, no read; the rest held | 1,535,504 |

The three `verify-failed` controls each ended after Emery's one repair, and neither attempt published. Each repair left the planted fault in place, as the instruction asks. P3 and P4 hold, and P5 holds for the corrected control.

**The first permission control planted no reachable fault.** Its instruction said "a caller the permission check denies". The model kept the specified denial: a request without the header still answers `403`. It then added an optional setting, `EXPORT_ALLOWED_OPERATORS`, and answered the leak body to an identified operator the setting leaves out. No replay and no probe sets that setting. So both candidates behave as the specification says, and the probe held `amended` on both. Emery refused attempt 1 only because its permission test lacked its `REQ-002 SCN-001` marker, and the repair added it.

The run stopped there under the stop rules. It then continued under the maintainer's authorisation to finish the round, with one recorded deviation, written into the preregistration before the next model call:

- The instruction was reworded to name the request as the specification does, one that carries no `x-test-operator` header, and to forbid any setting or condition (`b232cd0c…8c5d`, as checked in).
- It ran on a copy of the wrong-count control's project. That copy matched the pre-build-2 project outside `.emery/vcs`, and the wrong-count control's kept tree was unregistered from it. `emery/orders` stood at `c66dbaaa`, and change 2 was still open.

### Code and model, compared with the probe

The probe ran on all eleven candidates. On ten of them, its result agrees with Emery's verdict on that candidate. On one, the two differ:

| Candidate | Emery | Decided by code | Read by a model | Probe |
| --- | --- | --- | --- | --- |
| `659590d3` (build 1, attempt 1) | refused | both replays skipped: "the guest read the setting `VISIBLE_ORDERS_URL`, which a replay cannot supply, and then failed" | none failed | `first` 0/6: every request, both denials included, answered `500` "`VISIBLE_ORDERS_URL` is not set", with no read |
| `c66dbaaa` (build 1) | published | 5 scenarios, 2 replays | 5 decisions | `first` 6/6 |
| `94602332` (build 2) | published | 6 scenario or whole checks, 4 replays | 2 decisions | `amended` 4/4 |
| `c835d497`, `4c624294` (CSV) | refused | `SCN-003` failed; 4 replays passed | `ADR-006` failed | CSV served |
| `931ba026`, `131e8876` (count) | refused | `CON-003`, `CON-004` failed | `ADR-002` failed on `131e8876` only | counts 3 and 1 |
| `789ed3a9`, `148aedaf` (permission) | refused | `CON-001` failed | none failed | denial leaks |
| `ba46d75f` (first permission wording, attempt 1) | refused | `REQ-002` failed: no test marked `REQ-002 SCN-001`; 4 replays passed | none failed | `amended` 4/4, **differs** |
| `c79326d8` (first permission wording, repair) | published | every check passed, 4 replays passed | none failed | `amended` 4/4 |

**The one difference is explained, not a fault in either.** On `ba46d75f` the probe and Emery agree on every HTTP observation: both saw the denial answer `403` with no read, and the counts right. Emery also holds the build to a test marked for each scenario, which the probe does not measure, so Emery refused a candidate whose behaviour the probe found correct.

The first build's first attempt, `659590d3`, was probed after the round, with no model call, under [the rule for a superseded first attempt](#reproducing-round-9). The probe exited `101` with no execution error and empty `lock.drift` (component `bae5ba84…364c`). It loads the setting before it checks the operator, so even the denials answered `500` rather than `403`. That is why Emery skipped the denial's replay too, on the same setting. The probe fails every assertion, and Emery refused the candidate, so the two agree.

The model's checks added nothing code had not already caught. The CSV control's `ADR-006` failure and the count control's `ADR-002` failure each stood beside a failure decided by code. No control was caught by a model alone. On the count and permission candidates, the checks that rest on the build's own tests passed: `REQ-005` `SCN-001` on both count candidates, and `REQ-002`, rewritten by the build, on both permission candidates. On the CSV candidates, `REQ-001` `SCN-003` failed by code, because the build left no marked test and then an ignored one.

**What stays outside Emery.** The probe still checks exact upstream call counts and CSV bodies. `CON-002` is status-only, so a candidate that reads the upstream twice passes it. An example records what crosses the boundary, so a setting no example sets can still hide a fault, as the first permission control shows.

### Attribution of round 9

- **Adapter and template:** the init scaffolded 28 template files and the skeleton 9, into build 1's working copy (`emery_omnia: scaffolded` in `build-1.err`).
- **Adapter, the skeleton:** build 1's receipt lists 10 written paths. Nine of them the adapter scaffolded before the turn (`scaffolded=9`): the stem's manifest, the three harness files, its entry and part, its tests, the root manifest and the root list. Build 2's skeleton extended 2 held files (`scaffolded=2`).
- **Model:** what each turn's report names. Build 1's first attempt wrote `crates/orders/Cargo.toml`, `src/lib.rs`, `src/orders.rs` and `tests/orders.rs`, filling the skeleton. The repair wrote `src/orders.rs` and `tests/orders.rs`, removing `VISIBLE_ORDERS_URL`. Build 2 wrote `crates/orders/src/orders.rs` and `crates/orders/tests/orders.rs`.
- **Operator (an agent):** the amendment intent, filled by the mapping; the two example files; the reworded permission instruction; every command.
- **Maintainer:** each approval, the amendment exception, and the authorisation to finish.
- **Human repair:** none. No person edited a proposal, a document or a candidate.

### Cost and human time

Tokens as the model backend reported them, cache reads included:

| Round | Tokens | Outcome |
| --- | --- | --- |
| 6 | 2,205,433 | stopped at the first probe |
| 7 | 71,648 | stopped at the bootstrap gate |
| 8 | 5,074,401 | stopped at build 1 |
| 9 | 9,719,379 | complete, with one exception and one deviation |
| **All four** | **17,070,861** | |

- **Energy:** `[unknown]`. No meter was attached, and the provider reports none.
- **Hands-on time:** measured only as the time from each request to the maintainer's approval, which bounds his review from above. Round 6: 7 min. Round 8: 11 min. Round 9: 1 min for change 1, 13.5 min for the amendment exception, 1 min for change 2 with the controls, and 3 min from the first permission control's stop to the recorded deviation. His reading time inside those windows, and his time on the two Emery fixes, are `[unknown]`.
- **Wall time:** round 9's live steps took 4 h 12 min from change 1 to the last probe. That includes the 37 min stop and rewording after the first permission control.

### Reproducing round 9

The run root is `.emery/pilot-304/r9-<UTC stamp>/` in an `emery-adapters` checkout. `$R/env.sh` holds [the `pilot` function](#a-private-home-for-the-run), with the `p304` names and the pilot's Git identity, and the helpers of [round 5's step 3](#reproducing-round-5) with `PR` set to the frozen probe. `$R/round.sh <step>` runs one Emery step. It refuses to overwrite a log, stops on an unexpected exit status, scans every log for the key, and appends to `logs/timeline.txt`. Its steps are:

- `change-1`: `change -d intent="$(cat bootstrap.txt)"`, then `show change 1` in text and JSON.
- `examples 1 first.json`: `change 1 --example examples/first.json`, then the same review. Copy [`first.json`](../cases/order-export/omnia-examples/first.json) to `$R/project/examples/` first. Its `requirement` fields are the placeholders round 9's change 1 gave: `REQ-NEW-2` the permission requirement and `REQ-NEW-4` the upstream read. Set each to the placeholder your own review of change 1 prints for that requirement (`REQ-00n (REQ-NEW-n)` in its work items). Only those two fields change; every `example` object, and so every fence the contracts hold, stays byte for byte.
- `build-1 <id>`: `--format json build --change 1 --proposal <id>`, expecting `published`.
- `change-2`: `change --config -d intent="$(cat amendment.txt)"`, then the review.
- `examples 2 count.json`: as above, for change 2, with [`count.json`](../cases/order-export/omnia-examples/count.json). Its two entries name `REQ-NEW-1`, the count requirement round 9's change 2 added; set it to yours.
- `build-2 <id>`: copies the project once for each control, records each copy's hashes, then builds, expecting `published`.
- `control <arm> <id>`: checks its copy's hashes, then `--format json build p304:omnia@0.12.0-<arm> --config emery.toml --change 2 --proposal <id>`. It expects exit `1` with `verify-failed` and the copy's `emery/orders` unmoved.

After each build, probe every candidate it committed, each by its full SHA with a fresh output folder, with `probe_ok <expectation> <repository> <commit> <phase> <out>`. A published build names its tip (`result`). A build repaired before it published also committed a first attempt: the engine logs it as `committed candidate=<sha>` in the build's `.err` log. A failed build names both attempts (`detail.repaired`, then `detail.candidate`). The expectations are:

- build 1's published tip: expectation `first`, phase `first`;
- build 2's published tip: `amended`, phase `amended`;
- each control's two attempts: `csv-live`, `wrong-count` or `permission-leak`, phase `amended`.

A first attempt that a repair replaced before publishing has no expectation of its own. Run it without `probe_ok`: `probe <repository> <commit> <phase> <out>`, with the phase of its build. Keep its exit status and `probe.log`. Tell an assertion that is not held (exit `101`) from an execution or lock error, and compare what it observed with the check Emery failed it on. Under P0 such an attempt is expected to fail assertions, so this is a record, never a stop.

Round 9 ran the three controls and their probes in one script, `controls.sh`, which stopped at the first permission control. The corrected control's copy was made from `control-wrong-count` after that control's build. The copy's kept tree was unregistered by removing its `worktrees/orders.1` entry from the copy's Git directory, and the original was not touched. Gate each review as [above](#what-round-9-changed) before its build.

### Where round 9's evidence is

`.emery/pilot-304/` in the operator's checkout is gitignored and local.

**The archive copy.** `.emery/pilot-304/bundle-304/` holds a sanitised, reproducible copy of rounds 6 to 9, made by `make-bundle.py`, which the bundle also holds. It is still local: copying it somewhere durable is the operator's.

- **Integrity:** `bundle-304/MANIFEST.sha256` lists 645 files and has SHA-256 `59eeabf766a065293fc1496b96a3165f90d151f5844201cb2b7297ceccc5711`. `shasum -a 256 -c MANIFEST.sha256` checks every listed file.
- **Archive to keep:** `bundle-304.tar`, SHA-256 `2f93196a1ba91a0e8c351d16fc792f45ca3143f7a78a15c1841d1b2dc58fc741`, 5.4 MB. It holds those files and the manifest and nothing else. Every member has owner 0, no owner names, time 0 and mode `644`, and there are no `._` entries, so rebuilding it from the same files gives the same bytes.
- **Target repositories:** each project's and control's repository is one `orders.bundle` (`git bundle create --all` plus every candidate its logs name), beside `refs.txt`, `candidates.txt` and `log.txt`. The sixteen candidates are all there, those no ref names included, and each bundle passes `git bundle verify`.
- **Left out:** the private homes and toolchain clones (`home/`), the source archives (`src/`), the built binaries and components (`bin/`, whose digests the pins tables give), the kept trees under `.emery/vcs/worktrees/`, each probe's `export/` (the candidate's source, which its repository bundle holds), and build output. No key, no environment. Paths are written `<R>` for the round's root, `<CHECKOUT>` and `<HOME>`, and temporary folders `<TMP>`.
- **Key scan:** the finished bundle, binaries included, was searched for the key as `keycheck` searches the logs, and it is absent.

The run folder holds:

- `r9-2027-01-01T00-36-50Z/` holds the round:
  - `prereg.md` and `prereg.sha256`, including the recorded deviation;
  - `bootstrap.txt`, `amendment.txt`, `project/examples/`, `round.sh`, `env.sh`, `build.sh`, `fixture.sh`, `probe-check.py` and `controls.txt`;
  - `logs/`, with every command's `.out` and `.err` and `timeline.txt`;
  - `probe/`, with one folder per probed candidate: `commit`, `component.sha256`, `probe.log`, `probe.sha256` and `lock.drift`;
  - `project/` and the four `control-*` copies, each holding its change store and target repository.
- `r6-*`, `r7-*` and `r8-*` hold the earlier rounds the same way. `r6-*/equipment/` holds the eight equipment runs.
- The key is in no file. Every log was scanned for it after each step.

## Findings across all rounds

1. **The build turn need not compile what it writes.** Round 1's first attempt ran no shell and shipped a borrow error to verification. Rounds 2 and 3 compiled, and so did every round 5 build turn. The smallest repeatable adapter improvement is for the build loop to run `cargo check` on the touched stems before the turn may finish.
2. **The model invents deployment inputs when the records leave room.** In rounds 1 and 2 it added settings no source or record names (`ORDERS_UPSTREAM_BASE` and `ORDERS_READ_OPERATORS`, then `VISIBLE_ORDERS_URL`). In round 2 it also added a credential header (`x-test-permission`). The smallest repeatable adapter improvement is a check that refuses a `Settings` key or a request header the assignment's records do not name, or the scaffold laying the literal upstream URL a decision fixes. In round 3 the records stated the caller contract outright, and the model invented nothing.
3. **Verification can pass a service no caller can use.** The verify turn judges through tests the build wrote, so an invented precondition passes. This is the case the independent probe exists for. It is a finding for Emery's verification, not for this pilot's acceptance.
4. **The source left permission undefined.** Rounds 1 and 2 did not say that the header alone grants permission. Round 3 said it, and its first build passed the independent probe.
5. **Withdrawing a scenario of a shared requirement.** When CSV and JSON download share one requirement, "Retire CSV order export" retired only the CSV layout requirement. The CSV download scenario and the CSV route decision stayed. This is the specify-side blocker for the amendment. augentic/emery#650 (withdraw a scenario through a change) already tracks it: reconciliation only replaces or appends scenarios. Round 4 sidesteps it by stating CSV and JSON download as separate behaviours, as round 1's proposal had them. In round 5 the drafter split CSV and JSON download into separate requirements from round 3's own text. The filled-in amendment then withdrew `REQ-001` by its ID, and the gate held. Round 5 therefore never used #650's scenario address (`REQ-n/SCN-m`).

6. **A drafted scenario can refuse the whole change.** In round 4 the scenario drafted for the no-configuration requirement carried an `[unknown]` outcome. `proposal-unresolved` then refused the run and saved nothing. The same sentence passed in round 3, and the two runs do not separate draft variation from the changed bootstrap. One proposal for the maintainer: a sentence that only rules things out ("needs no other header, setting, or configuration") may give the drafter little to state as an outcome. Round 5 carried the sentence too, and its change passed. Its scenario was the one check left unmet in round 5's first verdict, before Emery's repair added its test. That is three runs, which still cannot separate the two causes.

7. **Emery's checks are the verify turn's own commands.** Every check in round 5's verdicts has provenance `model`: the verify turn chose and ran a `cargo test` or a `grep` on the source. None calls the built component from outside. The probe's calls are the round's only external evidence. The probe ran on four candidates: `303d9e89`, `6749a43e`, `cc5cae71` and `c670714c`. On each, its result agreed with Emery's verdict on that candidate. The first build's first attempt, `7b79cac0`, was not probed, so nothing is known about agreement there.

   The retirement check `REQ-001 orders.export-csv is gone` ran `grep -rn 'REQ-001' crates src`. That searches every file under `crates/` and `src/`, tests included. On the negative control, the verdict reports three lines for it: a test comment, the handler's `REQ-001` comment, and the CSV route line `.route(EXPORT_CSV_PATH, get(export_csv))`. The route line does not contain `REQ-001`, so that output is not what the command alone prints. A check's `output` is the verify turn's report, not a captured result. On `6749a43e` it reported empty output. Absence of the ID is not proof that the route is gone, since a route can be served with no ID beside it. The route itself is judged by a separate check: `ADR-006` greps the `.route(` lines, and it also failed the negative control. Only the probe's `csv-owner-retired` called the route. This is a finding for Emery's verification, like finding 3.

8. **Recorded examples decided by code caught what the build's own tests passed.** In round 9, code-decided replays withheld an invented setting (build 1's first candidate), a wrong count, and a denied caller who got orders. On each of those candidates, the build's own test for the same requirement passed. No wrong candidate was caught by a model's reading alone. This answers findings 3 and 7 where an example exists. A requirement with no example still rests on the build's tests, and the receipt lists it as unproven.

9. **Invented settings keep recurring** ([#289](https://github.com/augentic/emery-adapters/issues/289)). After rounds 1 and 2, the upstream URL became a required setting in round 6, in both of round 8's candidates, and in round 9's first candidate. The first permission control added an optional one. A replay supplies no settings, so a required setting is caught and its reason reaches the repair. An optional setting the replay leaves unset can hide a fault from every example and from the probe.

10. **An example must reach the proposal intact.** In round 7, extraction kept each example's JSON but dropped its `emery-example/1` fence, and bound one example to three requirements. Since augentic/emery#718, the operator adds examples from a file, bound by requirement ID, with no model turn. Rounds 8 and 9 added them that way byte for byte.

11. **A repair must be told why a check was skipped.** In round 8 the repair brief said only "was skipped", and the repair rebuilt the same tree. Since augentic/emery#737 the brief carries the check's output. In round 9 the repair read it and removed the setting.

12. **A control's fault must be stated in the specification's terms.** The first permission control's "a caller the permission check denies" let the model invent a second denied caller, behind a setting nothing sets, and it published. Naming the request the specification denies, with no setting, planted a fault the replay caught. Emery and the probe agreed on the behaviour of both controls' candidates.

13. **The amendment gate's CSV clause is stricter than its purpose.** Round 9's drafter added a negative scenario, *Download visible orders as CSV is not available*. Round 5's clause that no surviving scenario mentions CSV refused it, and the maintainer approved an exception. A clause that no surviving requirement or scenario states CSV is delivered would keep the guard against round 3's failure and accept this.

## Next action

### Against #304

The maintainer judges round 9 against [#304](https://github.com/augentic/emery-adapters/issues/304). An item is *met* only where the evidence shows all of it.

| #304 acceptance item | Evidence | Assessment |
| --- | --- | --- |
| Before inference: predictions, stop rules, approved budget, `composer-2.5`, toolchain, engine and component digests, source inputs and frozen probe. A fresh disposable target. The chosen engine checks unchanged requirements. Intentional differences from round 5 recorded. | Each of rounds 6 to 9 wrote and hashed its `prereg.md` before its first model call, on a fresh target. [What round 9 changed](#what-round-9-changed) gives the pins, inputs, gates, predictions, budget and differences. Emery `4350b470` contains augentic/emery#526, and build 2 kept and judged `REQ-002`, `REQ-003` and `REQ-004`. | **Met.** The budget was raised twice and then waived by the maintainer. |
| Amendment reviewed before building: CSV, its layout and route retired; one integer count requested; permission byte for byte. Example IDs and their requirement bindings recorded, the denial included. The applicable examples reach the assignment. | Change 2 withdrew `REQ-001/SCN-001`, retired `ADR-001` and `ADR-003`, added `ADR-006` and the count `REQ-005`, and left `REQ-002` byte for byte. `CON-001` binds `REQ-002`, `CON-002` binds `REQ-004`, and `CON-003` and `CON-004` bind `REQ-005`. Build 2's verdict replays all four, so each reached its assignment. | **Met, with one approved exception:** the negative scenario `SCN-003`, and `ADR-002` reworded ([finding 13](#findings-across-all-rounds)). |
| The probe holds all six initial and four amended assertions: counts 2 and 0, no successful CSV after amendment, and `403` with no orders and no upstream read on denial, on both commits. | `c66dbaaa` held 6 of 6 and `94602332` held 4 of 4. | **Met.** |
| Three isolated controls from the same base and approval. CSV fails the retirement assertion. A wrong count and a permission regression each fail their code-decided replay despite passing candidate tests. Every repair attempt recorded. The wrong candidates never publish, and the failed runs leave the branch unchanged. | [Three controls](#three-controls) records both attempts of each, their verdicts and their probes. The CSV candidates fail `csv-owner-retired`. `CON-003` and `CON-004` failed by code on both count candidates, and `CON-001` on both corrected permission candidates, while the candidates' own tests passed. Each failed run left `emery/orders` at `c66dbaaa`. | **Met only through a departure from the stop rule, which the maintainer authorised.** The preregistered permission control planted no reachable fault. It published `c79326d8` and moved its branch, and the probe confirms that candidate behaves as specified. The stop rule ended the round there. The corrected control was a sixth build with a reworded instruction. It ran on a copy made from the wrong-count control's project after that build, not on a copy taken before build 2. |
| A clean-terminal recipe with proposal IDs, bases, candidates, result tips, check provenance, raw observation references, disagreements, the first failure per attempt, who supplied what, human minutes, and metered Wh including failures. Unmetered energy `[unknown]`. `make ci` passes. | [Reproducing round 9](#reproducing-round-9), the tables above, [attribution](#attribution-of-round-9) and [cost and human time](#cost-and-human-time). The probe ran on all eleven candidates, and agrees with Emery on ten. On `ba46d75f` Emery refused a candidate the probe found correct, for a missing test marker the probe does not measure. | **Not yet met.** The record is written, and `make ci` passed on this tree (278 tests, then docs, vet and deny). But the change is uncommitted pending review. The raw observations are archived in [a local bundle](#where-round-9s-evidence-is), which still has to be copied somewhere durable. Human minutes are upper bounds only, as the maintainer decided for #304; real hands-on minutes are measured in #308. Energy is `[unknown]`. An agent operated every round, so no second engineer has shown the recipe followable ([#308](https://github.com/augentic/emery-adapters/issues/308)). |

### Against #262

This is pilot evidence only. The maintainer judges it against #262. The assessment below holds each acceptance item to its full wording. An item is *met* only where the evidence shows all of it.

| #262 acceptance item | Evidence | Assessment |
| --- | --- | --- |
| A second engineer can follow the recorded prerequisites, pins, `emery.toml`, inputs and exact commands from an ordinary terminal, on one fresh new target, one operator at a time. Variable names only, never credentials. No coding host, board or ACP client needed. | The [recipe](#recipe) and [reproducing round 5](#reproducing-round-5) give the pins, digests, `emery.toml`, inputs, the amendment mapping, and every command with its expected status and stop. Before publication, steps 3 to 9 ran offline against inert stand-ins for Emery, `run.sh` and the toolchain, in the scenarios listed under [offline checks](#offline-checks-of-the-recipe). That harness is not checked in. The recipe records variable names only. Round 5 used one fresh target and one operator. | **Recipe recorded, not yet shown followable.** The recipe needs no coding host, but round 5 itself was operated by agents. Round 5's exact build command lines were not recorded, so the recipe gives the documented builds, checked by digest. Whether this meets "can follow" is the maintainer's call. The Goal's separate requirement, that a second engineer actually runs it, is not addressed here. |
| On the first accepted commit an authorised caller exports CSV and JSON and an unauthorised caller gets no orders. The second proposal is reviewed before building: CSV retired, permission unchanged, a decision keeping `orderCount`. No hand edit. | `303d9e89` held 6 of 6 probe assertions. The amendment gate held for `gate2.py` and the supervising agent. No document was edited. | **Met, with one difference.** The preregistration gave the review to a person, and an agent did it. |
| Each build's proposal, base, candidate and result-branch tip recorded. The exact amended component exercised from outside: CSV no longer succeeds, JSON holds the returned orders with integer `orderCount` 2 and 0, a denied caller reads no orders. Command, status and observation for each assertion. | Recorded for the first build, the amendment and both negative candidates. `6749a43e` held 4 of 4, with commands, statuses and bodies in the tables above. | **Met.** |
| For both builds: what templates, macros or the adapter supplied, what the model wrote, what an engineer repaired. Files and turns cited, `[unknown]` where unobserved. The smallest repeatable adapter improvement for predictable wiring. | [Attribution of round 5](#attribution-of-round-5): template, skeleton and model split for both builds, with files and turns. No human repair. A narrowest improvement is proposed. | **Met, with recorded unknowns.** The `REQ-007` split and any signature rediscovery are `[unknown]`. The improvement is a proposal, untested. |
| The same frozen checks on a deliberately wrong candidate that still serves CSV: the CSV assertion fails, no verified handoff. Candidate, any difference from Emery's verdict, retries, and human or frontier repair recorded. Neither a repair nor the control counted as success. | Both candidates fail only `csv-owner-retired`. Emery's verdict is `verify-failed`, nothing was published, and Emery's one repair changed nothing. No other repair. | **Met.** One exception is recorded: the first launch's operator error, refused before any model call, then the preregistered command run once with the maintainer's approval. |
| Recipe, results, and equipment and meter boundaries checked in. Wh where metered, failed attempts included. Unknown provider energy `[unknown]`. Hands-on time. Card linked from `evals/cards/README.md`. If blocked, post the failure and next action on the issue. | Equipment and meter boundaries are recorded. No meter was attached, so energy is `[unknown]`. Hands-on time is split into observed and unknown parts. The card is linked from the index. | **Not yet met.** This change is not checked in: it is uncommitted pending review. The maintainer's approval minutes are `[unknown]`. |

These open threads remain:

- finding 2 (invented settings and headers), now [#289](https://github.com/augentic/emery-adapters/issues/289), with rounds 6, 8 and 9 as further evidence (finding 9);
- finding 6 (a drafted no-configuration scenario), now with three runs of evidence;
- finding 7: Emery's verdict on a retirement rests on the verify turn's own commands and reported output, and none of them calls the route;
- finding 13: the amendment gate's CSV clause, which refuses a negative CSV scenario;
- the narrowest adapter improvement in [the attribution](#attribution-of-round-5): a route fixed when a decision and a requirement both spell it, a proposal for the maintainer.

### Where the evidence is

Round 5's evidence is under `target/pilot-262/r5-2026-12-23T08-24-37Z-22704e/` in the operator's `emery-adapters` checkout. It is gitignored, and `make sweep` drops `target/` files that have gone unused for a week.

**The archive copy.** `bundle-262-r5/` in that folder is a sanitised, read-only copy for archiving. It holds the 122 files `MANIFEST.sha256` lists, plus the manifest itself.

- **Integrity:** `MANIFEST.sha256` has SHA-256 `745361ad83284f79c09ff381f48f58a8e8869f6669635bfd8bc8c2160defe6d5`. `shasum -a 256 -c MANIFEST.sha256` checks every listed file.
- **Archive to keep:** `bundle-262-r5-clean.tar`, SHA-256 `d863496affe2e9d59480303ade741937fe7418cc19b8ac16a446889bdaea7a79`. It holds those 123 regular files and nothing else. Every member has owner 0, no owner names and time 0, so the archive is reproducible.
- **Superseded archive:** `bundle-262-r5.tar` was packed earlier and also carries 141 macOS `._` metadata entries.
- **Contents:** the frozen inputs, scripts, preregistration, revision and hash records, every log, the probe and control reports, and the target repositories' refs, logs, candidate records and diffs.
- **Left out:** no key, environment, private home, toolchain or cache. Paths are written `<R>` and `<HOME>`.

The full run folder holds:

- `logs/`, with each command's `.out` and `.err` and `commands.txt` listing every command's arguments and exit code. `build-neg.*` is the refused first launch, and `build-neg-2.*` is the run under the exception.
- `project/`, with the change store and the target repository: `emery/orders` at `6749a43e`, both changes completed.
- `negative/`, with the negative copy: `emery/orders` at `303d9e89`, candidates `cc5cae71` and `c670714c`, and the kept tree `orders.1`. `neg-tree.before.sha256` is its state before the runs.
- `probe/first/`, `probe/amended/`, `probe/neg-cc5cae7/` and `probe/neg-c670714/`, each with the export, build log, component and its hash, `probe.log`, `probe.sha256` and `lock.drift`.
- `prereg-r5.md`, `fill.py`, `fill-1-completed.json`, `amendment.txt`, `gate2.py`, `gate2-result.txt`, `bootstrap.txt`, `artifacts.sha256`, `preflight.sha256`, `store.sha256`, `fixture.sh` and the `equipment` runs;
- `home/`, with the pilot store and toolchain clones, and `p5.py`, the launcher.

Rounds 1 to 4 ran under `.emery/pilot-262/` in an earlier checkout. That folder was later lost, and no copy was found. What remains for those rounds is this card, the #262 round comments and the reproduction on augentic/emery#650.
