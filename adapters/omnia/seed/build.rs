//! Compiles `guest.rs`, the stem's handlers as one component, to
//! `wasm32-wasip3` for the suites under `tests/`, and generates `gen.rs`
//! with its path constant (`<guest_const>`) for them to `include!`.

fn main() {
    omnia_test::build::Components::in_workspace("../..")
        .package("<package>")
        .examples(["<package>-guest"])
        // `Cargo.lock` is outside the dep-info the nested build emits.
        .track(["Cargo.lock"])
        .build()
        .write_gen("gen.rs");
}
