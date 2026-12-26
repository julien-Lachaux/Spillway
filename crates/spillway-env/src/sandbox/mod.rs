//! The sandbox of the agents of a project in `sandbox` mode (`specs/spec-sandbox-mode.md`): a
//! program of this environment, confined by the operating system. What is not named does not exist
//! for it.
//!
//! The tool is behind [`Sandbox`]: nothing outside its adapter depends on it. A sandbox is
//! complete or refused, never started with something missing.

mod bwrap;
mod filter;
mod tools;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::File;
use std::future::Future;
use std::path::{Path, PathBuf};

use spillway_engine::ResourceLimits;

pub use bwrap::Bubblewrap;
pub use tools::Tools;

use crate::machine::Machine;

/// A file or a folder of the environment, and its place in the sandbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub source: PathBuf,
    pub target: PathBuf,
    pub writable: bool,
}

impl Mount {
    pub fn read_only(source: impl Into<PathBuf>, target: impl Into<PathBuf>) -> Self {
        Self {
            source: source.into(),
            target: target.into(),
            writable: false,
        }
    }
}

/// What a sandbox holds beside the programs of the environment (`/usr`, read-only), and what runs
/// in it.
#[derive(Debug)]
pub struct Confined<'a> {
    /// In order: a mount hides what an earlier one put at its place.
    pub mounts: &'a [Mount],
    /// Folders in memory, before the mounts.
    pub memory: &'a [&'a str],
    pub workdir: &'a Path,
    /// The whole environment of the program: nothing is inherited.
    pub env: &'a BTreeMap<String, String>,
    pub argv: &'a [String],
    /// The environment's network, or none at all.
    pub network: bool,
    pub limits: ResourceLimits,
}

/// The command that starts a sandbox. The end of whoever runs it ends everything in the sandbox. The
/// program is its first process: it reaps the others, and none is left once the command ended by
/// itself.
#[derive(Debug)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// To give as its standard input. The program in the sandbox has none.
    pub input: File,
}

pub trait Sandbox {
    /// Whether this environment can confine a program, all of its limits included; or what is
    /// missing, for the operator.
    fn check(&self) -> impl Future<Output = Result<(), String>>;

    fn launch(&self, confined: &Confined<'_>) -> impl Future<Output = Result<Launch, String>>;
}

/// The one implementation so far.
pub fn sandbox(machine: &Machine) -> impl Sandbox + '_ {
    Bubblewrap::new(machine)
}
