//! Persists the complete catalogue and a separately locked sequence of public
//! game pages. A checkpoint becomes usable only after its whole record exists.
//! The caller does all file access on a blocking worker.

use crate::{integrations::speedrun_com::catalogue::Games, storage::cache};
use flate2::bufread::GzDecoder;
use livesplit_gui::diagnostics;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, TryLockError},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Only a finished refresh replaces this file, so the previous full list
/// remains readable throughout partial downloads.
#[derive(Deserialize, Serialize)]
pub struct Snapshot {
    pub fetched_at: SystemTime,
    pub games: Games,
}

impl Snapshot {
    pub fn read(path: &Path) -> Option<Self> {
        match cache::read(path).and_then(|bytes| Ok(serde_json::from_slice(&bytes)?)) {
            Ok(data) => Some(data),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                diagnostics::report(format_args!("Reading Speedrun.com game cache: {error}"));
                None
            }
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        cache::write(path, |writer| {
            serde_json::to_writer(writer, self)?;
            Ok(())
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Header {
    // Ties a refresh to the complete catalogue it replaces, including when
    // the process exited between publishing that catalogue and clearing here.
    base: Option<SystemTime>,
    started_at: SystemTime,
}

#[derive(Serialize, Deserialize)]
struct Record<T> {
    offset: u64,
    next: u64,
    games: T,
}

fn write_record(file: &mut File, record: &impl Serialize) -> io::Result<()> {
    cache::write_member(file, |writer| Ok(serde_json::to_writer(writer, record)?))
}

fn read_record<T: DeserializeOwned>(
    reader: &mut impl BufRead,
    bytes: &mut Vec<u8>,
) -> io::Result<Option<T>> {
    if reader.fill_buf()?.is_empty() {
        return Ok(None);
    }

    // Decode exactly one gzip member. The buffered reader retains any bytes
    // already read from the following page. Verify the trailer even when all
    // of the JSON is present: an interrupted page must be fetched again.
    bytes.clear();
    let record = GzDecoder::new(reader)
        .read_to_end(bytes)
        .and_then(|_| Ok(serde_json::from_slice(bytes)?));
    match record {
        Ok(value) => Ok(Some(value)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::InvalidData
                    | io::ErrorKind::InvalidInput
            ) =>
        {
            diagnostics::report(format_args!(
                "Discarding damaged Speedrun.com checkpoint: {error}"
            ));
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The sole writer for an in-progress download and its eventual publication.
pub struct Journal {
    file: File,
    complete_path: PathBuf,
}

impl Journal {
    /// Replay the contiguous prefix, then retain exclusive ownership of the
    /// file for future appends. A competing writer leaves the caller in memory.
    pub fn open(
        path: &Path,
        base: Option<SystemTime>,
        mut started_at: SystemTime,
        mut replay: impl FnMut(Games, u64),
    ) -> io::Result<Option<(Self, SystemTime)>> {
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let mut file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("partial.gz"))?;
        // A second running timer can still download in memory. Only the lock
        // holder appends checkpoints or replaces the shared complete catalogue.
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }

        let mut reader = BufReader::new(&file);
        let mut bytes = Vec::new();
        let header = read_record::<Header>(&mut reader, &mut bytes)?;
        if let Some(header) = header.filter(|header| header.base == base) {
            started_at = header.started_at;
            let mut valid_len = reader.stream_position()?;
            let mut offset = 0;
            while let Some(record) = read_record::<Record<Games>>(&mut reader, &mut bytes)? {
                if record.offset != offset || record.next <= offset {
                    diagnostics::report(format_args!(
                        "Discarding out-of-sequence Speedrun.com checkpoint at offset {offset}"
                    ));
                    break;
                }
                offset = record.next;
                replay(record.games, offset);
                valid_len = reader.stream_position()?;
            }
            file.set_len(valid_len)?;
            file.seek(SeekFrom::Start(valid_len))?;
        } else {
            file.set_len(0)?;
            file.rewind()?;
            write_record(&mut file, &Header { base, started_at })?;
        }
        Ok(Some((
            Self {
                file,
                complete_path: path.into(),
            },
            started_at,
        )))
    }

    pub fn append(&mut self, offset: u64, next: u64, games: &Games) -> io::Result<()> {
        write_record(
            &mut self.file,
            &Record {
                offset,
                next,
                games,
            },
        )?;
        self.file.sync_data()
    }

    /// Keep the checkpoint until the replacement complete catalogue is durable.
    pub fn publish(self, snapshot: &Snapshot) -> io::Result<()> {
        snapshot.save(&self.complete_path)?;
        self.file.set_len(0)
    }
}
