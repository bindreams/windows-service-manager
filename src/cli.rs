pub mod apply;
pub mod diff;
pub mod install;
pub mod list;
pub mod logs;
pub mod restart;
pub mod run;
pub mod scm_fields;
pub mod start;
pub mod status;
pub mod stop;
pub mod subject;
pub mod uninstall;
pub mod validate;

use anyhow::Result;
use clap::{ArgAction, Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "wsm",
    version,
    about = "Windows service manager and process wrapper.",
    long_about = "\
wsm wraps a regular process as a Windows service. Service configuration lives \
in a YAML file (WinSW-compatible schema with wsm-specific extensions). All \
install/control operations are driven from the command line; there is no GUI."
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalOpts,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args, Default)]
pub struct GlobalOpts {
    /// Emit machine-readable JSON output where supported.
    #[arg(long, global = true)]
    pub json: bool,

    /// Suppress non-essential output. Mutually exclusive with `--verbose`.
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    pub quiet: bool,

    /// Increase log verbosity. Repeat for trace level.
    #[arg(short, long, global = true, action = ArgAction::Count)]
    pub verbose: u8,
}

#[derive(Subcommand)]
pub enum Command {
    /// Install a service from a YAML config.
    Install(install::InstallArgs),

    /// Uninstall a service (or all services matching `--prefix`).
    Uninstall(uninstall::UninstallArgs),

    /// Push YAML changes to SCM. Does not touch the running process.
    Apply(apply::ApplyArgs),

    /// Start a service.
    Start(start::StartArgs),

    /// Stop a service.
    Stop(stop::StopArgs),

    /// Restart a service. Cycles the wrapped child; SCM config not modified.
    Restart(restart::RestartArgs),

    /// Show running state, last exit code, retry count.
    Status(status::StatusArgs),

    /// Show drift between the YAML and the SCM-registered config.
    Diff(diff::DiffArgs),

    /// List all wsm-managed services.
    List(list::ListArgs),

    /// Tail the wrapped process logs.
    Logs(logs::LogsArgs),

    /// Schema-validate a YAML config without installing.
    Validate(validate::ValidateArgs),

    /// SCM service entry point. Internal — invoked by the Service Control Manager.
    #[command(hide = true)]
    Run(run::RunArgs),
}

impl Cli {
    pub fn run(self) -> Result<()> {
        match self.command {
            Command::Install(a) => install::run(a, &self.global),
            Command::Uninstall(a) => uninstall::run(a, &self.global),
            Command::Apply(a) => apply::run(a, &self.global),
            Command::Start(a) => start::run(a, &self.global),
            Command::Stop(a) => stop::run(a, &self.global),
            Command::Restart(a) => restart::run(a, &self.global),
            Command::Status(a) => status::run(a, &self.global),
            Command::Diff(a) => diff::run(a, &self.global),
            Command::List(a) => list::run(a, &self.global),
            Command::Logs(a) => logs::run(a, &self.global),
            Command::Validate(a) => validate::run(a, &self.global),
            Command::Run(a) => run::run(a, &self.global),
        }
    }
}
