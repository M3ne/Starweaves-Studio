//! Packet log readers and replay timing.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use cosmos_config::{Diagnostic, DiagnosticSeverity, SourceLocation};
use sha2::{Digest, Sha256};

pub const COSMOS4_HEADER_LENGTH: usize = 128;
pub const COSMOS4_STORED_FLAG_MASK: u8 = 0x80;
pub const COSMOS4_EXTRA_FLAG_MASK: u8 = 0x40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketLogType {
    Cmd,
    Tlm,
}

impl PacketLogType {
    pub fn as_str(self) -> &'static str {
        match self {
            PacketLogType::Cmd => "CMD",
            PacketLogType::Tlm => "TLM",
        }
    }

    fn parse(value: &[u8]) -> Option<Self> {
        match value {
            b"CMD" => Some(PacketLogType::Cmd),
            b"TLM" => Some(PacketLogType::Tlm),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacketLogError {
    pub message: String,
    pub location: Option<SourceLocation>,
}

impl PacketLogError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            location: None,
        }
    }

    fn at(mut self, location: SourceLocation) -> Self {
        self.location = Some(location);
        self
    }

    pub fn diagnostic(&self, path: &Path) -> Diagnostic {
        Diagnostic {
            severity: DiagnosticSeverity::Error,
            message: self.message.clone(),
            location: self.location.clone().unwrap_or_else(|| SourceLocation {
                path: path.to_path_buf(),
                line: 1,
                column: 1,
            }),
        }
    }
}

pub type PacketLogResult<T> = Result<T, PacketLogError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacketLogMetadata {
    pub log_type: PacketLogType,
    pub configuration_name: String,
    pub hostname: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceivedTime {
    pub seconds: u32,
    pub microseconds: u32,
}

impl ReceivedTime {
    pub fn fixed(seconds: u32, microseconds: u32) -> PacketLogResult<Self> {
        if microseconds >= 1_000_000 {
            return Err(PacketLogError::new(
                "packet received microseconds must be in the range 0..999999",
            ));
        }
        Ok(Self {
            seconds,
            microseconds,
        })
    }

    pub fn unix_seconds(&self) -> f64 {
        self.seconds as f64 + self.microseconds as f64 / 1_000_000.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PacketLogRecord {
    pub target: String,
    pub packet: String,
    pub buffer: Vec<u8>,
    pub received_time: ReceivedTime,
    pub stored: bool,
    pub extra: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PacketLogSummary {
    pub metadata: PacketLogMetadata,
    pub records: Vec<PacketLogRecord>,
    pub offsets: Vec<usize>,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayState {
    Ready,
    Running,
    Paused,
    Stopped,
    EndOfFile,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReplayTimingMode {
    Recorded,
    Immediate,
    FixedSpeed(f64),
}

impl ReplayTimingMode {
    fn validate(self) -> PacketLogResult<()> {
        if let ReplayTimingMode::FixedSpeed(speed) = self {
            if !speed.is_finite() || speed <= 0.0 {
                return Err(PacketLogError::new(
                    "replay fixed speed must be a positive finite number",
                ));
            }
        }
        Ok(())
    }

    fn delay_seconds(self, first: &PacketLogRecord, second: &PacketLogRecord) -> f64 {
        let recorded =
            (second.received_time.unix_seconds() - first.received_time.unix_seconds()).max(0.0);
        match self {
            ReplayTimingMode::Recorded => recorded.max(0.0),
            ReplayTimingMode::Immediate => 0.0,
            ReplayTimingMode::FixedSpeed(speed) => (recorded.max(0.0) / speed).max(0.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayPacket {
    pub record: PacketLogRecord,
    pub offset: usize,
    pub index: usize,
    pub delay_seconds: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayCommand {
    Start,
    Pause,
    Resume,
    Stop,
    SeekOffset(usize),
    SeekIndex(usize),
    Cancel,
}

#[derive(Debug)]
pub struct ReplayQueue {
    entries: Vec<ReplayPacket>,
    capacity: usize,
}

impl ReplayQueue {
    pub fn new(capacity: usize) -> PacketLogResult<Self> {
        if capacity == 0 {
            return Err(PacketLogError::new(
                "replay packet queue capacity must be greater than zero",
            ));
        }
        Ok(Self {
            entries: Vec::with_capacity(capacity),
            capacity,
        })
    }

    pub fn push(&mut self, packet: ReplayPacket) -> PacketLogResult<()> {
        if self.entries.len() >= self.capacity {
            return Err(PacketLogError::new("replay packet queue is full"));
        }
        self.entries.push(packet);
        Ok(())
    }

    pub fn pop(&mut self) -> Option<ReplayPacket> {
        if self.entries.is_empty() {
            None
        } else {
            Some(self.entries.remove(0))
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Debug)]
pub struct PacketReplay {
    summary: PacketLogSummary,
    state: ReplayState,
    timing: ReplayTimingMode,
    index: usize,
    queue: ReplayQueue,
    path: PathBuf,
    last_error: Option<PacketLogError>,
}

impl PacketReplay {
    pub fn open(
        path: impl Into<PathBuf>,
        timing: ReplayTimingMode,
        queue_capacity: usize,
    ) -> PacketLogResult<Self> {
        timing.validate()?;
        let path = path.into();
        let summary = PacketLogReader::read_all(&path)?;
        let queue = ReplayQueue::new(queue_capacity)?;
        Ok(Self {
            summary,
            state: ReplayState::Ready,
            timing,
            index: 0,
            queue,
            path,
            last_error: None,
        })
    }

    pub fn state(&self) -> ReplayState {
        self.state
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn timing(&self) -> ReplayTimingMode {
        self.timing
    }

    pub fn set_timing(&mut self, timing: ReplayTimingMode) -> PacketLogResult<()> {
        timing.validate()?;
        self.timing = timing;
        Ok(())
    }

    pub fn summary(&self) -> &PacketLogSummary {
        &self.summary
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub fn last_error(&self) -> Option<&PacketLogError> {
        self.last_error.as_ref()
    }

    pub fn handle_command(&mut self, command: ReplayCommand) -> PacketLogResult<Vec<ReplayPacket>> {
        match command {
            ReplayCommand::Start => {
                self.state = ReplayState::Running;
                self.step()
            }
            ReplayCommand::Pause => {
                if !matches!(
                    self.state,
                    ReplayState::Stopped | ReplayState::Failed | ReplayState::EndOfFile
                ) {
                    self.state = ReplayState::Paused;
                }
                Ok(Vec::new())
            }
            ReplayCommand::Resume => {
                if self.state == ReplayState::Paused {
                    self.state = ReplayState::Running;
                }
                Ok(Vec::new())
            }
            ReplayCommand::Stop => {
                self.state = ReplayState::Stopped;
                Ok(Vec::new())
            }
            ReplayCommand::SeekOffset(offset) => {
                if !self.summary.offsets.contains(&offset) {
                    let error = PacketLogError::new(format!(
                        "invalid replay packet offset {offset}; valid offsets are {:?}",
                        self.summary.offsets
                    ))
                    .at(SourceLocation {
                        path: self.path.clone(),
                        line: 1,
                        column: 1,
                    });
                    self.last_error = Some(error.clone());
                    self.state = ReplayState::Failed;
                    return Err(error);
                }
                self.index = self
                    .summary
                    .offsets
                    .iter()
                    .position(|candidate| *candidate == offset)
                    .expect("offset was checked");
                self.queue.entries.clear();
                self.state = ReplayState::Ready;
                Ok(Vec::new())
            }
            ReplayCommand::SeekIndex(index) => {
                if index >= self.summary.records.len() {
                    let error = PacketLogError::new(format!(
                        "invalid replay packet index {index}; packet count is {}",
                        self.summary.records.len()
                    ))
                    .at(SourceLocation {
                        path: self.path.clone(),
                        line: 1,
                        column: 1,
                    });
                    self.last_error = Some(error.clone());
                    self.state = ReplayState::Failed;
                    return Err(error);
                }
                self.index = index;
                self.queue.entries.clear();
                self.state = ReplayState::Ready;
                Ok(Vec::new())
            }
            ReplayCommand::Cancel => {
                self.queue.entries.clear();
                self.state = ReplayState::Stopped;
                Ok(Vec::new())
            }
        }
    }

    pub fn step(&mut self) -> PacketLogResult<Vec<ReplayPacket>> {
        if self.state == ReplayState::Paused || self.state == ReplayState::Stopped {
            return Ok(Vec::new());
        }
        if self.index >= self.summary.records.len() {
            self.state = ReplayState::EndOfFile;
            return Ok(Vec::new());
        }
        let record = self.summary.records[self.index].clone();
        let offset = self.summary.offsets[self.index];
        let delay_seconds = if self.index == 0 {
            0.0
        } else {
            self.timing.delay_seconds(
                &self.summary.records[self.index - 1],
                &self.summary.records[self.index],
            )
        };
        let packet = ReplayPacket {
            record,
            offset,
            index: self.index,
            delay_seconds,
        };
        if let Err(error) = self.queue.push(packet.clone()) {
            self.last_error = Some(error.clone());
            self.state = ReplayState::Failed;
            return Err(error);
        }
        self.index += 1;
        if self.index >= self.summary.records.len() {
            self.state = ReplayState::EndOfFile;
        }
        Ok(vec![packet])
    }

    pub fn next_packet(&mut self) -> Option<ReplayPacket> {
        self.queue.pop()
    }
}

fn read_exact(file: &mut File, len: usize) -> PacketLogResult<Vec<u8>> {
    let mut bytes = vec![0u8; len];
    match file.read_exact(&mut bytes) {
        Ok(_) => Ok(bytes),
        Err(error) => Err(PacketLogError::new(format!(
            "truncated packet log record: {error}"
        ))),
    }
}

fn build_header(metadata: &PacketLogMetadata) -> PacketLogResult<[u8; COSMOS4_HEADER_LENGTH]> {
    let configuration = metadata.configuration_name.as_bytes();
    if configuration.len() > 32 {
        return Err(PacketLogError::new(
            "packet log configuration name exceeds 32 bytes",
        ));
    }
    let hostname = metadata.hostname.as_bytes();
    if hostname.len() > 83 {
        return Err(PacketLogError::new("packet log hostname exceeds 83 bytes"));
    }

    let mut header = [b' '; COSMOS4_HEADER_LENGTH];
    let prefix = format!("COSMOS4_{}_", metadata.log_type.as_str());
    if prefix.len() + 32 + 1 + 83 != COSMOS4_HEADER_LENGTH {
        return Err(PacketLogError::new("packet log header layout is invalid"));
    }
    header[..prefix.len()].copy_from_slice(prefix.as_bytes());
    let configuration_start = prefix.len();
    header[configuration_start..configuration_start + configuration.len()]
        .copy_from_slice(configuration);
    header[configuration_start + 32] = b'_';
    let hostname_start = configuration_start + 33;
    header[hostname_start..hostname_start + hostname.len()].copy_from_slice(hostname);
    Ok(header)
}

#[derive(Debug)]
pub struct PacketLogReader {
    pub metadata: Option<PacketLogMetadata>,
}

impl PacketLogReader {
    pub fn new() -> Self {
        Self { metadata: None }
    }

    pub fn open(path: &Path) -> PacketLogResult<Self> {
        let mut file = File::open(path).map_err(|error| {
            PacketLogError::new(format!(
                "cannot open packet log '{}': {error}",
                path.display()
            ))
        })?;
        let header = read_exact(&mut file, COSMOS4_HEADER_LENGTH)?;
        if &header[..7] != b"COSMOS4" {
            return Err(PacketLogError::new("COSMOS4 packet log header not found"));
        }
        let log_type = PacketLogType::parse(&header[8..11])
            .ok_or_else(|| PacketLogError::new("unsupported packet log type"))?;
        let configuration = String::from_utf8(header[12..44].to_vec())
            .map_err(|error| PacketLogError::new(format!("invalid configuration name: {error}")))?;
        let configuration_name = configuration.trim_end().to_string();
        let hostname = String::from_utf8(header[45..128].to_vec()).map_err(|error| {
            PacketLogError::new(format!("invalid packet log hostname: {error}"))
        })?;
        let hostname = hostname.trim_end().to_string();
        Ok(Self {
            metadata: Some(PacketLogMetadata {
                log_type,
                configuration_name,
                hostname,
            }),
        })
    }

    pub fn read_all(path: &Path) -> PacketLogResult<PacketLogSummary> {
        let mut file = File::open(path).map_err(|error| {
            PacketLogError::new(format!(
                "cannot open packet log '{}': {error}",
                path.display()
            ))
        })?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|error| {
            PacketLogError::new(format!(
                "cannot read packet log '{}': {error}",
                path.display()
            ))
        })?;
        if bytes.len() < COSMOS4_HEADER_LENGTH {
            return Err(PacketLogError::new(
                "failed to read at least 128 bytes of the COSMOS4 packet log header",
            ));
        }
        let header_metadata = Self::open(path)?.metadata;
        let mut records = Vec::new();
        let mut offsets = Vec::new();
        let mut cursor = std::io::Cursor::new(&bytes);
        cursor
            .seek(SeekFrom::Start(COSMOS4_HEADER_LENGTH as u64))
            .unwrap();
        while cursor.position() < bytes.len() as u64 {
            let offset = cursor.position() as usize;
            let record = read_record(&mut cursor, bytes.len(), path)?;
            offsets.push(offset);
            records.push(record);
        }
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(PacketLogSummary {
            metadata: header_metadata.unwrap_or_else(|| PacketLogMetadata {
                log_type: PacketLogType::Tlm,
                configuration_name: String::new(),
                hostname: String::new(),
            }),
            records,
            offsets,
            size: bytes.len() as u64,
            sha256: format!("{:x}", hasher.finalize()),
        })
    }

    pub fn packet_offsets(path: &Path) -> PacketLogResult<Vec<usize>> {
        Ok(Self::read_all(path)?.offsets)
    }
}

impl Default for PacketLogReader {
    fn default() -> Self {
        Self::new()
    }
}

fn read_record(
    file: &mut std::io::Cursor<&Vec<u8>>,
    file_len: usize,
    path: &Path,
) -> PacketLogResult<PacketLogRecord> {
    let mut flags = [0u8; 1];
    file.read_exact(&mut flags).map_err(|error| {
        PacketLogError::new(format!("truncated packet log flags: {error}")).at(SourceLocation {
            path: path.to_path_buf(),
            line: 1,
            column: 1,
        })
    })?;
    let stored = flags[0] & COSMOS4_STORED_FLAG_MASK != 0;
    let extra = if flags[0] & COSMOS4_EXTRA_FLAG_MASK != 0 {
        let len = read_u32_cursor(file).map_err(|error| {
            error.at(SourceLocation {
                path: path.to_path_buf(),
                line: 1,
                column: 1,
            })
        })?;
        if len as u64 > file_len as u64 {
            return Err(PacketLogError::new(
                "packet log extra JSON length exceeds file size",
            ));
        }
        let len = len as usize;
        let mut bytes = vec![0u8; len];
        file.read_exact(&mut bytes).map_err(|error| {
            PacketLogError::new(format!("truncated packet log extra JSON: {error}"))
        })?;
        Some(serde_json::from_slice(&bytes).map_err(|error| {
            PacketLogError::new(format!("invalid packet log extra JSON: {error}"))
        })?)
    } else {
        None
    };

    let seconds = read_u32_cursor(file)?;
    let microseconds = read_u32_cursor(file)?;
    let received_time = ReceivedTime::fixed(seconds, microseconds).map_err(|error| {
        error.at(SourceLocation {
            path: path.to_path_buf(),
            line: 1,
            column: 1,
        })
    })?;
    let target = read_length_prefixed_cursor(file)?;
    let packet = read_length_prefixed_cursor(file)?;
    let data_len = read_u32_cursor(file)? as usize;
    let remaining = file_len.saturating_sub(file.position() as usize);
    if data_len > remaining {
        return Err(PacketLogError::new(format!(
            "truncated packet log buffer: expected {data_len} bytes, found {remaining}"
        ))
        .at(SourceLocation {
            path: path.to_path_buf(),
            line: 1,
            column: 1,
        }));
    }
    let mut buffer = vec![0u8; data_len];
    file.read_exact(&mut buffer)
        .map_err(|error| PacketLogError::new(format!("truncated packet log buffer: {error}")))?;
    Ok(PacketLogRecord {
        target,
        packet,
        buffer,
        received_time,
        stored,
        extra,
    })
}

fn read_u32_cursor(file: &mut std::io::Cursor<&Vec<u8>>) -> PacketLogResult<u32> {
    let mut bytes = [0u8; 4];
    file.read_exact(&mut bytes)
        .map_err(|error| PacketLogError::new(format!("truncated packet log integer: {error}")))?;
    Ok(u32::from_be_bytes(bytes))
}

fn read_length_prefixed_cursor(file: &mut std::io::Cursor<&Vec<u8>>) -> PacketLogResult<String> {
    let mut len = [0u8; 1];
    file.read_exact(&mut len)
        .map_err(|error| PacketLogError::new(format!("truncated packet name: {error}")))?;
    if len[0] == 0 {
        return Err(PacketLogError::new(
            "packet log target or packet name has zero length",
        ));
    }
    let mut bytes = vec![0u8; len[0] as usize];
    file.read_exact(&mut bytes)
        .map_err(|error| PacketLogError::new(format!("truncated packet name: {error}")))?;
    String::from_utf8(bytes).map_err(|error| {
        PacketLogError::new(format!(
            "packet log target or packet name is not UTF-8: {error}"
        ))
    })
}

#[derive(Debug)]
pub struct PacketLogWriter {
    path: PathBuf,
    metadata: PacketLogMetadata,
    file: Option<File>,
    cycle_size: Option<u64>,
    size: u64,
}

impl PacketLogWriter {
    pub fn create(
        path: impl Into<PathBuf>,
        metadata: PacketLogMetadata,
        cycle_size: Option<u64>,
    ) -> PacketLogResult<Self> {
        let path = path.into();
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .map_err(|error| {
                PacketLogError::new(format!(
                    "cannot create packet log '{}': {error}",
                    path.display()
                ))
            })?;
        let header = build_header(&metadata)?;
        file.write_all(&header).map_err(|error| {
            PacketLogError::new(format!(
                "cannot write packet log header '{}': {error}",
                path.display()
            ))
        })?;
        Ok(Self {
            path,
            metadata,
            file: Some(file),
            cycle_size,
            size: COSMOS4_HEADER_LENGTH as u64,
        })
    }

    pub fn append(
        path: impl Into<PathBuf>,
        metadata: PacketLogMetadata,
        cycle_size: Option<u64>,
    ) -> PacketLogResult<Self> {
        let path = path.into();
        let file_exists = path.is_file();
        if file_exists {
            let mut file = OpenOptions::new()
                .read(true)
                .append(true)
                .open(&path)
                .map_err(|error| {
                    PacketLogError::new(format!(
                        "cannot append to packet log '{}': {error}",
                        path.display()
                    ))
                })?;
            let size = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            if size < COSMOS4_HEADER_LENGTH as u64 {
                return Err(PacketLogError::new(
                    "cannot append to a packet log with a truncated header",
                ));
            }
            let mut header = [0u8; COSMOS4_HEADER_LENGTH];
            file.seek(SeekFrom::Start(0)).map_err(|error| {
                PacketLogError::new(format!("cannot seek packet log header: {error}"))
            })?;
            file.read_exact(&mut header).map_err(|error| {
                PacketLogError::new(format!("cannot read packet log header: {error}"))
            })?;
            Ok(Self {
                path,
                metadata,
                file: Some(file),
                cycle_size,
                size,
            })
        } else {
            Self::create(path, metadata, cycle_size)
        }
    }

    pub fn write(&mut self, record: &PacketLogRecord) -> PacketLogResult<()> {
        if record.target.len() > u8::MAX as usize || record.packet.len() > u8::MAX as usize {
            return Err(PacketLogError::new(
                "packet log target or packet name exceeds 255 bytes",
            ));
        }
        if record.buffer.len() > u32::MAX as usize {
            return Err(PacketLogError::new(
                "packet log buffer exceeds the COSMOS4 32-bit length",
            ));
        }
        if let Some(cycle_size) = self.cycle_size {
            let record_size =
                1 + 8 + 1 + record.target.len() + 1 + record.packet.len() + 4 + record.buffer.len();
            if self.size + record_size as u64 > cycle_size {
                return Err(PacketLogError::new(
                    "packet log cycle size would be exceeded",
                ));
            }
        }

        let file = self
            .file
            .as_mut()
            .ok_or_else(|| PacketLogError::new("packet log writer is closed"))?;
        let mut entry = Vec::new();
        let mut flags = 0u8;
        if record.stored {
            flags |= COSMOS4_STORED_FLAG_MASK;
        }
        if record.extra.is_some() {
            flags |= COSMOS4_EXTRA_FLAG_MASK;
        }
        entry.push(flags);
        if let Some(extra) = &record.extra {
            let json = serde_json::to_vec(extra).map_err(|error| {
                PacketLogError::new(format!("cannot serialize packet log extra JSON: {error}"))
            })?;
            entry.extend_from_slice(&(json.len() as u32).to_be_bytes());
            entry.extend_from_slice(&json);
        }
        entry.extend_from_slice(&record.received_time.seconds.to_be_bytes());
        entry.extend_from_slice(&record.received_time.microseconds.to_be_bytes());
        entry.push(record.target.len() as u8);
        entry.extend_from_slice(record.target.as_bytes());
        entry.push(record.packet.len() as u8);
        entry.extend_from_slice(record.packet.as_bytes());
        entry.extend_from_slice(&(record.buffer.len() as u32).to_be_bytes());
        entry.extend_from_slice(&record.buffer);
        file.write_all(&entry).map_err(|error| {
            PacketLogError::new(format!(
                "cannot write packet log '{}': {error}",
                self.path.display()
            ))
        })?;
        file.flush().map_err(|error| {
            PacketLogError::new(format!(
                "cannot flush packet log '{}': {error}",
                self.path.display()
            ))
        })?;
        self.size = self.size.saturating_add(entry.len() as u64);
        Ok(())
    }

    pub fn close(mut self) -> PacketLogResult<()> {
        if let Some(file) = self.file.take() {
            file.sync_all().map_err(|error| {
                PacketLogError::new(format!(
                    "cannot close packet log '{}': {error}",
                    self.path.display()
                ))
            })?;
        }
        Ok(())
    }

    pub fn metadata(&self) -> &PacketLogMetadata {
        &self.metadata
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn size(&self) -> u64 {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn fixture_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("corpus/golden/packet_logs/phase0.bin")
    }

    fn metadata() -> PacketLogMetadata {
        PacketLogMetadata {
            log_type: PacketLogType::Tlm,
            configuration_name: "6436d65635ca5f99cc3b26dc6cb54300".to_string(),
            hostname: "phase0".to_string(),
        }
    }

    fn record(target: &str, packet: &str, buffer: &[u8]) -> PacketLogRecord {
        PacketLogRecord {
            target: target.to_string(),
            packet: packet.to_string(),
            buffer: buffer.to_vec(),
            received_time: ReceivedTime {
                seconds: 1_704_067_200,
                microseconds: 123_456,
            },
            stored: false,
            extra: None,
        }
    }

    #[test]
    fn reads_phase0_golden_packet_log() {
        let summary = PacketLogReader::read_all(&fixture_path()).unwrap();
        assert_eq!(summary.metadata.log_type, PacketLogType::Tlm);
        assert_eq!(
            summary.metadata.configuration_name,
            "6436d65635ca5f99cc3b26dc6cb54300"
        );
        assert_eq!(summary.metadata.hostname, "phase0");
        assert_eq!(summary.size, 764);
        assert_eq!(
            summary.sha256,
            "b131f2e361c9c5eff883a98611f206e687aae78ea17b8220552ff161a7c6d9ed"
        );
        assert_eq!(summary.offsets, vec![128, 340]);
        assert_eq!(summary.records.len(), 2);
        assert_eq!(summary.records[0].target, "SYSTEM");
        assert_eq!(summary.records[0].packet, "META");
        assert_eq!(summary.records[0].received_time.seconds, 1_704_067_200);
        assert_eq!(summary.records[0].received_time.microseconds, 123_456);
        assert_eq!(summary.records[1].target, "INST");
        assert_eq!(summary.records[1].packet, "HEALTH_STATUS");
    }

    #[test]
    fn writer_reproduces_header_and_record_layout() {
        let dir =
            std::env::temp_dir().join(format!("cosmos_packet_log_test_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("phase0.bin");
        let mut writer = PacketLogWriter::create(&path, metadata(), None).unwrap();
        writer.write(&record("SYSTEM", "META", &[1, 2, 3])).unwrap();
        writer.close().unwrap();

        let summary = PacketLogReader::read_all(&path).unwrap();
        assert_eq!(summary.metadata, metadata());
        assert_eq!(summary.offsets, vec![128]);
        assert_eq!(summary.records.len(), 1);
        assert_eq!(summary.records[0].buffer, vec![1, 2, 3]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn append_preserves_header_and_existing_records() {
        let dir =
            std::env::temp_dir().join(format!("cosmos_packet_log_append_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("append.bin");
        let mut writer = PacketLogWriter::create(&path, metadata(), None).unwrap();
        writer.write(&record("INST", "ONE", &[1])).unwrap();
        writer.close().unwrap();

        let mut writer = PacketLogWriter::append(&path, metadata(), None).unwrap();
        writer.write(&record("INST", "TWO", &[2])).unwrap();
        writer.close().unwrap();

        let summary = PacketLogReader::read_all(&path).unwrap();
        assert_eq!(summary.records.len(), 2);
        assert_eq!(summary.records[0].packet, "ONE");
        assert_eq!(summary.records[1].packet, "TWO");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_truncated_and_corrupt_logs() {
        let dir =
            std::env::temp_dir().join(format!("cosmos_packet_log_errors_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let truncated = dir.join("truncated.bin");
        fs::write(&truncated, vec![0u8; 64]).unwrap();
        assert!(PacketLogReader::read_all(&truncated).is_err());

        let wrong_header = dir.join("wrong.bin");
        fs::write(&wrong_header, vec![0u8; 128]).unwrap();
        assert!(PacketLogReader::read_all(&wrong_header).is_err());

        let partial = dir.join("partial.bin");
        let mut bytes = vec![b' '; 128];
        bytes[0..7].copy_from_slice(b"COSMOS4");
        bytes[8..11].copy_from_slice(b"TLM");
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        fs::write(&partial, bytes).unwrap();
        assert!(PacketLogReader::read_all(&partial).is_err());

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn enforces_cycle_size_and_received_time() {
        let dir =
            std::env::temp_dir().join(format!("cosmos_packet_log_cycle_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cycle.bin");
        let mut writer = PacketLogWriter::create(&path, metadata(), Some(140)).unwrap();
        assert!(writer
            .write(&record("INST", "HEALTH_STATUS", &[0; 32]))
            .is_err());
        writer.close().unwrap();
        assert!(ReceivedTime::fixed(1, 1_000_000).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replay_matches_golden_sequence_and_offsets() {
        let replay_path = fixture_path();
        let mut replay = PacketReplay::open(&replay_path, ReplayTimingMode::Recorded, 4).unwrap();
        assert_eq!(replay.state(), ReplayState::Ready);

        let first = replay
            .handle_command(ReplayCommand::Start)
            .unwrap()
            .remove(0);
        assert_eq!(first.index, 0);
        assert_eq!(first.offset, 128);
        assert_eq!(first.record.target, "SYSTEM");
        assert_eq!(first.record.packet, "META");
        assert_eq!(first.delay_seconds, 0.0);

        let second = replay.step().unwrap().remove(0);
        assert_eq!(second.index, 1);
        assert_eq!(second.offset, 340);
        assert_eq!(second.record.target, "INST");
        assert_eq!(second.record.packet, "HEALTH_STATUS");
        assert_eq!(second.delay_seconds, 0.0);
        assert_eq!(replay.state(), ReplayState::EndOfFile);
        assert!(replay.step().unwrap().is_empty());
    }

    #[test]
    fn replay_seek_pause_resume_stop_and_cancel() {
        let mut replay =
            PacketReplay::open(fixture_path(), ReplayTimingMode::Immediate, 4).unwrap();

        replay
            .handle_command(ReplayCommand::SeekOffset(340))
            .unwrap();
        assert_eq!(replay.index(), 1);
        replay.handle_command(ReplayCommand::Start).unwrap();
        assert_eq!(replay.next_packet().unwrap().record.packet, "HEALTH_STATUS");

        replay.handle_command(ReplayCommand::SeekIndex(0)).unwrap();
        replay.handle_command(ReplayCommand::Pause).unwrap();
        assert_eq!(replay.state(), ReplayState::Paused);
        assert!(replay.step().unwrap().is_empty());
        replay.handle_command(ReplayCommand::Resume).unwrap();
        assert_eq!(replay.state(), ReplayState::Running);
        assert_eq!(replay.step().unwrap().len(), 1);
        replay.handle_command(ReplayCommand::Stop).unwrap();
        assert_eq!(replay.state(), ReplayState::Stopped);
        replay.handle_command(ReplayCommand::Cancel).unwrap();
        assert_eq!(replay.queue_len(), 0);
    }

    #[test]
    fn replay_rejects_invalid_offsets_indices_and_speed() {
        let mut replay = PacketReplay::open(fixture_path(), ReplayTimingMode::Recorded, 4).unwrap();
        assert!(replay
            .handle_command(ReplayCommand::SeekOffset(999))
            .is_err());
        assert_eq!(replay.state(), ReplayState::Failed);
        assert!(replay.last_error().is_some());

        replay
            .handle_command(ReplayCommand::SeekIndex(999))
            .unwrap_err();
        assert!(ReplayTimingMode::FixedSpeed(0.0).validate().is_err());
        assert!(ReplayTimingMode::FixedSpeed(f64::INFINITY)
            .validate()
            .is_err());
    }

    #[test]
    fn replay_fixed_speed_and_queue_bounds() {
        let mut replay =
            PacketReplay::open(fixture_path(), ReplayTimingMode::FixedSpeed(2.0), 1).unwrap();
        replay.set_timing(ReplayTimingMode::Immediate).unwrap();
        replay.handle_command(ReplayCommand::Start).unwrap();
        assert_eq!(replay.queue_len(), 1);
        assert!(replay.step().is_err());
        assert_eq!(replay.state(), ReplayState::Failed);
        assert!(replay.last_error().is_some());
    }

    #[test]
    fn replay_queue_rejects_zero_capacity() {
        assert!(PacketReplay::open(fixture_path(), ReplayTimingMode::Immediate, 0).is_err());
    }
}
