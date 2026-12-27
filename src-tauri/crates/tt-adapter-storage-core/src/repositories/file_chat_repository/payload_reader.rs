use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read};
use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::value::RawValue;
use tt_domain::errors::DomainError;
use tt_ports::byte_reader::ByteReader;

use crate::chat_jsonl::{RecordPrefix, parse_header_integrity};

struct BlockingReader<R>(Arc<Mutex<R>>);

#[async_trait]
impl<R: Read + Send + 'static> ByteReader for BlockingReader<R> {
    async fn read(&mut self, buffer: &mut [u8]) -> Result<usize, DomainError> {
        let reader = self.0.clone();
        let len = buffer.len();
        let bytes = tokio::task::spawn_blocking(move || {
            let mut bytes = vec![0; len];
            let n = reader.lock().unwrap().read(&mut bytes)?;
            bytes.truncate(n);
            Ok::<_, io::Error>(bytes)
        })
        .await
        .map_err(read_error)?
        .map_err(io_error)?;
        buffer[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}

fn blocking_reader(reader: impl Read + Send + 'static) -> Box<dyn ByteReader> {
    Box::new(BlockingReader(Arc::new(Mutex::new(reader))))
}

/// The opened file is the source of truth even after its path is replaced.
struct OpenedChatFile {
    file: File,
    remaining: u64,
}

impl OpenedChatFile {
    async fn open(path: &Path) -> Result<Self, DomainError> {
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || {
            let file = File::open(&path).map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => DomainError::NotFound(path.display().to_string()),
                _ => DomainError::InternalError(format!(
                    "Failed to open {}: {error}",
                    path.display()
                )),
            })?;
            let remaining = file.metadata().map_err(io_error)?.len();
            Ok(Self { file, remaining })
        })
        .await
        .map_err(read_error)?
    }
}

impl Read for OpenedChatFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let len = self.remaining.min(buffer.len() as u64) as usize;
        if len == 0 {
            return Ok(0);
        }
        let n = self.file.read(&mut buffer[..len])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Chat file ended before its declared size",
            ));
        }
        self.remaining -= n as u64;
        Ok(n)
    }
}

struct Records<R> {
    reader: BufReader<R>,
    line: usize,
    prefix: RecordPrefix,
}

impl<R: Read> Records<R> {
    fn new(reader: R) -> Self {
        Self {
            reader: BufReader::with_capacity(64 * 1024, reader),
            line: 0,
            prefix: RecordPrefix::default(),
        }
    }

    fn next(&mut self, buffer: &mut Vec<u8>) -> io::Result<bool> {
        loop {
            buffer.clear();
            let n = self.reader.read_until(b'\n', buffer)?;
            if n == 0 {
                return Ok(false);
            }
            self.line += 1;
            let normalized = self.prefix.normalize(buffer);
            if normalized.is_empty() {
                continue;
            }
            buffer.truncate(normalized.end);
            buffer.drain(..normalized.start);
            return Ok(true);
        }
    }
}

pub(super) async fn open_jsonl(path: &Path) -> Result<Box<dyn ByteReader>, DomainError> {
    Ok(blocking_reader(OpenedChatFile::open(path).await?))
}

pub(super) async fn open_json_array(path: &Path) -> Result<Box<dyn ByteReader>, DomainError> {
    let source = OpenedChatFile::open(path).await?;
    Ok(blocking_reader(JsonArrayReader {
        records: Records::new(source),
        record: Cursor::new(Vec::new()),
        first: true,
        separator: Some(b'['),
        finished: false,
    }))
}

/// One opened source and one record buffer; JSON values are validated without materializing them.
struct JsonArrayReader<R> {
    records: Records<R>,
    record: Cursor<Vec<u8>>,
    first: bool,
    separator: Option<u8>,
    finished: bool,
}

impl<R: Read> JsonArrayReader<R> {
    fn next_record(&mut self) -> io::Result<bool> {
        self.record.set_position(0);
        if !self.records.next(self.record.get_mut())? {
            return Ok(false);
        }
        validate_record(self.record.get_ref(), self.first).map_err(|error| {
            invalid_data(format!(
                "Invalid JSONL at line {}: {error}",
                self.records.line
            ))
        })?;
        Ok(true)
    }
}

impl<R: Read> Read for JsonArrayReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut written = 0;
        while written < buffer.len() {
            if let Some(separator) = self.separator.take() {
                buffer[written] = separator;
                written += 1;
                continue;
            }
            let n = self.record.read(&mut buffer[written..])?;
            written += n;
            if n != 0 {
                continue;
            }
            if self.finished {
                break;
            }
            if self.next_record()? {
                self.separator = (!self.first).then_some(b',');
                self.first = false;
            } else {
                self.separator = Some(b']');
                self.finished = true;
            }
        }
        Ok(written)
    }
}

fn validate_record(bytes: &[u8], header: bool) -> io::Result<()> {
    if header {
        return parse_header_integrity(bytes)
            .map(|_| ())
            .map_err(invalid_data);
    }
    let text = std::str::from_utf8(bytes).map_err(invalid_data)?;
    let value: &RawValue = serde_json::from_str(text).map_err(invalid_data)?;
    if !value.get().starts_with('{') {
        return Err(invalid_data("Chat record must be an object"));
    }
    Ok(())
}

fn invalid_data(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn io_error(error: io::Error) -> DomainError {
    match error.kind() {
        io::ErrorKind::InvalidData => DomainError::InvalidData(error.to_string()),
        _ => read_error(error),
    }
}

fn read_error(error: impl std::fmt::Display) -> DomainError {
    DomainError::InternalError(format!("Failed to read chat bytes: {error}"))
}
