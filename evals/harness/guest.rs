//! The manifest the reference oracle harnesses boot the built guest under.
//!
//! The guest reaches:
//! - the WASI interfaces an omnia guest imports;
//! - the omnia interfaces it imports for its handlers, which the harness serves
//!   in memory or with scripted doubles (the identity and the websocket among
//!   them);
//! - the one upstream host the harness's scripted HTTP double answers.
//!
//! It reaches no host variable, no mount, no other guest, and no package
//! beyond those listed.

use omnia::{Grants, GuestEntry, Manifest, SourceSpec};

pub const BASE_URL: &str = "http://api.test";

const UPSTREAM_HOST: &str = "api.test";

// The WASI interfaces an omnia guest imports, then the omnia interfaces the
// harness serves; an import of types alone needs no entry.
const INTERFACES: [&str; 11] = [
    "wasi:cli",
    "wasi:clocks",
    "wasi:http",
    "wasi:random",
    "omnia:config",
    "omnia:identity",
    "omnia:keyvalue",
    "omnia:messaging",
    "omnia:otel",
    "omnia:sql",
    "omnia:websocket",
];

pub fn manifest(guest: SourceSpec) -> Manifest {
    let grants = Grants::none().interfaces(INTERFACES).hosts([UPSTREAM_HOST]);
    Manifest::default().guest(GuestEntry::new("guest", guest).grants(grants))
}
