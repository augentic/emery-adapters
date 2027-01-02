//! The startup suite: the root package's `tests/start.rs`, one test per scenario of a build whose requirements are all `start`, and the harness booting the package's own compiled component for it.

use std::collections::BTreeSet;
use std::path::Path;

use emery_sdk::target::Marker;
use emery_sdk::{Error, Standing, server_error, write_whole};
use omnia_template::Manifest;

use super::names::{Names, number, snake};
use super::render::RESERVED_TEST_VALUES;
use super::stem::{Act, File, Test, lines_of, scenario_title};
use super::{Work, create};
use crate::layout::{self, ROOT_BUILD, ROOT_SUPPORT, START_TESTS};
use crate::syntax;

pub struct Startup {
    // Whether this build lays the suite: its requirements are all `start`.
    // A suite an earlier build laid is otherwise guarded and left standing.
    pub laying: bool,
    pub package: String,
    pub tests: File,
    pub build_script: File,
    pub support: File,
    pub manifest: File,
    // The root manifest with the harness lines added, where this build adds
    // them; `None` too where the manifest lacks the line they follow.
    harnessed: Option<String>,
    // The tests this build lays: each scenario no held test is marked for.
    pub scenarios: Vec<Test>,
    held_fns: BTreeSet<String>,
    held_keeps: Vec<String>,
}

impl Startup {
    // The suite a build reads, or `None` where it lays none and the tree
    // holds none.
    pub fn plan(work: &Work, root: &Path, laying: bool) -> Result<Option<Self>, Error> {
        let mut tests = File::at(START_TESTS.to_owned());
        tests.read(root)?;
        if !laying && !tests.held {
            return Ok(None);
        }
        let mut build_script = File::at(ROOT_BUILD.to_owned());
        let mut support = File::at(ROOT_SUPPORT.to_owned());
        let mut manifest = File::at(Manifest::PATH.to_owned());
        for file in [&mut build_script, &mut support, &mut manifest] {
            file.read(root)?;
        }

        // what the held suite declares and marks
        let (held_fns, marked, held_keeps) = if tests.held {
            let fns: BTreeSet<String> = syntax::parse(tests.text())
                .map_or_default(|parsed| syntax::Declared::of(&parsed).fns.into_iter().collect());
            let marked: BTreeSet<(String, String)> = syntax::scenario_markers(tests.text())
                .into_iter()
                .map(|(requirement, scenario, _)| (requirement, scenario))
                .collect();
            (fns, marked, syntax::standing_keeps(tests.text(), &work.retired))
        } else {
            (BTreeSet::new(), BTreeSet::new(), Vec::new())
        };

        // one test per scenario no held test is marked for
        let mut scenarios = Vec::new();
        if laying {
            let mut taken = Names::taken(RESERVED_TEST_VALUES.iter().copied());
            taken.extend(held_fns.iter().cloned());
            for requirement in &work.touched {
                let suffix = format!("_{}", number(&requirement.id));
                for scenario in &requirement.scenarios {
                    if marked.contains(&(requirement.id.clone(), scenario.id.clone())) {
                        continue;
                    }
                    let named = format!("{} {}", requirement.id, scenario.id);
                    scenarios.push(Test {
                        name: taken.reserve(&snake(&scenario_title(&scenario.when)), &suffix),
                        id: requirement.id.clone(),
                        subject: requirement.subject.clone(),
                        scenario: scenario.clone(),
                        ignore: format!("{named}: unfilled"),
                        marker: format!("{named}: arrange, act, assert"),
                        act: Act::Boot,
                    });
                }
            }
        }

        // the harness lines, where the manifest holds none of them; one holding
        // some is the manifest check's to report, never a second copy's
        let harnessed = (laying && manifest.held && !layout::names_root_harness(manifest.text()))
            .then(|| layout::with_root_harness(manifest.text()))
            .flatten();

        let mut startup = Self {
            laying,
            package: layout::root_package()?,
            tests,
            build_script,
            support,
            manifest,
            harnessed,
            scenarios,
            held_fns,
            held_keeps,
        };
        if startup.tests.held && !startup.scenarios.is_empty() {
            let next = startup.extend_tests(startup.tests.text());
            startup.tests.extend(next);
        }
        Ok(Some(startup))
    }

    pub fn held_fn(&self, name: &str) -> bool {
        self.held_fns.contains(name)
    }

    // Writes what the suite lacks: the test file, or the tests it adds to a
    // held one, and where this build lays the suite, the harness files and
    // the manifest's harness lines. Answers the paths written.
    pub fn write(&self, root: &Path) -> Result<Vec<String>, Error> {
        let mut written = Vec::new();
        if !self.laying {
            return Ok(written);
        }
        if self.tests.held {
            if self.tests.extended {
                write_whole(root, &self.tests.path, Standing::File, self.tests.text().as_bytes())
                    .map_err(|err| server_error!("writing `{}`: {err}", self.tests.path))?;
                written.push(self.tests.path.clone());
            }
        } else {
            create(root, &self.tests.path, &self.render_tests())?;
            written.push(self.tests.path.clone());
        }
        for (file, text) in [
            (&self.build_script, layout::root_build_script(&self.package)),
            (&self.support, layout::root_test_support(&self.package)),
        ] {
            if !file.held {
                create(root, &file.path, &text)?;
                written.push(file.path.clone());
            }
        }
        if let Some(text) = &self.harnessed {
            write_whole(root, &self.manifest.path, Standing::File, text.as_bytes())
                .map_err(|err| server_error!("writing `{}`: {err}", self.manifest.path))?;
            written.push(self.manifest.path.clone());
        }
        Ok(written)
    }

    // Each file of the suite the tree holds once the scaffold is written,
    // with what a whole write of it keeps and the markers the turn fills.
    pub fn guarded(&self) -> Vec<(&str, Vec<String>, Vec<Marker>)> {
        let mut guarded = vec![(self.tests.path.as_str(), self.test_tokens(), self.markers())];
        for (file, text) in [
            (&self.build_script, layout::root_build_script(&self.package)),
            (&self.support, layout::root_test_support(&self.package)),
        ] {
            if file.held {
                guarded.push((file.path.as_str(), lines_of(file.text()), Vec::new()));
            } else if self.laying {
                guarded.push((file.path.as_str(), lines_of(&text), Vec::new()));
            }
        }
        if self.harnessed.is_some() || layout::holds_root_harness(self.manifest.text()) {
            guarded.push((self.manifest.path.as_str(), lines_of(layout::ROOT_HARNESS), Vec::new()));
        }
        guarded
    }

    // Each requirement id and test name the file holds once written, which
    // the check looks a scenario up by.
    fn test_tokens(&self) -> Vec<String> {
        let mut tokens = self.held_keeps.clone();
        if self.tests.laid() {
            tokens.extend(
                self.scenarios
                    .iter()
                    .flat_map(|test| [test.id.clone(), format!("fn {}", test.name)]),
            );
        }
        tokens
    }

    // Each laid test's block under its `#[ignore]` text and under its marker
    // text, so either names the block.
    fn markers(&self) -> Vec<Marker> {
        if !self.tests.laid() {
            return Vec::new();
        }
        self.scenarios
            .iter()
            .flat_map(|test| {
                let block = test.block(None);
                [Marker::new(&test.ignore, block.clone()), Marker::new(&test.marker, block)]
            })
            .collect()
    }

    // Whether the build lays or extends the test file.
    pub const fn lays_tests(&self) -> bool {
        self.laying && self.tests.laid()
    }

    pub const fn harness_origin(&self) -> &'static str {
        if self.build_script.held && self.support.held { "held" } else { "scaffolded" }
    }

    // How the root manifest came to hold the harness lines, and what the turn
    // does with them.
    pub fn manifest_origin(&self) -> &'static str {
        if self.harnessed.is_some() {
            "added; leave them as they stand"
        } else if layout::holds_root_harness(self.manifest.text()) {
            "held; leave them as they stand"
        } else if layout::names_root_harness(self.manifest.text()) {
            "not added, since the manifest holds some of them in another form; put them back \
             whole where the check's finding spells them"
        } else {
            "not added, since the manifest lacks that line"
        }
    }
}
