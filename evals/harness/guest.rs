//! The manifests the reference oracle harnesses boot the built guest under.
//!
//! The guest reaches the packages an omnia guest imports for its handlers and
//! the one upstream host the harness doubles. A fixture harness also reaches
//! the identity it scripts. The guest reaches no host variable, no mount, no
//! other guest, and no package beyond those listed.

use omnia::{Grants, GuestEntry, Manifest, SourceSpec};

pub const BASE_URL: &str = "http://api.test";

const UPSTREAM_HOST: &str = "api.test";

// What an omnia guest imports for its handlers and the doubles serve; an
// import of types alone needs no entry.
const INTERFACES: [&str; 9] = [
    "wasi:cli",
    "wasi:clocks",
    "wasi:http",
    "wasi:random",
    "omnia:config",
    "omnia:keyvalue",
    "omnia:messaging",
    "omnia:otel",
    "omnia:sql",
];

// A fixture harness scripts the caller's identity as well.
const FIXTURE_INTERFACES: [&str; 1] = ["omnia:identity"];

pub fn scenarios(guest: SourceSpec) -> Manifest {
    manifest(guest, &[])
}

pub fn fixtures(guest: SourceSpec) -> Manifest {
    manifest(guest, &FIXTURE_INTERFACES)
}

fn manifest(guest: SourceSpec, extra: &[&str]) -> Manifest {
    let interfaces = INTERFACES.iter().chain(extra).copied();
    let grants = Grants::none().interfaces(interfaces).hosts([UPSTREAM_HOST]);
    Manifest::default().guest(GuestEntry::new("guest", guest).grants(grants))
}
