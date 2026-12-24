//! A strict scripted stand-in for the host's `emery:toolchain` runner.
//!
//! A suite scripts each command a call runs, in order, as its argv and the
//! exit it answers, then reads back what ran. A command out of order, or
//! beyond the script, is refused as the host refuses one it does not admit
//! and recorded, so [`Toolchain::assert_exhausted`] fails the scenario.

use std::collections::VecDeque;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use emery_toolchain_host::runner::{self, Command, Error, Exit};
use omnia::wasmtime::component::{Accessor, HasData, Linker};
use omnia::{Backends, Host, StoreCtx};

// The script the deployment's stand-in serves. A runtime links a host by
// type alone, so the one a scenario installs is process-wide; nextest runs
// each test in its own process.
static INSTALLED: Mutex<Option<Toolchain>> = Mutex::new(None);

/// One command a call ran, as the host received it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    /// The program and its arguments.
    pub argv: Vec<String>,
    /// How long it was given, in milliseconds.
    pub timeout_ms: u32,
    /// The worker grant it ran under: egress, read roots, and variables.
    pub grant: (Vec<String>, Vec<String>, Vec<(String, String)>),
}

/// The commands a scenario expects, each with the exit it answers.
#[derive(Clone, Debug, Default)]
pub struct Toolchain {
    inner: Arc<Mutex<Script>>,
}

#[derive(Debug, Default)]
struct Script {
    expected: VecDeque<(Vec<String>, Result<Exit, String>)>,
    ran: Vec<Ran>,
    unscripted: Vec<String>,
}

impl Toolchain {
    /// A script expecting no command.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Expects `argv` next, answering `exit`.
    #[must_use]
    pub fn answering(self, argv: &[&str], exit: Exit) -> Self {
        self.script().expected.push_back((owned(argv), Ok(exit)));
        self
    }

    /// Expects `argv` next, refusing it as the host refuses with `denied`.
    #[must_use]
    pub fn refusing(self, argv: &[&str], why: &str) -> Self {
        self.script().expected.push_back((owned(argv), Err(why.to_owned())));
        self
    }

    /// Expects `next`'s commands after this script's, in order.
    #[must_use]
    pub fn chain(self, next: &Self) -> Self {
        let expected: Vec<_> = next.script().expected.drain(..).collect();
        self.script().expected.extend(expected);
        self
    }

    /// Serves this script to the next deployment the scenario boots.
    pub fn install(&self) {
        *INSTALLED.lock().unwrap_or_else(PoisonError::into_inner) = Some(self.clone());
    }

    /// Every command a call ran, in order.
    #[must_use]
    pub fn ran(&self) -> Vec<Ran> {
        self.script().ran.clone()
    }

    /// The argv of every command a call ran, in order.
    #[must_use]
    pub fn argvs(&self) -> Vec<Vec<String>> {
        self.ran().into_iter().map(|ran| ran.argv).collect()
    }

    /// Panics unless every scripted command ran, in order, and nothing else did.
    pub fn assert_exhausted(&self) {
        let (unscripted, left) = {
            let script = self.script();
            let left: Vec<Vec<String>> =
                script.expected.iter().map(|(argv, _)| argv.clone()).collect();
            (script.unscripted.clone(), left)
        };
        assert!(unscripted.is_empty(), "commands the script did not expect ran: {unscripted:#?}");
        assert!(left.is_empty(), "scripted commands never ran: {left:#?}");
    }

    fn script(&self) -> MutexGuard<'_, Script> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self, command: &Command) -> Result<Exit, Error> {
        let argv: Vec<String> =
            std::iter::once(command.program.clone()).chain(command.args.iter().cloned()).collect();
        let ran = Ran {
            argv: argv.clone(),
            timeout_ms: command.timeout_ms,
            grant: (
                command.grant.egress.clone(),
                command.grant.read.clone(),
                command.grant.env.clone(),
            ),
        };
        let mut script = self.script();
        script.ran.push(ran);
        let answer = match script.expected.front() {
            Some((expected, _)) if same(expected, &argv) => {
                script.expected.pop_front().map(|(_, answer)| answer.map_err(Error::Denied))
            }
            next => {
                let expected = next.map(|(expected, _)| expected.join(" "));
                let unscripted =
                    format!("`{}`, where the script expected {expected:?}", argv.join(" "));
                script.unscripted.push(unscripted.clone());
                Some(Err(Error::Invalid(format!("unscripted: {unscripted}"))))
            }
        };
        drop(script);
        answer.unwrap_or_else(|| Err(Error::Invalid("the script emptied".to_owned())))
    }
}

/// The `omnia` verification's loop before any test file alone, in order.
pub const OMNIA_LINT: [&str; 8] =
    ["env", "cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"];
/// The workspace's test run.
pub const OMNIA_TEST: [&str; 4] = ["env", "cargo", "test", "--workspace"];
/// The guest build.
pub const OMNIA_GUEST: [&str; 5] = ["env", "cargo", "build", "--target", "wasm32-wasip3"];
/// The probe for a nightly formatter.
pub const OMNIA_NIGHTLY: [&str; 6] = ["env", "rustup", "run", "nightly", "rustfmt", "--version"];

/// The `node` verification's install, compile, and test run, in order.
pub const NODE_INSTALL: [&str; 3] = ["env", "npm", "install"];
/// The compile.
pub const NODE_COMPILE: [&str; 4] = ["env", "npx", "tsc", "--noEmit"];
/// The test run.
pub const NODE_TEST: [&str; 3] = ["env", "npm", "test"];

impl Toolchain {
    /// The `omnia` loop passing, with no nightly formatter installed.
    #[must_use]
    pub fn omnia_loop() -> Self {
        Self::new()
            .answering(&OMNIA_LINT, exit(0, "", ""))
            .answering(&OMNIA_TEST, exit(0, "", ""))
            .answering(&OMNIA_GUEST, exit(0, "", ""))
            .answering(&OMNIA_NIGHTLY, exit(1, "", "error: toolchain 'nightly' is not installed"))
    }

    /// Expects the run of `package`'s test file `target` alone, reporting each of `tests` `ok`.
    #[must_use]
    pub fn test_file(self, package: &str, target: &str, tests: &[&str]) -> Self {
        let lines: Vec<String> = tests.iter().map(|name| format!("test {name} ... ok")).collect();
        self.answering(
            &["env", "cargo", "test", "-p", package, "--test", target],
            exit(0, &lines.join("\n"), ""),
        )
    }

    /// The `node` loop passing, its test run reporting each of `titles` `ok`.
    #[must_use]
    pub fn node_loop(titles: &[&str]) -> Self {
        let lines: Vec<String> =
            (1..).zip(titles).map(|(number, title)| format!("ok {number} - {title}")).collect();
        Self::new()
            .answering(&NODE_INSTALL, exit(0, "", ""))
            .answering(&NODE_COMPILE, exit(0, "", ""))
            .answering(&NODE_TEST, exit(0, &lines.join("\n"), ""))
    }
}

/// An exit with `code` and the two streams.
#[must_use]
pub fn exit(code: i32, stdout: &str, stderr: &str) -> Exit {
    Exit {
        code: Some(code),
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        truncated: false,
    }
}

/// `exit` with each stream cut to its tail, as the host reports a long run.
#[must_use]
pub fn truncated(exit: Exit) -> Exit {
    Exit {
        truncated: true,
        ..exit
    }
}

// Whether two argvs match word for word, a word that is a JSON object
// matching by its value: the guest and the suite may order its keys apart.
fn same(expected: &[String], argv: &[String]) -> bool {
    let object = |word: &str| {
        serde_json::from_str::<serde_json::Value>(word).ok().filter(serde_json::Value::is_object)
    };
    expected.len() == argv.len()
        && expected.iter().zip(argv).all(|(expected, word)| {
            expected == word || object(expected).is_some_and(|value| object(word) == Some(value))
        })
}

fn owned(argv: &[&str]) -> Vec<String> {
    argv.iter().map(|&word| word.to_owned()).collect()
}

/// The host linking the installed [`Toolchain`] as `emery:toolchain`.
pub struct Scripted;

struct Data<B>(PhantomData<fn() -> B>);

struct View;

impl<B: Backends> HasData for Data<B> {
    type Data<'a> = View;
}

impl runner::Host for View {}

impl<B: Backends> Host<B> for Scripted {
    fn packages() -> &'static [&'static str] {
        &["emery:toolchain"]
    }

    fn add_to_linker(linker: &mut Linker<StoreCtx<B>>) -> omnia::anyhow::Result<()> {
        Ok(runner::add_to_linker::<_, Data<B>>(linker, |_| View)?)
    }
}

impl<B: Backends> runner::HostWithStore<StoreCtx<B>> for Data<B> {
    fn run(
        _: &Accessor<StoreCtx<B>, Self>, command: Command,
    ) -> impl Future<Output = Result<Exit, Error>> {
        let installed = INSTALLED.lock().unwrap_or_else(PoisonError::into_inner).clone();
        std::future::ready(installed.map_or_else(
            || Err(Error::Unavailable("no toolchain script is installed".to_owned())),
            |toolchain| toolchain.run(&command),
        ))
    }
}
