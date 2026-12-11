use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use uuid::Uuid;

use crate::files::claim_available_name;
use crate::multipart::SavedFile;

pub const CHUNK_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PENDING: usize = 64;
const MAX_RECEIPTS: usize = 1024;
const PARTIAL_TTL: Duration = Duration::from_secs(3600);
const RECEIPT_TTL: Duration = Duration::from_secs(600);
const STAGING_PREFIX: &str = ".desko-upload-";
const STAGING_MARKER: &[u8; 21] = b"desko upload staging\n";

#[derive(Default)]
pub struct Uploads {
    entries: Mutex<HashMap<Uuid, Arc<Mutex<Upload>>>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Destination {
    pub directory: PathBuf,
    pub scope: String,
    pub filename: String,
    pub size: u64,
}

pub enum UploadError {
    Busy,
    Full,
    Conflict,
    Interrupted,
    Storage(io::Error),
}

impl From<io::Error> for UploadError {
    fn from(error: io::Error) -> Self {
        Self::Storage(error)
    }
}

#[derive(Serialize)]
pub struct Progress {
    pub offset: u64,
    pub complete: bool,
}

pub struct Upload {
    destination: Destination,
    staging: Option<Staging>,
    complete: bool,
    touched: Instant,
}

struct Staging {
    directory: PathBuf,
    lock: Option<File>,
}

impl Staging {
    fn new(directory: &Path) -> io::Result<Self> {
        let directory = directory.join(format!("{STAGING_PREFIX}{}", Uuid::new_v4()));
        fs::create_dir(&directory)?;
        let mut staging = Self {
            directory,
            lock: None,
        };
        let mut lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(staging.directory.join("lock"))?;
        lock.lock()?;
        lock.write_all(STAGING_MARKER)?;
        staging.lock = Some(lock);
        File::create(staging.data())?;
        Ok(staging)
    }

    fn data(&self) -> PathBuf {
        self.directory.join("data")
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.data());
        drop(self.lock.take());
        let _ = fs::remove_file(self.directory.join("lock"));
        let _ = fs::remove_dir(&self.directory);
    }
}

impl Uploads {
    pub fn with_upload<T>(
        &self,
        id: Uuid,
        destination: Destination,
        create: bool,
        operation: impl FnOnce(Option<&mut Upload>) -> Result<T, UploadError>,
    ) -> Result<T, UploadError> {
        let entry = {
            let mut entries = self.entries.lock().unwrap();
            match entries.get(&id) {
                Some(entry) => entry.clone(),
                None if !create => return operation(None),
                None => {
                    let mut pending = 0;
                    let mut receipts = 0;
                    let mut oldest = None;
                    for (&id, upload) in entries.iter() {
                        match upload.try_lock() {
                            Ok(upload) if upload.complete => {
                                receipts += 1;
                                if oldest.is_none_or(|(_, time)| upload.touched < time) {
                                    oldest = Some((id, upload.touched));
                                }
                            }
                            _ => pending += 1,
                        }
                    }
                    if pending >= MAX_PENDING {
                        return Err(UploadError::Full);
                    }
                    if receipts >= MAX_RECEIPTS {
                        entries.remove(&oldest.unwrap().0);
                    }
                    let entry = Arc::new(Mutex::new(Upload {
                        destination: destination.clone(),
                        staging: None,
                        complete: false,
                        touched: Instant::now(),
                    }));
                    entries.insert(id, entry.clone());
                    entry
                }
            }
        };
        let mut upload = entry.try_lock().map_err(|_| UploadError::Busy)?;
        if upload.destination != destination {
            return Err(UploadError::Conflict);
        }
        let result = operation(Some(&mut upload));
        upload.touched = Instant::now();
        result
    }

    pub fn expire(&self) {
        self.entries.lock().unwrap().retain(|_, entry| {
            if Arc::strong_count(entry) > 1 {
                return true;
            }
            let upload = entry.lock().unwrap();
            let ttl = if upload.complete {
                RECEIPT_TTL
            } else {
                PARTIAL_TTL
            };
            upload.touched.elapsed() < ttl
        });
    }
}

impl Upload {
    pub fn progress(&self) -> Result<Progress, UploadError> {
        let offset = match &self.staging {
            Some(staging) => fs::metadata(staging.data())?.len(),
            None if self.complete => self.destination.size,
            None => 0,
        };
        Ok(Progress {
            offset,
            complete: self.complete,
        })
    }

    pub fn append(
        &mut self,
        request_offset: u64,
        length: u64,
        reader: impl Read,
    ) -> Result<Option<SavedFile>, UploadError> {
        let progress = self.progress()?;
        if progress.complete || request_offset != progress.offset {
            return Ok(None);
        }
        if self.staging.is_none() {
            self.staging = Some(Staging::new(&self.destination.directory)?);
        }
        let staging = self.staging.as_ref().unwrap();
        let data = staging.data();
        if length > 0 {
            let mut file = OpenOptions::new().write(true).open(&data)?;
            file.seek(SeekFrom::Start(request_offset))?;
            let mut writer = BufWriter::with_capacity(256 * 1024, file);
            let mut reader = reader.take(length);
            let mut buffer = vec![0; 256 * 1024];
            loop {
                let read = match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => read,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                };
                writer.write_all(&buffer[..read])?;
            }
            writer.flush()?;
            if reader.limit() != 0 {
                return Err(UploadError::Interrupted);
            }
        }
        if request_offset + length < self.destination.size {
            return Ok(None);
        }
        let target = claim_available_name(&self.destination.directory, &self.destination.filename)?;
        if let Err(error) = fs::rename(&data, &target) {
            let _ = fs::remove_file(target);
            return Err(error.into());
        }
        self.complete = true;
        self.staging.take();
        Ok(Some(SavedFile {
            name: target.file_name().unwrap().to_string_lossy().into_owned(),
            size: self.destination.size,
        }))
    }
}

// 服务进程被直接终止时没有 Drop；清理上次留下且没有其他服务持锁的暂存目录。
pub fn expire_abandoned(directories: &[PathBuf]) {
    for base in directories {
        let Ok(entries) = fs::read_dir(base) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|name| name.strip_prefix(STAGING_PREFIX))
            else {
                continue;
            };
            if Uuid::parse_str(id).is_err() {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !metadata.is_dir()
                || !metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age >= PARTIAL_TTL)
            {
                continue;
            }
            let directory = entry.path();
            let lock_path = directory.join("lock");
            let Ok(marker) = fs::symlink_metadata(&lock_path) else {
                let _ = fs::remove_dir(&directory);
                continue;
            };
            if !marker.is_file() || marker.len() != STAGING_MARKER.len() as u64 {
                continue;
            }
            let Ok(mut lock) = OpenOptions::new().read(true).write(true).open(lock_path) else {
                continue;
            };
            let mut marker = [0; STAGING_MARKER.len()];
            if lock.try_lock().is_ok()
                && lock.read_exact(&mut marker).is_ok()
                && &marker == STAGING_MARKER
            {
                drop(Staging {
                    directory,
                    lock: Some(lock),
                });
            }
        }
    }
}
