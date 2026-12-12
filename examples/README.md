# Adapter Examples

Sample `emery.toml` configurations for running the first-party source and target adapters in this workspace against a sibling [`emery`](https://github.com/augentic/emery) checkout.

Run all commands from the `emery-adapters` repository root (which `emery` mounts as `.`). Every `specify` proposes for a target, so each configuration names one, a new target of its own name.

## Configurations

| Config | Adapters | Fixture / Input |
| --- | --- | --- |
| [`emery.toml`](emery.toml) | `emery:typescript`, `emery:omnia` | `evals/cases/train/fixture/` |
| [`typescript/emery.toml`](typescript/emery.toml) | `emery:typescript`, `emery:node` | `evals/cases/train/fixture/` |
| [`python/emery.toml`](python/emery.toml) | `emery:python`, `emery:node` | `evals/cases/fastapi-routers/fixture/` |
| [`documentation/emery.toml`](documentation/emery.toml) | `emery:documentation`, `emery:node` | [`documentation/docs/orders-api.md`](documentation/docs/orders-api.md) |
| [`intent/emery.toml`](intent/emery.toml) | `emery:intent`, `emery:node` | Inline `description` |
| [`amend/emery.toml`](amend/emery.toml) | `emery:typescript` (`scope = "whole"`), `emery:omnia` | `evals/cases/orders/fixture/` |

## Prerequisites and setup

Requires a sibling `../emery` checkout, [`cursor-sdk-bridge`](https://github.com/cursor/sdk-bridge) on `PATH`, and `CURSOR_API_KEY` in `.env` or the environment (see [Your first specification and build](https://github.com/augentic/emery/blob/main/docs/tutorials/quickstart.md#prerequisites)).

Build the workspace's `wasm32-wasip3` components and copy them into `~/.emery/adapters`:

```bash
cargo build --workspace --target wasm32-wasip3 --release

version="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)"
mkdir -p ~/.emery/adapters
for wasm in target/wasm32-wasip3/release/emery_*.wasm; do
  cp "$wasm" ~/.emery/adapters/"$(basename "$wasm" .wasm)@${version}.wasm"
done

set -a; source .env; set +a
```

## Specify and build

```bash
# Extract claims and stage a proposal for the target `omnia` (swap --config for any file in the table above)
cargo run --manifest-path ../emery/Cargo.toml -- specify -v --config examples/emery.toml
cargo run --manifest-path ../emery/Cargo.toml -- show amendment --config examples/emery.toml

# Build the proposal through emery:omnia and verify the candidate it commits
cargo run --manifest-path ../emery/Cargo.toml -- build -v --config examples/emery.toml
```

The target names no `repository`, so it is new: `specify` starts the repository Emery keeps at `.emery/vcs/repos/omnia` with a first commit, and `build` initialises a working copy of it beneath `.emery/vcs/worktrees/`, commits the candidate, and verifies a clean copy of it. The build envelope names the candidate and the checks the verdict carried. A passing verdict publishes the candidate to `emery/omnia` in that repository and removes the working copies. A failed verification publishes nothing and names the candidate and any working copy it leaves for inspection.

## Retire by scope

[`amend/emery.toml`](amend/emery.toml) pairs `emery:typescript` (`scope = "whole"`) over `evals/cases/orders/fixture/` with `emery:omnia`. Against a target that already holds a pair, a whole-scope source retires each standing requirement under a stem it covers that it no longer states:

```bash
# Propose for the target `orders`; a new target's proposal adds every requirement
cargo run --manifest-path ../emery/Cargo.toml -- specify -v --config examples/amend/emery.toml
cargo run --manifest-path ../emery/Cargo.toml -- show amendment --config examples/amend/emery.toml
```

Retirement needs a pair on the target's result branch, which a passing `build` publishes. Until `emery build --config examples/amend/emery.toml` publishes one, the target is new: its proposal holds additions alone and `scope = "whole"` is ignored. See [Retiring requirements by scope](https://github.com/augentic/emery/blob/main/docs/how-to/retire-requirements.md).

## Further reading

- **Graded live evaluation harness:** [`evals/README.md`](../evals/README.md)
- **Emery documentation:** [`docs/index.md`](https://github.com/augentic/emery/blob/main/docs/index.md) ([Tutorials](https://github.com/augentic/emery/blob/main/docs/tutorials/quickstart.md), [Retiring requirements by scope](https://github.com/augentic/emery/blob/main/docs/how-to/retire-requirements.md), [Authoring and debugging adapters](https://github.com/augentic/emery/blob/main/docs/how-to/author-an-adapter.md), [Deployment profiles](https://github.com/augentic/emery/blob/main/docs/reference/deployment-profiles.md))
