use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use clap::Args;

use crate::cli::{GlobalOpts, subject};
use crate::config::validator;
use crate::index::Index;

#[derive(Args)]
pub struct LogsArgs {
    /// Follow new output as it is appended.
    #[arg(short, long)]
    pub follow: bool,

    /// Show only the last N lines.
    #[arg(short = 'n', long = "lines")]
    pub lines: Option<usize>,

    /// Show wsm's own wrapper log instead of the wrapped child's stdout/stderr.
    #[arg(long)]
    pub wrapper: bool,

    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(args: LogsArgs, _opts: &GlobalOpts) -> Result<()> {
    let id = subject::resolve(&args.subject)?;
    let index = Index::from_env();

    if !index.is_installed(&id) {
        bail!("service {id:?} is not installed");
    }

    let path = if args.wrapper {
        index.service_dir(&id).join("wsm.log")
    } else {
        wrapped_stdout_path(&index, &id)?
    };

    if !path.exists() {
        bail!(
            "log file {} does not exist yet (the service has not produced any output)",
            path.display()
        );
    }

    if let Some(n) = args.lines {
        print_last_n_lines(&path, n)?;
    } else if !args.follow {
        // Default: print the whole file once.
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        print!("{content}");
    }

    if args.follow {
        follow(&path)?;
    }

    Ok(())
}

/// `<log.logpath>/<id>.out.log` per WinSW convention. If the YAML omits
/// `log.logpath`, we fall back to the per-service directory under the index.
fn wrapped_stdout_path(index: &Index, id: &str) -> Result<PathBuf> {
    let yaml = index.read_config(id)?;
    let value = validator::parse_yaml(&yaml)?;
    let logpath = value
        .get("log")
        .and_then(|v| v.as_object())
        .and_then(|m| m.get("logpath"))
        .and_then(|v| v.as_str());
    let dir = match logpath {
        Some(s) => PathBuf::from(s),
        None => index.service_dir(id),
    };
    Ok(dir.join(format!("{id}.out.log")))
}

fn print_last_n_lines(path: &std::path::Path, n: usize) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let reader = std::io::BufReader::new(file);
    // `map_while(Result::ok)` short-circuits on the first read error;
    // `filter_map(Result::ok)` would loop forever if reads keep erroring.
    let lines: std::collections::VecDeque<String> = reader.lines().map_while(Result::ok).fold(
        std::collections::VecDeque::with_capacity(n),
        |mut acc, line| {
            if acc.len() == n {
                acc.pop_front();
            }
            acc.push_back(line);
            acc
        },
    );
    for line in lines {
        println!("{line}");
    }
    Ok(())
}

/// Standard `tail -f` polling. Sleeps 200ms between reads — checking for
/// new bytes is observation, not synchronization, so the polling interval
/// is not a correctness primitive (the right v2 implementation uses
/// `ReadDirectoryChangesW`; v1 supports append-only logs only).
fn follow(path: &std::path::Path) -> Result<()> {
    let mut file =
        std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut pos = file.metadata()?.len();
    file.seek(SeekFrom::Start(pos)).map_err(|e| anyhow!(e))?;

    let stdout = std::io::stdout();
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf).context("reading log file")?;
        if n > 0 {
            use std::io::Write as _;
            stdout.lock().write_all(&buf[..n]).map_err(|e| anyhow!(e))?;
            pos += n as u64;
        } else {
            std::thread::sleep(Duration::from_millis(200));
            // Re-open to handle the case where the file was truncated.
            // (Append-only mode in v1 means this is rare, but worth doing.)
            let len = file.metadata()?.len();
            if len < pos {
                file = std::fs::File::open(path)?;
                pos = 0;
            }
        }
    }
}
