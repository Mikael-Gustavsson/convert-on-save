//! Ingångspunkt för binären `docmirror`. All logik finns i biblioteket.

use std::process::ExitCode;

use clap::Parser;
use docmirror::cli::{self, Cli};

fn main() -> ExitCode {
    let cli = Cli::parse();
    docmirror::logging::init(cli.log_format, cli.log_level);

    match cli::run(cli) {
        Ok(code) => code,
        Err(err) => {
            tracing::error!(error = format!("{err:#}"), "command failed");
            ExitCode::FAILURE
        }
    }
}
