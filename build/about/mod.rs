//! Generate immutable About data into Cargo's output directory. Only the two
//! public upstream projects supply credits. The desktop checkout supplies
//! release notes, independently of the remote configured by the developer.

mod credits;
mod history;

use reqwest::blocking::Client;
use std::{env, error::Error, fmt::Write, fs, io, path::PathBuf, time::Duration};
use time::OffsetDateTime;

const SKIP_CREDITS: &str = "LIVESPLIT_SKIP_CONTRIBUTORS";
const PUBLIC_PROJECTS: [&str; 2] = ["LiveSplit/LiveSplitOne", "LiveSplit/livesplit-core"];
/// The contributors endpoint's largest page size. A shorter page is the last.
const PAGE_SIZE: usize = 100;
/// Bounds each API request, including the connection. GitHub normally
/// answers within a second; an unreachable host should fail the build with
/// the offline hint below instead of stalling it indefinitely.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

fn fetch_credits() -> Result<Vec<(u64, String)>, Box<dyn Error>> {
    match env::var(SKIP_CREDITS).as_deref() {
        Ok("1") => return Ok(Vec::new()),
        Ok("0") | Err(env::VarError::NotPresent) => {}
        _ => return Err(format!("{SKIP_CREDITS} must be 0 or 1").into()),
    }
    let client = Client::builder()
        .user_agent("LiveSplitOne-build")
        .timeout(REQUEST_TIMEOUT)
        .build()?;
    let mut accounts = Vec::new();
    // Only retain the complete pair: a transport failure must never produce
    // plausible but incomplete credits.
    for project in PUBLIC_PROJECTS {
        for page in 1.. {
            let url = format!(
                "https://api.github.com/repos/{project}/contributors?per_page={PAGE_SIZE}&page={page}"
            );
            let mut request = client.get(&url);
            if let Ok(token) = env::var("GITHUB_TOKEN") {
                request = request.bearer_auth(token);
            }
            let batch = request
                .send()?
                .error_for_status()?
                .json::<Vec<credits::Account>>()?;
            let last = batch.len() < PAGE_SIZE;
            accounts.extend(batch);
            if last {
                break;
            }
        }
    }
    Ok(credits::combine(accounts))
}

pub fn generate() -> Result<(), Box<dyn Error>> {
    for key in [SKIP_CREDITS, "SOURCE_DATE_EPOCH"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("missing manifest path")?);
    let history = history::read(&root)?;
    for path in &history.inputs {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let date = match env::var("SOURCE_DATE_EPOCH") {
        Ok(epoch) => OffsetDateTime::from_unix_timestamp(epoch.parse()?)?,
        Err(env::VarError::NotPresent) => OffsetDateTime::now_utc(),
        Err(error) => return Err(error.into()),
    };
    let build_date = format!(
        "{} {:02}:{:02}:{:02} UTC",
        date.date(),
        date.hour(),
        date.minute(),
        date.second()
    );
    let mut out = String::new();
    writeln!(out, "pub const BUILD_DATE: &str = {build_date:?};")?;
    writeln!(out, "pub const HEAD: Option<&str> = {:?};", history.head)?;
    writeln!(out, "pub const CHANGES: &[Change] = &[")?;
    for entry in history.entries {
        let (year, month, day) =
            OffsetDateTime::from_unix_timestamp(entry.timestamp)?.to_calendar_date();
        writeln!(
            out,
            "Change {{ commit: {:?}, date: CalendarDate {{ year: {year}, month: {}, day: {day} }}, messages: &{:?} }},",
            entry.commit, month as u8, entry.messages
        )?;
    }
    writeln!(out, "];")?;
    let credits = fetch_credits().map_err(|error| io::Error::other(format!(
        "Could not collect public contributor credits: {error:#?}. Set {SKIP_CREDITS}=1 to build without credits."
    )))?;
    writeln!(
        out,
        "pub const CONTRIBUTORS: &[(u64, &str)] = &{credits:?};"
    )?;
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").ok_or("missing Cargo output path")?).join("about.rs"),
        out,
    )?;
    Ok(())
}
