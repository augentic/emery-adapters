//! A stem's files in the tree, whether held, scaffolded, or extended, and the lines whole writes keep.

use std::path::Path;

use emery_sdk::{Error, NoFollow, Standing, bad_request, server_error, standing};

use crate::layout::{self, StemCrate};

#[derive(Clone, Copy)]
pub enum Kind {
    Manifest,
    Harness(Harness),
    Entry,
    Module,
    Tests,
}

impl Kind {
    pub const ALL: [Self; 7] = [
        Self::Manifest,
        Self::Harness(Harness::BuildScript),
        Self::Harness(Harness::Guest),
        Self::Entry,
        Self::Module,
        Self::Harness(Harness::TestSupport),
        Self::Tests,
    ];
}

#[derive(Clone, Copy)]
pub enum Harness {
    BuildScript,
    Guest,
    TestSupport,
}

impl Harness {
    pub fn render(self, stem_crate: &StemCrate) -> String {
        match self {
            Self::BuildScript => stem_crate.build_script(),
            Self::Guest => stem_crate.guest(),
            Self::TestSupport => stem_crate.test_support(),
        }
    }
}

// The three fixed component-harness files of a stem crate (`build.rs`,
// `guest.rs`, `tests/support/mod.rs`).
pub struct HarnessFiles {
    build_script: File,
    guest: File,
    test_support: File,
}

impl HarnessFiles {
    pub fn new(root: &str) -> Self {
        Self {
            build_script: File::at(format!("{root}/build.rs")),
            guest: File::at(format!("{root}/guest.rs")),
            test_support: File::at(format!("{root}/tests/support/mod.rs")),
        }
    }

    pub const fn get(&self, harness: Harness) -> &File {
        match harness {
            Harness::BuildScript => &self.build_script,
            Harness::Guest => &self.guest,
            Harness::TestSupport => &self.test_support,
        }
    }

    pub const fn get_mut(&mut self, harness: Harness) -> &mut File {
        match harness {
            Harness::BuildScript => &mut self.build_script,
            Harness::Guest => &mut self.guest,
            Harness::TestSupport => &mut self.test_support,
        }
    }

    pub const fn paths(&self) -> [&str; 3] {
        [self.build_script.path.as_str(), self.guest.path.as_str(), self.test_support.path.as_str()]
    }

    pub const fn origin(&self) -> &str {
        if self.build_script.held && self.guest.held && self.test_support.held {
            "held"
        } else {
            "scaffolded"
        }
    }
}

pub struct File {
    pub path: String,
    pub held: bool,
    pub extended: bool,
    // What the tree holds at the path, where it holds a file.
    text: String,
}

impl File {
    pub const fn at(path: String) -> Self {
        Self {
            path,
            held: false,
            extended: false,
            text: String::new(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    // Reads what stands at the path, following no link on the way. A link or
    // a directory there, or on the way, is refused before any write.
    pub fn read(&mut self, root: &Path) -> Result<(), Error> {
        self.held = match standing(root, &self.path) {
            Ok(Standing::File) => {
                self.text = layout::read(&root.join(&self.path))?;
                true
            }
            Ok(Standing::Absent) => false,
            Err(NoFollow::Io { path, source }) => {
                return Err(server_error!("reading `{path}`: {source}"));
            }
            Err(err) => {
                return Err(bad_request!(
                    "`{}` {err}, where the build's scaffold writes a file",
                    self.path
                ));
            }
        };
        Ok(())
    }

    // Where the file came from, as the brief names it.
    pub const fn origin(&self) -> &str {
        if self.extended {
            "held, extended"
        } else if self.held {
            "held"
        } else {
            "scaffolded"
        }
    }

    // Whether the scaffold laid this build's items into the file: a fresh
    // file it created, or a held one it extended in place.
    pub const fn laid(&self) -> bool {
        !self.held || self.extended
    }

    pub fn extend(&mut self, next: String) {
        if next != self.text {
            self.text = next;
            self.extended = true;
        }
    }
}

// Every non-blank line of `text`, trimmed, as the tokens a whole write of a
// list or a fixed file must keep.
pub fn lines_of(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|line| !line.is_empty()).map(ToOwned::to_owned).collect()
}
