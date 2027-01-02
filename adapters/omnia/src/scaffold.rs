//! Scaffolds a build's skeleton before its turn: each stem's crate, its part, its tests, and its lines in every list.

mod brief;
mod entry_point;
mod gate;
mod lists;
mod names;
mod reference;
mod render;
mod settings;
mod startup;
mod stem;
mod work;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use emery_sdk::spec::{Requirement, Specification};
use emery_sdk::target::{Guarded, Marker};
use emery_sdk::{Error, Route, Standing, push_unique, server_error, unique, write_whole};

use self::entry_point::EntryPoints;
use self::lists::{Lists, Placement, Topics};
pub use self::reference::{Gate, Inbound, Wire, cited, registration, sentences, texts_of};
use self::reference::{Homes, Idiom, Role, Rules};
use self::startup::Startup;
use self::stem::{Kind, Stem, lines_of};
pub use self::work::Work;
use crate::{layout, syntax};

// A build's skeleton as read against the tree and not yet written: each
// stem's files, held or to scaffold, and each line placed in its list.
pub struct Plan {
    stems: Vec<Stem>,
    start: Vec<String>,
    // The root package's startup suite, where the build lays it or the tree
    // holds it.
    startup: Option<Startup>,
    relaid: Vec<Relaid>,
    existing: BTreeSet<String>,
    lists: Lists,
    roles: BTreeSet<Role>,
    idioms: BTreeSet<Idiom>,
    // Each stem's wire, where the design says its inbound payload is no
    // JSON.
    wires: BTreeMap<String, Wire>,
    inbound: Option<Inbound>,
    // The stems the inbound stream holds to a registration whose crate
    // already registers a topic.
    consumed: BTreeSet<String>,
    // The gate the design's rules spell, whether or not a route of the
    // build falls under it.
    gate: Option<Gate>,
    rules: Rules,
    exports: Vec<Export>,
    skips: Vec<Skip>,
}

impl Plan {
    fn wire(&self, stem: &str) -> Option<Wire> {
        self.wires.get(stem).copied()
    }

    fn shared_wire<'s>(&self, stems: impl IntoIterator<Item = &'s str>) -> Option<Wire> {
        let mut wires = stems.into_iter().map(|stem| self.wire(stem));
        let first = wires.next()?;
        wires.all(|wire| wire == first).then_some(first).flatten()
    }

    // Writes each stem's files the tree lacks and adds each placed line to
    // its list, every list written once with its lines in order.
    pub fn write(mut self, root: &Path) -> Result<Scaffold, Error> {
        let mut written = Vec::new();
        for stem in &self.stems {
            for kind in Kind::ALL {
                let Some(file) = stem.file(kind) else { continue };
                if !file.held {
                    create(root, &file.path, &stem.render(kind))?;
                    written.push(file.path.clone());
                } else if file.extended
                    && let Some(text) = stem.text(kind)
                {
                    write_whole(root, &file.path, Standing::File, text.as_bytes())
                        .map_err(|err| server_error!("writing `{}`: {err}", file.path))?;
                    written.push(file.path.clone());
                }
            }
        }

        let mut touched: Vec<&str> = Vec::new();
        for line in self.stems.iter().flat_map(|stem| &stem.lines) {
            if line.placement == Placement::Add && self.lists.add(line) {
                push_unique(&mut touched, &line.path);
            }
        }
        for path in touched {
            let Some(text) = self.lists.get(path) else { continue };
            write_whole(root, path, Standing::File, text.as_bytes())
                .map_err(|err| server_error!("writing `{path}`: {err}"))?;
            written.push(path.to_owned());
        }
        if let Some(startup) = &self.startup {
            written.extend(startup.write(root)?);
        }
        let listing = layout::listing(root)?;
        Ok(Scaffold {
            plan: self,
            written,
            listing,
        })
    }
}

// Creates the file the plan found absent, its directories made one at a
// time and no link followed.
fn create(root: &Path, path: &str, text: &str) -> Result<(), Error> {
    write_whole(root, path, Standing::Absent, text.as_bytes())
        .map_err(|err| server_error!("creating `{path}`: {err}"))
}

// The gate's function as the build reaches it: the module holding it and
// each handler of the build that calls it first.
pub struct Gatekeeper<'a> {
    pub file: &'a str,
    pub callers: Vec<Caller<'a>>,
}

pub struct Caller<'a> {
    pub path: &'a str,
    pub handler: &'a str,
}

// A requirement of the build whose statement says the message it handles
// produces no events, under the stem whose crate handles it.
pub struct Skip {
    pub stem: String,
    pub id: String,
    pub subject: String,
}

// A build's skeleton as written, which the turn fills and the check holds
// the tree to.
pub struct Scaffold {
    plan: Plan,
    written: Vec<String>,
    listing: BTreeSet<String>,
}

impl Scaffold {
    pub fn plan(work: &Work, root: &Path) -> Result<Plan, Error> {
        let existing: BTreeSet<String> = layout::crates(root)?.into_iter().collect();
        let mut topics = Topics::read(root)?;
        let idioms = reference::idioms(work);
        let roles = reference::roles(work);
        let route_rules = Rules::read(work);
        let Sorted {
            plans,
            start,
            relaid,
            skips,
        } = Sorted::of(work);
        let homes: Homes = work
            .touched
            .iter()
            .map(|requirement| {
                let home = relaid
                    .iter()
                    .find(|relaid| relaid.id == requirement.id)
                    .map_or_else(|| stem_of(requirement).to_owned(), |relaid| relaid.stem.clone());
                (requirement.id.as_str(), home)
            })
            .collect();
        let wires = reference::wires(work, &homes);
        let inbound = reference::inbound(work, &homes);

        // a build whose requirements, kept ones among them, are all `start`
        // with no stem to own them lays the root package's startup suite,
        // where a scenario states a test
        let startup_only = work.touched.iter().any(|requirement| !requirement.scenarios.is_empty())
            && work.touched.iter().all(|requirement| layout::is_start_stem(stem_of(requirement)))
            && plans.is_empty()
            && relaid.is_empty()
            && !existing.iter().any(|dir| layout::is_stem_crate(dir));
        let startup = Startup::plan(work, root, startup_only)?;

        let mut lists = Lists::default();
        let mut stems = Vec::new();
        for plan in plans {
            let mut stem = plan.stem;
            stem.read(root, &plan.requirements)?;
            stem.plan(&plan.requirements, &work.entry_points, &mut topics);
            stems.push(stem);
        }
        let gate = route_rules.gate();
        if let Some(gate) = &gate {
            resolve_gate(root, &existing, gate, &mut stems)?;
        }
        for stem in &mut stems {
            stem.extend(&work.retired);
            stem.place_lines(root, &mut lists)?;
        }
        let exports =
            if stems.iter().any(|stem| !stem.handlers.is_empty()) && !route_rules.is_empty() {
                exports(root, &existing, &stems)?
            } else {
                Vec::new()
            };
        let consumed = match &inbound {
            Some(inbound) => consumed(root, inbound)?,
            None => BTreeSet::new(),
        };
        Ok(Plan {
            stems,
            start,
            startup,
            relaid,
            existing,
            lists,
            roles,
            idioms,
            wires,
            inbound,
            consumed,
            gate,
            rules: route_rules,
            exports,
            skips,
        })
    }

    // Every file the scaffold wrote and every list it added a line to.
    pub fn written(&self) -> &[String] {
        &self.written
    }

    // Every scaffolded or held file and every anchored list, sorted by path,
    // with the tokens a whole write must keep and any markers to fill.
    fn guarded(&self) -> Vec<Guarded> {
        let mut keeps: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let mut markers: BTreeMap<&str, Vec<Marker>> = BTreeMap::new();
        for stem in &self.plan.stems {
            for kind in Kind::ALL {
                let Some(file) = stem.file(kind) else { continue };
                keeps.entry(&file.path).or_default().extend(stem.keeps(kind));
                markers.entry(&file.path).or_default().extend(stem.markers(kind));
            }
            for line in stem.lines.iter().filter(|line| line.placement != Placement::Unanchored) {
                let tokens =
                    self.plan.lists.get(&line.path).map_or_else(|| lines_of(&line.text), lines_of);
                keeps.entry(&line.path).or_default().extend(tokens);
            }
        }
        for (path, tokens, laid) in self.plan.startup.iter().flat_map(Startup::guarded) {
            keeps.entry(path).or_default().extend(tokens);
            markers.entry(path).or_default().extend(laid);
        }
        keeps
            .into_iter()
            .map(|(path, tokens)| {
                Guarded::new(path, unique(tokens))
                    .with_markers(markers.remove(path).unwrap_or_default())
            })
            .collect()
    }

    // The files of the tree once the skeleton was written, which the check
    // holds the tree to: a file beyond them outside the build's crates is a
    // stray.
    pub const fn listing(&self) -> &BTreeSet<String> {
        &self.listing
    }

    pub fn stems(&self) -> impl Iterator<Item = &str> {
        self.plan.stems.iter().map(Stem::name)
    }

    pub const fn existing(&self) -> &BTreeSet<String> {
        &self.plan.existing
    }

    // The wire format the design says `stem`'s inbound stream carries,
    // where it is no JSON.
    pub fn wire(&self, stem: &str) -> Option<Wire> {
        self.plan.wire(stem)
    }

    // The one wire every stem of `stems` carries, where they agree on one.
    pub fn shared_wire<'s>(&self, stems: impl IntoIterator<Item = &'s str>) -> Option<Wire> {
        self.plan.shared_wire(stems)
    }

    // The inbound stream the design lists for the build's requirements,
    // where it lists one.
    pub const fn inbound(&self) -> Option<&Inbound> {
        self.plan.inbound.as_ref()
    }

    // The design's prefix applies even when the builder chooses the route.
    pub fn gates(&self, path: &str) -> bool {
        self.plan.gate.as_ref().is_some_and(|gate| gate.under(path))
    }

    // The gate the build's handlers under its prefix call, where the design
    // spells one and the laid code calls it.
    pub fn gatekeeper(&self) -> Option<Gatekeeper<'_>> {
        let mut callers = Vec::new();
        let mut file = None;
        for stem in &self.plan.stems {
            let Some(gating) = stem.gating.as_ref().filter(|gating| gating.calls()) else {
                continue;
            };
            file.get_or_insert(gating.file.as_str());
            callers.extend(stem.handlers.iter().filter(|handler| handler.gated).map(|handler| {
                Caller {
                    path: &stem.module.path,
                    handler: &handler.name,
                }
            }));
        }
        Some(Gatekeeper { file: file?, callers })
    }

    // The requirements of the build whose statements say the message
    // produces no events.
    pub fn skips(&self) -> &[Skip] {
        &self.plan.skips
    }

    // Whether the build lays a consumer under `stem`.
    pub fn consumes(&self, stem: &str) -> bool {
        self.plan.stems.iter().any(|laid| laid.name() == stem && !laid.consumers.is_empty())
    }

    pub fn expected_tests(&self) -> impl Iterator<Item = ExpectedTest<'_>> {
        let stems = self
            .plan
            .stems
            .iter()
            .filter_map(|stem| stem.tests.as_ref().map(|file| (&stem.scenarios, file)));
        let startup = self.plan.startup.iter().map(|startup| (&startup.scenarios, &startup.tests));
        stems.chain(startup).flat_map(|(scenarios, file)| {
            scenarios.iter().map(move |test| ExpectedTest {
                path: &file.path,
                id: &test.id,
                scenario: &test.scenario.id,
                test: &test.name,
            })
        })
    }
}

// The requirements the build lays, sorted to their stems.
struct Sorted<'s> {
    plans: Vec<StemPlan<'s>>,
    start: Vec<String>,
    relaid: Vec<Relaid>,
    skips: Vec<Skip>,
}

impl<'s> Sorted<'s> {
    // Each requirement to its stem, `start` set aside unless the route a
    // contract fixes for it names the resource whose crate serves it.
    fn of(work: &'s Work) -> Self {
        let mut plans: Vec<StemPlan> = Vec::new();
        let mut start = Vec::new();
        let mut relaid = Vec::new();
        let mut skips = Vec::new();
        for requirement in work.laid() {
            let own = stem_of(requirement);
            let name = if layout::is_start_stem(own) {
                let Some((route, stem)) = relaid_under(&work.entry_points, requirement) else {
                    start.push(requirement.id.clone());
                    continue;
                };
                relaid.push(Relaid {
                    id: requirement.id.clone(),
                    route: route.to_string(),
                    stem: stem.clone(),
                });
                stem
            } else {
                own.to_owned()
            };
            if reference::skips(requirement) {
                skips.push(Skip {
                    stem: name.clone(),
                    id: requirement.id.clone(),
                    subject: requirement.subject.clone(),
                });
            }
            match plans.iter_mut().find(|plan| plan.stem.name() == name) {
                Some(plan) => plan.requirements.push(requirement),
                None => plans.push(StemPlan {
                    stem: Stem::new(&name),
                    requirements: vec![requirement],
                }),
            }
        }
        Self {
            plans,
            start,
            relaid,
            skips,
        }
    }
}

// One stem's share of the build before its files are planned.
struct StemPlan<'s> {
    stem: Stem,
    requirements: Vec<&'s Requirement>,
}

// The stem a requirement leads with: its subject's first segment.
pub fn stem_of(requirement: &Requirement) -> &str {
    requirement.subject.split('.').next().unwrap_or(&requirement.subject)
}

// The route a contract fixes for a `start` requirement and the stem its
// resource names, where that is no `start` stem: the crate the requirement
// is laid under.
fn relaid_under<'e>(
    entry_points: &'e EntryPoints, requirement: &Requirement,
) -> Option<(&'e Route, String)> {
    entry_points
        .route(requirement)
        .and_then(|route| Some((route, entry_point::resource(route)?)))
        .filter(|(_, stem)| !layout::is_start_stem(stem))
}

// The ids of the `start` requirements of `specification` no contracted route
// relays under a stem: those whose tests the startup suite holds.
pub fn unrouted_start(specification: &Specification) -> BTreeSet<String> {
    let entry_points = EntryPoints::of(&specification.contracts, &specification.requirements);
    specification
        .requirements
        .iter()
        .filter(|requirement| layout::is_start_stem(stem_of(requirement)))
        .filter(|requirement| relaid_under(&entry_points, requirement).is_none())
        .map(|requirement| requirement.id.clone())
        .collect()
}

// A `start` requirement laid under the crate of its route's resource.
struct Relaid {
    id: String,
    route: String,
    stem: String,
}

// Resolves the gate for every stem with a handler under its prefix: the
// one the tree holds, else the one the first such stem lays, read once and
// handed to each stem.
fn resolve_gate(
    root: &Path, existing: &BTreeSet<String>, gate: &Gate, stems: &mut [Stem],
) -> Result<(), Error> {
    let own: Vec<String> = stems.iter().map(|stem| stem.module.path.clone()).collect();
    let found = gate::Found::scan(root, existing, &own)?;
    let first = stems
        .iter()
        .find(|stem| stem.under(gate))
        .map(|stem| gate::Laying::new(stem.dir(), &stem.part, &stem.module.path));
    let gated = gate::Gated {
        gate,
        found: found.as_ref(),
        first: first.as_ref(),
    };
    for stem in stems.iter_mut() {
        stem.gate(&gated);
    }
    Ok(())
}

// How many exported functions of other stems the brief lists.
const MAX_EXPORTS: usize = 24;

// A `pub fn` a stem already in the tree exports, which a build of another
// stem calls rather than writing again.
struct Export {
    // The function's path from the crate root, `customers::customers::authenticate`.
    path: String,
    file: String,
    line: usize,
    signature: String,
    doc: Option<String>,
}

// The `pub fn`s exported by stem crates already in the tree, in crate and
// path order up to `MAX_EXPORTS`. Stems the build lays and files `syn`
// refuses are skipped.
fn exports(root: &Path, existing: &BTreeSet<String>, stems: &[Stem]) -> Result<Vec<Export>, Error> {
    let mut exports = Vec::new();
    for dir in existing.iter().filter(|dir| layout::is_stem_crate(dir)) {
        if stems.iter().any(|stem| stem.dir() == dir.as_str()) {
            continue;
        }
        let crate_ident = layout::StemCrate::from_dir(dir).ident;
        for source in layout::sources(&root.join("crates").join(dir).join("src"))? {
            let Some(module) = source.file_stem().and_then(|name| name.to_str()) else { continue };
            if module == "lib" {
                continue;
            }
            let text = layout::read(&source)?;
            let Ok(file) = syntax::parse(&text) else { continue };
            let relative = layout::relative(root, &source);
            for exported in syntax::exported_fns(&file) {
                if exported.name == "handlers" {
                    continue;
                }
                exports.push(Export {
                    path: format!("{crate_ident}::{module}::{}", exported.name),
                    file: relative.clone(),
                    line: exported.from,
                    signature: exported.signature(&text),
                    doc: exported.doc,
                });
                if exports.len() == MAX_EXPORTS {
                    return Ok(exports);
                }
            }
        }
    }
    Ok(exports)
}

// Stems the inbound stream binds whose crate already registers a topic.
// Files `syn` refuses register nothing.
fn consumed(root: &Path, inbound: &Inbound) -> Result<BTreeSet<String>, Error> {
    let mut consumed = BTreeSet::new();
    for stem in &inbound.stems {
        let sources = root.join("crates").join(layout::crate_dir(stem)).join("src");
        for source in layout::sources(&sources)? {
            let text = layout::read(&source)?;
            if syntax::parse(&text).is_ok_and(|file| syntax::registers_topic(&file)) {
                consumed.insert(stem.to_owned());
                break;
            }
        }
    }
    Ok(consumed)
}

// What a check reads of one scenario the scaffold wrote a test for.
pub struct ExpectedTest<'a> {
    pub path: &'a str,
    pub id: &'a str,
    pub scenario: &'a str,
    pub test: &'a str,
}
