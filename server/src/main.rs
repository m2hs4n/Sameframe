use std::io::{IsTerminal, Write};

use anyhow::Context;
use sameframe_server::config::{Config, PRODUCT_NAME};
use tracing_subscriber::EnvFilter;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const USAGE: &str = "\
Usage: sameframe-server [--help | --version]

Sameframe, a self-hosted watch-together server. It takes no arguments: it is configured
with SAMEFRAME_* environment variables (SAMEFRAME_BIND, SAMEFRAME_DATA_DIR, SAMEFRAME_STATIC_DIR,
SAMEFRAME_PUBLIC_URL, SAMEFRAME_ADMIN_PASSWORD, ...), documented in docs/CONFIGURATION.md.

Options:
  -h, --help       print this help and exit
  -V, --version    print the version and exit
";

/// What the command line asks for.
#[derive(Debug, PartialEq)]
enum Cli {
    Serve,
    Help,
    Version,
    /// An argument we do not understand.
    Invalid(String),
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Cli {
    match (args.next(), args.next()) {
        (None, _) => Cli::Serve,
        (Some(a), None) if a == "-h" || a == "--help" => Cli::Help,
        (Some(a), None) if a == "-V" || a == "--version" => Cli::Version,
        (Some(a), None) => Cli::Invalid(a),
        (Some(_), Some(b)) => Cli::Invalid(b),
    }
}

/// Log output to stdout that never fails: a closed or broken stdout (e.g. `| head -1`)
/// must not stop the server, so write errors are swallowed.
struct LogWriter;

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stdout().lock().write_all(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stdout().lock().flush();
        Ok(())
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    match parse_args(std::env::args().skip(1)) {
        Cli::Serve => {}
        Cli::Help => {
            let _ = write!(std::io::stdout(), "{USAGE}");
            return Ok(());
        }
        Cli::Version => {
            let _ = writeln!(
                std::io::stdout(),
                "sameframe-server {}",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        Cli::Invalid(arg) => {
            eprint!("sameframe-server: unexpected argument '{arg}'\n\n{USAGE}");
            std::process::exit(2);
        }
    }
    let config = Config::from_env()?;
    let filter = EnvFilter::try_new(format!("{},sqlx=warn,hyper=warn", config.log))
        .or_else(|_| EnvFilter::try_new("info"))?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stdout().is_terminal())
        .with_writer(|| LogWriter)
        .init();

    let bind = config.bind;
    tracing::info!(version = env!("CARGO_PKG_VERSION"), mode = config.mode.as_str(), data_dir = %config.data_dir.display(), "starting {PRODUCT_NAME}");
    if config.mode.is_production() && config.public_origin.is_none() {
        tracing::warn!(
            "SAMEFRAME_PUBLIC_URL is not set: links in the UI and payment \
             return URLs cannot be built; set it to the address people use"
        );
    }
    if config.stripe_configured() && config.public_origin.is_none() {
        tracing::warn!(
            "SAMEFRAME_STRIPE_* is set without SAMEFRAME_PUBLIC_URL: Stripe Checkout stays off \
             until the public address is set"
        );
    }
    let (router, state) = sameframe_server::build(config).await?;
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .with_context(|| format!("binding {bind}"))?;
    tracing::info!(%bind, "listening");
    sameframe_server::serve(listener, router, state, shutdown_signal()).await
}

/// Resolves on Ctrl-C or SIGTERM (what `docker stop` sends).
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn command_line() {
        assert_eq!(parse(&[]), Cli::Serve);
        assert_eq!(parse(&["--version"]), Cli::Version);
        assert_eq!(parse(&["-V"]), Cli::Version);
        assert_eq!(parse(&["--help"]), Cli::Help);
        assert_eq!(parse(&["-h"]), Cli::Help);
        assert_eq!(parse(&["serve"]), Cli::Invalid("serve".into()));
        assert_eq!(parse(&["--version", "x"]), Cli::Invalid("x".into()));
    }
}
