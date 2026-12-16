use clap::Parser;
use join_ai::{cli::Cli, run};

/// The main entry point of the application binary.
fn main() -> anyhow::Result<()> {
    run(Cli::parse().command)
}
