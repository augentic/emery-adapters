//! Compiles this package to a `wasm32-wasip3` component for `tests/start.rs`
//! and generates `gen.rs` with its path constant (`<guest_const>`) for the
//! suite to `include!`.
//!
//! The nested build compiles this same package for `wasm32`, running this
//! script again; `Components` is a no-op under that target, so the recursion
//! stops there.

fn main() {
    omnia_test::build::Components::in_workspace(".")
        .packages(["<package>"])
        .group("<group>")
        // `Cargo.lock` is outside the dep-info the nested build emits.
        .track(["Cargo.lock"])
        .build()
        .write_gen("gen.rs");
}
