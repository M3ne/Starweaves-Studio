//! Packet identification, extraction, encoding, and validation.

use cosmos_config::{Diagnostic, DiagnosticSeverity, SourceLocation};
use cosmos_model::{
    resolve_numeric_constraint, ByteOrder, ConversionDefinition, DataType, ItemDefinition,
    NumericConstraint, PacketDefinition, PacketKind, ProjectModel,
};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodecErrorKind {
    OutOfBounds,
    InvalidWidth,
    InvalidValue,
    UnsupportedDataType,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodecError {
    pub kind: CodecErrorKind,
    pub message: String,
}

impl CodecError {
    fn new(kind: CodecErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn diagnostic(&self, location: SourceLocation) -> Diagnostic {
        Diagnostic {
            severity: DiagnosticSeverity::Error,
            message: self.message.clone(),
            location,
        }
    }
}

pub type CodecResult<T> = Result<T, CodecError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitBuffer {
    bytes: Vec<u8>,
    position: usize,
    bit_length: usize,
}

impl BitBuffer {
    pub fn new(bit_length: usize) -> CodecResult<Self> {
        let byte_length = bit_length
            .checked_add(7)
            .and_then(|length| length.checked_div(8))
            .ok_or_else(|| CodecError::new(CodecErrorKind::InvalidWidth, "invalid bit length"))?;
        Ok(Self {
            bytes: vec![0; byte_length],
            position: 0,
            bit_length,
        })
    }

    pub fn from_bytes(bytes: impl AsRef<[u8]>) -> Self {
        Self {
            bytes: bytes.as_ref().to_vec(),
            position: 0,
            bit_length: bytes.as_ref().len() * 8,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn len_bits(&self) -> usize {
        self.bit_length
    }

    pub fn remaining_bits(&self) -> usize {
        self.len_bits().saturating_sub(self.position)
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn set_position(&mut self, bit_position: usize) -> CodecResult<()> {
        if bit_position > self.len_bits() {
            return Err(CodecError::new(
                CodecErrorKind::OutOfBounds,
                "bit position exceeds buffer length",
            ));
        }
        self.position = bit_position;
        Ok(())
    }

    fn check_read(&self, bit_length: usize) -> CodecResult<()> {
        if bit_length == 0 {
            return Err(CodecError::new(
                CodecErrorKind::InvalidWidth,
                "bit width must be greater than zero",
            ));
        }
        if bit_length > 128 {
            return Err(CodecError::new(
                CodecErrorKind::InvalidWidth,
                "bit width exceeds 128 bits",
            ));
        }
        let end = self
            .position
            .checked_add(bit_length)
            .ok_or_else(|| CodecError::new(CodecErrorKind::InvalidWidth, "invalid bit range"))?;
        if end > self.len_bits() {
            return Err(CodecError::new(
                CodecErrorKind::OutOfBounds,
                "read exceeds buffer length",
            ));
        }
        Ok(())
    }

    fn check_write(&mut self, bit_length: usize) -> CodecResult<()> {
        self.check_read(bit_length)
    }

    pub fn read_uint(&mut self, bit_length: usize, byte_order: ByteOrder) -> CodecResult<u128> {
        self.check_read(bit_length)?;
        let mut value = 0u128;

        if byte_order == ByteOrder::LittleEndian && bit_length % 8 == 0 {
            for byte_index in 0..(bit_length / 8) {
                let start = self.position + byte_index * 8;
                let mut byte = 0u128;
                for bit in 0..8 {
                    byte |=
                        u128::from((self.bytes[(start + bit) / 8] >> (7 - (start + bit) % 8)) & 1)
                            << (7 - bit);
                }
                value |= byte << (byte_index * 8);
            }
        } else {
            for bit in 0..bit_length {
                let absolute = self.position + bit;
                let bit_value = u128::from((self.bytes[absolute / 8] >> (7 - absolute % 8)) & 1);
                value = (value << 1) | bit_value;
            }
        }

        self.position += bit_length;
        Ok(value)
    }

    pub fn write_uint(
        &mut self,
        value: u128,
        bit_length: usize,
        byte_order: ByteOrder,
    ) -> CodecResult<()> {
        self.check_write(bit_length)?;
        let available = if bit_length == 128 {
            u128::MAX
        } else {
            (1u128 << bit_length) - 1
        };
        if value & !available != 0 {
            return Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "unsigned value exceeds bit width",
            ));
        }

        if byte_order == ByteOrder::LittleEndian && bit_length % 8 == 0 {
            for byte_index in 0..(bit_length / 8) {
                let byte = ((value >> (byte_index * 8)) & 0xff) as u8;
                let start = self.position + byte_index * 8;
                for bit in 0..8 {
                    let absolute = start + bit;
                    let mask = 1u8 << (7 - absolute % 8);
                    if byte & (1 << (7 - bit)) != 0 {
                        self.bytes[absolute / 8] |= mask;
                    } else {
                        self.bytes[absolute / 8] &= !mask;
                    }
                }
            }
        } else {
            for bit in 0..bit_length {
                let absolute = self.position + bit;
                let shift = bit_length - 1 - bit;
                let mask = 1u8 << (7 - absolute % 8);
                if value & (1u128 << shift) != 0 {
                    self.bytes[absolute / 8] |= mask;
                } else {
                    self.bytes[absolute / 8] &= !mask;
                }
            }
        }

        self.position += bit_length;
        Ok(())
    }

    pub fn read_int(&mut self, bit_length: usize, byte_order: ByteOrder) -> CodecResult<i128> {
        let raw = self.read_uint(bit_length, byte_order)?;
        if bit_length == 128 {
            Ok(raw as i128)
        } else if raw & (1u128 << (bit_length - 1)) != 0 {
            Ok((raw | (!0u128 << bit_length)) as i128)
        } else {
            Ok(raw as i128)
        }
    }

    pub fn write_int(
        &mut self,
        value: i128,
        bit_length: usize,
        byte_order: ByteOrder,
    ) -> CodecResult<()> {
        if bit_length == 0 {
            return Err(CodecError::new(
                CodecErrorKind::InvalidWidth,
                "bit width must be greater than zero",
            ));
        }
        if bit_length > 128 {
            return Err(CodecError::new(
                CodecErrorKind::InvalidWidth,
                "bit width exceeds 128 bits",
            ));
        }

        if bit_length < 128 {
            let signed_bits = 128 - bit_length;
            let minimum = i128::MIN >> signed_bits;
            let maximum = i128::MAX >> signed_bits;
            if value < minimum || value > maximum {
                return Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "signed value exceeds bit width",
                ));
            }
        }

        let raw = if bit_length == 128 {
            value as u128
        } else {
            (value as u128) & ((1u128 << bit_length) - 1)
        };
        self.write_uint(raw, bit_length, byte_order)
    }

    pub fn read_float32(&mut self, byte_order: ByteOrder) -> CodecResult<f32> {
        let bits = self.read_uint(32, byte_order)? as u32;
        Ok(f32::from_bits(bits))
    }

    pub fn write_float32(&mut self, value: f32, byte_order: ByteOrder) -> CodecResult<()> {
        if !value.is_finite() {
            return Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "non-finite floating-point values cannot be encoded",
            ));
        }
        self.write_uint(u128::from(value.to_bits()), 32, byte_order)
    }

    pub fn read_float64(&mut self, byte_order: ByteOrder) -> CodecResult<f64> {
        let bits = self.read_uint(64, byte_order)? as u64;
        Ok(f64::from_bits(bits))
    }

    pub fn write_float64(&mut self, value: f64, byte_order: ByteOrder) -> CodecResult<()> {
        if !value.is_finite() {
            return Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "non-finite floating-point values cannot be encoded",
            ));
        }
        self.write_uint(u128::from(value.to_bits()), 64, byte_order)
    }

    pub fn read_bytes(&mut self, byte_length: usize) -> CodecResult<Vec<u8>> {
        byte_length
            .checked_mul(8)
            .ok_or_else(|| CodecError::new(CodecErrorKind::InvalidWidth, "invalid byte length"))?;
        let mut output = vec![0; byte_length];
        for byte in &mut output {
            *byte = self.read_uint(8, ByteOrder::BigEndian)? as u8;
        }
        Ok(output)
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> CodecResult<()> {
        for byte in bytes {
            self.write_uint(u128::from(*byte), 8, ByteOrder::BigEndian)?;
        }
        Ok(())
    }

    pub fn read_string(&mut self, bit_length: usize) -> CodecResult<Vec<u8>> {
        if bit_length % 8 != 0 {
            return Err(CodecError::new(
                CodecErrorKind::InvalidWidth,
                "string and block widths must contain whole bytes",
            ));
        }
        self.read_bytes(bit_length / 8)
    }

    pub fn write_string(&mut self, bytes: &[u8], bit_length: usize) -> CodecResult<()> {
        if bit_length % 8 != 0 {
            return Err(CodecError::new(
                CodecErrorKind::InvalidWidth,
                "string and block widths must contain whole bytes",
            ));
        }
        let byte_length = bit_length / 8;
        if bytes.len() > byte_length {
            return Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "string/block value length does not match item width",
            ));
        }
        self.write_bytes(bytes)?;
        self.write_bytes(&vec![0; byte_length - bytes.len()])
    }

    pub fn read_item(
        &mut self,
        item: &ItemDefinition,
        packet_byte_order: ByteOrder,
    ) -> CodecResult<ItemBits> {
        if item.bit_offset < 0 {
            return Err(CodecError::new(
                CodecErrorKind::UnsupportedDataType,
                "negative item offsets require packet-layout processing",
            ));
        }
        let absolute = item.bit_offset as usize;
        self.set_position(absolute)?;

        match item.data_type {
            DataType::Uint => Ok(ItemBits::Unsigned(
                self.read_uint(item.bit_size, item.byte_order.unwrap_or(packet_byte_order))?,
            )),
            DataType::Int => Ok(ItemBits::Signed(
                self.read_int(item.bit_size, item.byte_order.unwrap_or(packet_byte_order))?,
            )),
            DataType::Float if item.bit_size == 32 => Ok(ItemBits::Float32(
                self.read_float32(item.byte_order.unwrap_or(packet_byte_order))?,
            )),
            DataType::Float if item.bit_size == 64 => Ok(ItemBits::Float64(
                self.read_float64(item.byte_order.unwrap_or(packet_byte_order))?,
            )),
            DataType::Float => Err(CodecError::new(
                CodecErrorKind::InvalidWidth,
                "floating-point items must be 32 or 64 bits",
            )),
            DataType::String | DataType::Block => {
                Ok(ItemBits::Bytes(self.read_string(item.bit_size)?))
            }
            DataType::Derived => Err(CodecError::new(
                CodecErrorKind::UnsupportedDataType,
                "derived items require conversion and runtime processing",
            )),
        }
    }

    pub fn read_fixed_array(
        &mut self,
        element_count: usize,
        element_width: usize,
        element_type: DataType,
        byte_order: ByteOrder,
    ) -> CodecResult<Vec<ItemBits>> {
        let mut values = Vec::with_capacity(element_count);
        for _ in 0..element_count {
            match element_type {
                DataType::Uint => values.push(ItemBits::Unsigned(
                    self.read_uint(element_width, byte_order)?,
                )),
                DataType::Int => {
                    values.push(ItemBits::Signed(self.read_int(element_width, byte_order)?))
                }
                DataType::Float if element_width == 32 => {
                    values.push(ItemBits::Float32(self.read_float32(byte_order)?));
                }
                DataType::Float if element_width == 64 => {
                    values.push(ItemBits::Float64(self.read_float64(byte_order)?));
                }
                DataType::Float => {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidWidth,
                        "floating-point array elements must be 32 or 64 bits",
                    ));
                }
                DataType::String | DataType::Block | DataType::Derived => {
                    return Err(CodecError::new(
                        CodecErrorKind::UnsupportedDataType,
                        "fixed array element type is unsupported",
                    ));
                }
            }
        }
        Ok(values)
    }

    pub fn write_fixed_array(
        &mut self,
        values: &[ItemBits],
        element_width: usize,
        element_type: DataType,
        byte_order: ByteOrder,
    ) -> CodecResult<()> {
        for value in values {
            match (element_type, value) {
                (DataType::Uint, ItemBits::Unsigned(value)) => {
                    self.write_uint(*value, element_width, byte_order)?;
                }
                (DataType::Int, ItemBits::Signed(value)) => {
                    self.write_int(*value, element_width, byte_order)?;
                }
                (DataType::Float, ItemBits::Float32(value)) if element_width == 32 => {
                    self.write_float32(*value, byte_order)?;
                }
                (DataType::Float, ItemBits::Float64(value)) if element_width == 64 => {
                    self.write_float64(*value, byte_order)?;
                }
                (_, _) => {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "array value does not match the fixed array element type",
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ItemBits {
    Unsigned(u128),
    Signed(i128),
    Float32(f32),
    Float64(f64),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PacketValue {
    Integer(i128),
    Unsigned(u128),
    Float(f64),
    String(Vec<u8>),
    Array(Vec<PacketValue>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PacketIdentity {
    pub target: String,
    pub packet: String,
    pub kind: PacketKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PacketValueSet {
    pub packet: PacketIdentity,
    pub raw: HashMap<String, PacketValue>,
    pub converted: HashMap<String, PacketValue>,
    pub formatted: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PacketRuntimeMetadata {
    pub packet_time_seconds: Option<f64>,
    pub receive_time_seconds: Option<f64>,
    pub received_count: u64,
    pub packet_count: u64,
    pub stale: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitsState {
    Blue,
    Green,
    YellowLow,
    YellowHigh,
    RedLow,
    RedHigh,
    Stale,
    Disabled,
}

impl LimitsState {
    pub fn as_str(self) -> &'static str {
        match self {
            LimitsState::Blue => "BLUE",
            LimitsState::Green => "GREEN",
            LimitsState::YellowLow => "YELLOW_LOW",
            LimitsState::YellowHigh => "YELLOW_HIGH",
            LimitsState::RedLow => "RED_LOW",
            LimitsState::RedHigh => "RED_HIGH",
            LimitsState::Stale => "STALE",
            LimitsState::Disabled => "DISABLED",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemRuntimeState {
    pub limits_state: LimitsState,
    pub stale: bool,
    pub limits_persistence: u32,
    pub last_converted_value: Option<PacketValue>,
}

impl Default for ItemRuntimeState {
    fn default() -> Self {
        Self {
            limits_state: LimitsState::Blue,
            stale: false,
            limits_persistence: 0,
            last_converted_value: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessorRuntimeState {
    pub recent_samples: Vec<f64>,
    pub low_watermark: Option<f64>,
    pub high_watermark: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PacketRuntimeState {
    pub packet_count: u64,
    pub received_count: u64,
    pub packet_time_seconds: Option<f64>,
    pub receive_time_seconds: Option<f64>,
    pub stale: bool,
    pub items: HashMap<String, ItemRuntimeState>,
    pub processors: HashMap<String, ProcessorRuntimeState>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EncodedPacket {
    pub identity: PacketIdentity,
    pub buffer: Vec<u8>,
    pub effective_values: PacketValueSet,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedPacket {
    pub identity: PacketIdentity,
    pub values: PacketValueSet,
    pub metadata: PacketRuntimeMetadata,
}

#[derive(Clone, Debug, Default)]
pub struct DecodeTelemetryRequest {
    pub packet_time_seconds: Option<f64>,
    pub receive_time_seconds: Option<f64>,
    pub received_count: u64,
    pub packet_count: u64,
}

fn identity(packet: &PacketDefinition) -> PacketIdentity {
    PacketIdentity {
        target: packet.target.clone(),
        packet: packet.name.clone(),
        kind: packet.kind,
    }
}

fn numeric_packet_value(value: &PacketValue) -> Option<f64> {
    match value {
        PacketValue::Float(value) => Some(*value),
        PacketValue::Integer(value) => Some(*value as f64),
        PacketValue::Unsigned(value) => Some(*value as f64),
        _ => None,
    }
}

fn parse_persistence(value: &str) -> CodecResult<u32> {
    let value = value.trim();
    let parsed = if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        value.parse::<u32>().ok()
    }
    .ok_or_else(|| {
        CodecError::new(
            CodecErrorKind::InvalidValue,
            "limits persistence is outside the supported u32 range",
        )
    })?;
    Ok(parsed)
}

fn parse_threshold(value: &str) -> CodecResult<f64> {
    let value = value.trim();
    let parsed = if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        if hex.contains(['p', 'P']) {
            parse_rust_hex_float(hex)
        } else {
            u64::from_str_radix(hex, 16).ok().map(|value| value as f64)
        }
    } else {
        value.parse::<f64>().ok()
    }
    .ok_or_else(|| {
        CodecError::new(
            CodecErrorKind::InvalidValue,
            "limits threshold is not a finite supported number",
        )
    })?;
    if !parsed.is_finite() {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "limits threshold is not finite",
        ));
    }
    Ok(parsed)
}

fn parse_rust_hex_float(hex: &str) -> Option<f64> {
    let exponent = hex.find(['p', 'P']);
    let (mantissa, exponent) = if let Some(index) = exponent {
        (&hex[..index], Some(&hex[index + 1..]))
    } else {
        (hex, None)
    };
    let exponent = if let Some(exponent) = exponent {
        let exponent = exponent.strip_prefix('+').unwrap_or(exponent);
        exponent.parse::<i32>().ok()?
    } else {
        0
    };
    let (whole, fraction) = if let Some(index) = mantissa.find('.') {
        (&mantissa[..index], &mantissa[index + 1..])
    } else {
        (mantissa, "")
    };
    if whole.is_empty() {
        return None;
    }
    let mut value = u64::from_str_radix(whole, 16).ok()? as f64;
    if !fraction.is_empty() {
        let mut divisor = 16.0f64;
        for digit in fraction.chars() {
            let digit = digit.to_digit(16)? as f64;
            value += digit / divisor;
            divisor *= 16.0;
        }
    }
    let result = value * 2.0f64.powi(exponent);
    result.is_finite().then_some(result)
}

pub fn evaluate_limits(
    item: &ItemDefinition,
    value: f64,
    limits_set_name: Option<&str>,
    state: &mut ItemRuntimeState,
) -> CodecResult<LimitsState> {
    if item.limits.is_empty() {
        state.limits_state = LimitsState::Disabled;
        return Ok(LimitsState::Disabled);
    }

    let limits = limits_set_name
        .and_then(|name| {
            item.limits
                .iter()
                .find(|limits| limits.name.eq_ignore_ascii_case(name))
        })
        .or_else(|| item.limits.first())
        .ok_or_else(|| CodecError::new(CodecErrorKind::InvalidValue, "limits set was not found"))?;

    if limits.enabled.eq_ignore_ascii_case("DISABLED") {
        state.limits_state = LimitsState::Disabled;
        return Ok(LimitsState::Disabled);
    }

    let thresholds: Vec<f64> = limits
        .thresholds
        .iter()
        .map(|threshold| parse_threshold(threshold))
        .collect::<CodecResult<_>>()?;
    if thresholds.len() < 4 {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "limits set requires red-low, yellow-low, yellow-high, and red-high thresholds",
        ));
    }

    let red_low = thresholds[0];
    let yellow_low = thresholds[1];
    let yellow_high = thresholds[2];
    let red_high = thresholds[3];
    if red_low > yellow_low || yellow_low > yellow_high || yellow_high > red_high {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "limits thresholds are out of order",
        ));
    }

    let next = if value <= red_low {
        LimitsState::RedLow
    } else if value < yellow_low {
        LimitsState::YellowLow
    } else if value >= red_high {
        LimitsState::RedHigh
    } else if value > yellow_high {
        LimitsState::YellowHigh
    } else {
        LimitsState::Blue
    };

    let out_of_limits = matches!(
        next,
        LimitsState::YellowLow
            | LimitsState::YellowHigh
            | LimitsState::RedLow
            | LimitsState::RedHigh
    );
    if out_of_limits {
        state.limits_persistence = state.limits_persistence.saturating_add(1);
        let persistence = parse_persistence(&limits.persistence)?;
        if persistence == 0 || state.limits_persistence >= persistence {
            state.limits_state = next;
        }
    } else {
        state.limits_persistence = 0;
        state.limits_state = next;
    }
    Ok(state.limits_state)
}

pub fn update_packet_runtime(
    packet: &PacketDefinition,
    runtime: &mut PacketRuntimeState,
    receive_time_seconds: Option<f64>,
    packet_time_seconds: Option<f64>,
) {
    runtime.packet_count = runtime.packet_count.saturating_add(1);
    runtime.received_count = runtime.received_count.saturating_add(1);
    runtime.packet_time_seconds = packet_time_seconds.or(receive_time_seconds);
    runtime.receive_time_seconds = receive_time_seconds;
    runtime.stale = false;
    for item in &packet.items {
        runtime
            .items
            .entry(item.name.to_ascii_uppercase())
            .or_default();
    }
}

pub fn update_processor(
    packet: &PacketDefinition,
    processor_name: &str,
    packet_raw: &HashMap<String, PacketValue>,
    runtime: &mut PacketRuntimeState,
) -> CodecResult<()> {
    let processor = packet
        .processors
        .iter()
        .find(|processor| processor.name.eq_ignore_ascii_case(processor_name))
        .ok_or_else(|| {
            CodecError::new(
                CodecErrorKind::InvalidValue,
                "processor declaration was not found",
            )
        })?;

    let source_name = processor
        .arguments
        .first()
        .ok_or_else(|| {
            CodecError::new(
                CodecErrorKind::InvalidValue,
                "processor requires a source item argument",
            )
        })?
        .clone();
    let value = numeric_packet_value(
        packet_raw
            .get(&source_name.to_ascii_uppercase())
            .ok_or_else(|| {
                CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "processor source item is missing",
                )
            })?,
    )
    .ok_or_else(|| {
        CodecError::new(
            CodecErrorKind::InvalidValue,
            "processor source item is not numeric",
        )
    })?;

    let state = runtime
        .processors
        .entry(processor.name.to_ascii_uppercase())
        .or_default();
    let class_name = processor
        .class_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(processor.class_name.as_str())
        .strip_suffix(".rb")
        .unwrap_or(processor.class_name.as_str());

    match class_name {
        "statistics_processor" => {
            let sample_limit = processor
                .arguments
                .get(1)
                .and_then(|argument| argument.parse::<usize>().ok())
                .unwrap_or(100);
            state.recent_samples.push(value);
            if state.recent_samples.len() > sample_limit {
                let excess = state.recent_samples.len() - sample_limit;
                state.recent_samples.drain(0..excess);
            }
        }
        "watermark_processor" => {
            state.low_watermark = Some(
                state
                    .low_watermark
                    .map_or(value, |current| current.min(value)),
            );
            state.high_watermark = Some(
                state
                    .high_watermark
                    .map_or(value, |current| current.max(value)),
            );
        }
        _ => {
            return Err(CodecError::new(
                CodecErrorKind::UnsupportedDataType,
                "custom processor requires the Ruby compatibility bridge",
            ))
        }
    }
    Ok(())
}

pub fn processor_value(
    runtime: &PacketRuntimeState,
    processor_name: &str,
    field: &str,
) -> CodecResult<f64> {
    let state = runtime
        .processors
        .get(&processor_name.to_ascii_uppercase())
        .ok_or_else(|| {
            CodecError::new(
                CodecErrorKind::InvalidValue,
                "processor runtime state is missing",
            )
        })?;
    match field.to_ascii_uppercase().as_str() {
        "MAX" => state
            .recent_samples
            .iter()
            .copied()
            .reduce(f64::max)
            .ok_or_else(|| {
                CodecError::new(CodecErrorKind::InvalidValue, "processor has no samples")
            }),
        "MIN" => state
            .recent_samples
            .iter()
            .copied()
            .reduce(f64::min)
            .ok_or_else(|| {
                CodecError::new(CodecErrorKind::InvalidValue, "processor has no samples")
            }),
        "MEAN" => {
            if state.recent_samples.is_empty() {
                Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "processor has no samples",
                ))
            } else {
                Ok(state.recent_samples.iter().sum::<f64>() / state.recent_samples.len() as f64)
            }
        }

        "STDDEV" => {
            if state.recent_samples.is_empty() {
                Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "processor has no samples",
                ))
            } else {
                let mean =
                    state.recent_samples.iter().sum::<f64>() / state.recent_samples.len() as f64;
                Ok((state
                    .recent_samples
                    .iter()
                    .map(|value| (value - mean).powi(2))
                    .sum::<f64>()
                    / state.recent_samples.len() as f64)
                    .sqrt())
            }
        }
        "HIGH_WATER" => state.high_watermark.ok_or_else(|| {
            CodecError::new(
                CodecErrorKind::InvalidValue,
                "processor has no high watermark",
            )
        }),
        "LOW_WATER" => state.low_watermark.ok_or_else(|| {
            CodecError::new(
                CodecErrorKind::InvalidValue,
                "processor has no low watermark",
            )
        }),
        _ => Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "unknown processor derived field",
        )),
    }
}

pub fn limits_group_contains(
    project: &ProjectModel,
    group_name: &str,
    target: &str,
    packet: &str,
    item: &str,
) -> bool {
    project.limits_groups.iter().any(|group| {
        group.name.eq_ignore_ascii_case(group_name)
            && group.items.iter().any(|member| {
                member.target.eq_ignore_ascii_case(target)
                    && member.packet.eq_ignore_ascii_case(packet)
                    && member.item.eq_ignore_ascii_case(item)
            })
    })
}

pub fn mark_packet_stale(runtime: &mut PacketRuntimeState) {
    runtime.stale = true;
    for item in runtime.items.values_mut() {
        item.stale = true;
        item.limits_state = LimitsState::Stale;
    }
}

fn find_packet<'a>(
    project: &'a ProjectModel,
    target: &str,
    packet: &str,
) -> Option<&'a PacketDefinition> {
    project.packets.iter().find(|candidate| {
        candidate.target.eq_ignore_ascii_case(target) && candidate.name.eq_ignore_ascii_case(packet)
    })
}

fn diagnostic_result<T>(error: CodecError, location: SourceLocation) -> CodecOperationResult<T> {
    CodecOperationResult {
        value: None,
        diagnostics: vec![error.diagnostic(location)],
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodecOperationResult<T> {
    pub value: Option<T>,
    pub diagnostics: Vec<Diagnostic>,
}

fn packet_value_to_unsigned(value: &PacketValue) -> CodecResult<u128> {
    match value {
        PacketValue::Unsigned(value) => Ok(*value),
        PacketValue::Integer(value) if *value >= 0 => Ok(*value as u128),
        PacketValue::Float(value) => {
            if value.fract() != 0.0 {
                Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "floating-point value is not an integer",
                ))
            } else if *value < 0.0 {
                Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "negative value cannot be encoded as unsigned",
                ))
            } else if *value > u128::MAX as f64 {
                Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "unsigned value exceeds u128 range",
                ))
            } else {
                Ok(*value as u128)
            }
        }
        PacketValue::String(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            text.parse::<u128>().map_err(|_| {
                CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "string value is not a valid unsigned integer",
                )
            })
        }
        _ => Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "value is not valid for an unsigned item",
        )),
    }
}

fn packet_value_to_signed(value: &PacketValue) -> CodecResult<i128> {
    match value {
        PacketValue::Integer(value) => Ok(*value),
        PacketValue::Unsigned(value) if *value <= i128::MAX as u128 => Ok(*value as i128),
        PacketValue::Float(value) if value.fract() == 0.0 => {
            if *value < i128::MIN as f64 || *value > i128::MAX as f64 {
                Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "integer value exceeds i128 range",
                ))
            } else {
                Ok(*value as i128)
            }
        }
        PacketValue::String(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            text.parse::<i128>().map_err(|_| {
                CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "string value is not a valid signed integer",
                )
            })
        }
        _ => Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "value is not valid for a signed item",
        )),
    }
}

fn parse_unsigned_text(text: &str) -> Option<u128> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u128::from_str_radix(hex, 16).ok()
    } else {
        text.parse::<u128>().ok()
    }
}

fn parse_default_unsigned(item: &ItemDefinition) -> Option<PacketValue> {
    let default = item
        .constraints
        .default_value
        .as_ref()
        .or(item.id_value.as_ref())?;
    parse_unsigned_text(default)
        .map(PacketValue::Unsigned)
        .or_else(|| {
            resolve_state_value(item, default)
                .map(|value| PacketValue::Unsigned(parse_unsigned_text(&value).unwrap_or_default()))
        })
}

fn parse_default_signed(item: &ItemDefinition) -> Option<PacketValue> {
    let default = item
        .constraints
        .default_value
        .as_ref()
        .or(item.id_value.as_ref())?;
    default
        .parse::<i128>()
        .ok()
        .map(PacketValue::Integer)
        .or_else(|| {
            resolve_state_value(item, default)
                .and_then(|value| value.parse::<i128>().ok().map(PacketValue::Integer))
        })
}

fn resolve_state_value(item: &ItemDefinition, input: &str) -> Option<String> {
    let input = input.trim();
    if let Some(state) = item.states.iter().find(|state| {
        state.name.eq_ignore_ascii_case(input) || state.value.eq_ignore_ascii_case(input)
    }) {
        return Some(state.value.clone());
    }
    None
}

fn resolve_default(item: &ItemDefinition) -> Option<PacketValue> {
    match item.data_type {
        DataType::Uint => parse_default_unsigned(item),
        DataType::Int => parse_default_signed(item),
        DataType::Float => item
            .constraints
            .default_value
            .as_ref()
            .and_then(|value| value.parse::<f64>().ok())
            .map(PacketValue::Float)
            .or_else(|| {
                item.id_value
                    .as_ref()
                    .and_then(|value| value.parse::<f64>().ok())
                    .map(PacketValue::Float)
            }),
        DataType::String | DataType::Block => item
            .constraints
            .default_value
            .as_ref()
            .or(item.id_value.as_ref())
            .map(|value| {
                if value.trim_start().starts_with("0x") || value.trim_start().starts_with("0X") {
                    PacketValue::String(parse_hex_bytes(value).unwrap_or_default())
                } else {
                    PacketValue::String(value.as_bytes().to_vec())
                }
            }),
        DataType::Derived => None,
    }
}

fn parse_hex_bytes(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))?;
    if hex.len() % 2 != 0 {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).ok())
        .collect()
}

fn resolve_parameter_value(
    item: &ItemDefinition,
    input: Option<&PacketValue>,
) -> CodecResult<PacketValue> {
    if let Some(input) = input {
        return match item.data_type {
            DataType::Uint => {
                let numeric = match input {
                    PacketValue::String(bytes) => {
                        let text = String::from_utf8_lossy(bytes);
                        resolve_state_value(item, &text)
                            .and_then(|value| parse_unsigned_text(&value))
                            .ok_or_else(|| {
                                CodecError::new(
                                    CodecErrorKind::InvalidValue,
                                    "string value is not a known state or unsigned integer",
                                )
                            })?
                    }
                    _ => packet_value_to_unsigned(input)?,
                };
                Ok(PacketValue::Unsigned(numeric))
            }
            DataType::Int => Ok(PacketValue::Integer(packet_value_to_signed(input)?)),
            DataType::Float => match input {
                PacketValue::Float(value) => Ok(PacketValue::Float(*value)),
                PacketValue::Integer(value) => Ok(PacketValue::Float(*value as f64)),
                PacketValue::Unsigned(value) => Ok(PacketValue::Float(*value as f64)),
                _ => Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "value is not valid for a floating-point item",
                )),
            },
            DataType::String | DataType::Block => match input {
                PacketValue::String(value) => Ok(PacketValue::String(value.clone())),
                PacketValue::Integer(value) => {
                    Ok(PacketValue::String(value.to_string().into_bytes()))
                }
                PacketValue::Unsigned(value) => {
                    Ok(PacketValue::String(value.to_string().into_bytes()))
                }
                _ => Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "value is not valid for a string/block item",
                )),
            },
            DataType::Derived => Err(CodecError::new(
                CodecErrorKind::UnsupportedDataType,
                "derived items cannot be command parameters",
            )),
        };
    }
    resolve_default(item).ok_or_else(|| {
        CodecError::new(
            CodecErrorKind::InvalidValue,
            "required or missing command parameter has no default",
        )
    })
}

fn resolved_numeric_value(value: &PacketValue) -> CodecResult<f64> {
    match value {
        PacketValue::Unsigned(value) => {
            if *value > f64::MAX as u128 {
                Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "integer value exceeds floating-point validation range",
                ))
            } else {
                Ok(*value as f64)
            }
        }
        PacketValue::Integer(value) => Ok(*value as f64),
        PacketValue::Float(value) => {
            if !value.is_finite() {
                Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "non-finite floating-point value",
                ))
            } else {
                Ok(*value)
            }
        }
        _ => Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "value is not numeric",
        )),
    }
}

fn validate_numeric_constraints(item: &ItemDefinition, value: &PacketValue) -> CodecResult<()> {
    let minimum = item
        .constraints
        .minimum
        .as_deref()
        .map(|text| resolve_numeric_constraint(text, item.data_type, item.bit_size))
        .transpose()
        .map_err(|message| CodecError::new(CodecErrorKind::InvalidValue, message))?;
    let maximum = item
        .constraints
        .maximum
        .as_deref()
        .map(|text| resolve_numeric_constraint(text, item.data_type, item.bit_size))
        .transpose()
        .map_err(|message| CodecError::new(CodecErrorKind::InvalidValue, message))?;

    match (item.data_type, value) {
        (DataType::Uint, PacketValue::Unsigned(value)) => {
            if let Some(NumericConstraint::Integer(minimum)) = minimum {
                if (*value as i128) < minimum {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "command parameter is below its minimum",
                    ));
                }
            }
            if let Some(NumericConstraint::Integer(maximum)) = maximum {
                if *value > maximum as u128 {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "command parameter exceeds its maximum",
                    ));
                }
            }
        }
        (DataType::Int, PacketValue::Integer(value)) => {
            if let Some(NumericConstraint::Integer(minimum)) = minimum {
                if *value < minimum {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "command parameter is below its minimum",
                    ));
                }
            }
            if let Some(NumericConstraint::Integer(maximum)) = maximum {
                if *value > maximum {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "command parameter exceeds its maximum",
                    ));
                }
            }
        }
        (DataType::Float, _) => {
            let value = resolved_numeric_value(value)?;
            if let Some(NumericConstraint::Float(minimum)) = minimum {
                if value < minimum {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "command parameter is below its minimum",
                    ));
                }
            }
            if let Some(NumericConstraint::Float(maximum)) = maximum {
                if value > maximum {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "command parameter exceeds its maximum",
                    ));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_state_value(item: &ItemDefinition, value: &PacketValue) -> CodecResult<()> {
    if item.states.is_empty() {
        return Ok(());
    }
    let input = match value {
        PacketValue::Unsigned(value) => value.to_string(),
        PacketValue::Integer(value) => value.to_string(),
        PacketValue::String(value) => String::from_utf8_lossy(value).into_owned(),
        _ => return Ok(()),
    };
    if item.states.iter().any(|state| {
        state.name.eq_ignore_ascii_case(&input) || state.value.eq_ignore_ascii_case(&input)
    }) {
        Ok(())
    } else {
        Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "command parameter is not a known item state",
        ))
    }
}

fn apply_integer_overflow(item: &ItemDefinition, value: PacketValue) -> CodecResult<PacketValue> {
    match (item.data_type, value) {
        (DataType::Uint, PacketValue::Unsigned(value)) => {
            let mode = item.overflow.as_deref().unwrap_or("ERROR");
            let available = if item.bit_size >= 128 {
                u128::MAX
            } else {
                (1u128 << item.bit_size) - 1
            };
            if value <= available {
                Ok(PacketValue::Unsigned(value))
            } else {
                match mode {
                    "TRUNCATE" => Ok(PacketValue::Unsigned(value & available)),
                    "SATURATE" => Ok(PacketValue::Unsigned(available)),
                    "ERROR" | "ERROR_ALLOW_HEX" => Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "unsigned command parameter exceeds item width",
                    )),
                    _ => Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "unsupported overflow mode",
                    )),
                }
            }
        }
        (DataType::Int, PacketValue::Integer(value)) => {
            let mode = item.overflow.as_deref().unwrap_or("ERROR");
            if item.bit_size == 0 || item.bit_size > 128 {
                return Err(CodecError::new(
                    CodecErrorKind::InvalidWidth,
                    "signed item width is unsupported",
                ));
            }
            let minimum = if item.bit_size == 128 {
                i128::MIN
            } else {
                i128::MIN >> (128 - item.bit_size)
            };
            let maximum = if item.bit_size == 128 {
                i128::MAX
            } else {
                i128::MAX >> (128 - item.bit_size)
            };
            if value >= minimum && value <= maximum {
                Ok(PacketValue::Integer(value))
            } else {
                match mode {
                    "TRUNCATE" => {
                        let mask = if item.bit_size == 128 {
                            u128::MAX
                        } else {
                            (1u128 << item.bit_size) - 1
                        };
                        let raw = (value as u128) & mask;
                        let truncated = if item.bit_size == 128 {
                            raw as i128
                        } else if raw & (1u128 << (item.bit_size - 1)) != 0 {
                            (raw | (!0u128 << item.bit_size)) as i128
                        } else {
                            raw as i128
                        };
                        Ok(PacketValue::Integer(truncated))
                    }
                    "SATURATE" => Ok(PacketValue::Integer(if value < minimum {
                        minimum
                    } else {
                        maximum
                    })),
                    "ERROR" | "ERROR_ALLOW_HEX" => Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "signed command parameter exceeds item width",
                    )),
                    _ => Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "unsupported overflow mode",
                    )),
                }
            }
        }
        (_, value) => Ok(value),
    }
}

pub fn resolve_command_parameter(
    item: &ItemDefinition,
    input: Option<&PacketValue>,
) -> CodecResult<PacketValue> {
    let resolved = resolve_parameter_value(item, input)?;
    validate_state_value(item, &resolved)?;
    validate_numeric_constraints(item, &resolved)?;
    apply_integer_overflow(item, resolved)
}

fn apply_polynomial_write(coefficients: &[f64], value: f64) -> f64 {
    coefficients
        .iter()
        .rev()
        .fold(0.0, |result, coefficient| result * value + coefficient)
}

fn encode_item(
    buffer: &mut BitBuffer,
    item: &ItemDefinition,
    packet_byte_order: ByteOrder,
    value: &PacketValue,
) -> CodecResult<()> {
    if item.bit_offset < 0 {
        return Err(CodecError::new(
            CodecErrorKind::UnsupportedDataType,
            "negative item offsets require a packet-layout pass",
        ));
    }
    buffer.set_position(item.bit_offset as usize)?;
    let item_order = item.byte_order.unwrap_or(packet_byte_order);

    match item.data_type {
        DataType::Uint => {
            buffer.write_uint(packet_value_to_unsigned(value)?, item.bit_size, item_order)
        }
        DataType::Int => {
            buffer.write_int(packet_value_to_signed(value)?, item.bit_size, item_order)
        }
        DataType::Float if item.bit_size == 32 => match value {
            PacketValue::Float(value) => buffer.write_float32(*value as f32, item_order),
            PacketValue::Integer(value) => buffer.write_float32(*value as f32, item_order),
            PacketValue::Unsigned(value) => buffer.write_float32(*value as f32, item_order),
            _ => Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "value is not valid for a 32-bit float item",
            )),
        },
        DataType::Float if item.bit_size == 64 => match value {
            PacketValue::Float(value) => buffer.write_float64(*value, item_order),
            PacketValue::Integer(value) => buffer.write_float64(*value as f64, item_order),
            PacketValue::Unsigned(value) => buffer.write_float64(*value as f64, item_order),
            _ => Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "value is not valid for a 64-bit float item",
            )),
        },
        DataType::Float => Err(CodecError::new(
            CodecErrorKind::InvalidWidth,
            "floating-point items must be 32 or 64 bits",
        )),
        DataType::String | DataType::Block => match value {
            PacketValue::String(bytes) => buffer.write_string(bytes, item.bit_size),
            _ => Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "string/block item requires a byte-string value",
            )),
        },
        DataType::Derived => Err(CodecError::new(
            CodecErrorKind::UnsupportedDataType,
            "derived items cannot be command parameters",
        )),
    }
}

pub fn encode_command(
    packet: &PacketDefinition,
    parameters: &HashMap<String, PacketValue>,
) -> CodecOperationResult<EncodedPacket> {
    if packet.kind != PacketKind::Command {
        return CodecOperationResult {
            value: None,
            diagnostics: vec![Diagnostic {
                severity: DiagnosticSeverity::Error,
                message: "packet is not a command".to_string(),
                location: packet.location.clone(),
            }],
        };
    }

    let mut buffer = match BitBuffer::new(packet.length_bits) {
        Ok(buffer) => buffer,
        Err(error) => return diagnostic_result(error, packet.location.clone()),
    };
    let mut effective_values = HashMap::new();

    for item in &packet.items {
        if item.kind == cosmos_model::ItemKind::ArrayParameter {
            let parameter = parameters
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&item.name))
                .map(|(_, value)| value);
            let Some(PacketValue::Array(values)) = parameter else {
                if item.required {
                    return diagnostic_result(
                        CodecError::new(
                            CodecErrorKind::InvalidValue,
                            "required array parameter is missing",
                        ),
                        item.location.clone(),
                    );
                }
                continue;
            };
            if item.bit_offset < 0 {
                continue;
            }
            buffer.set_position(item.bit_offset as usize).ok();
            let item_order = item.byte_order.unwrap_or(packet.byte_order);
            for value in values {
                let value = match apply_integer_overflow(item, value.clone()) {
                    Ok(value) => value,
                    Err(error) => return diagnostic_result(error, item.location.clone()),
                };
                let result = match (item.data_type, &value) {
                    (DataType::Uint, PacketValue::Unsigned(value)) => {
                        buffer.write_uint(*value, item.bit_size, item_order)
                    }
                    (DataType::Int, PacketValue::Integer(value)) => {
                        buffer.write_int(*value, item.bit_size, item_order)
                    }
                    (DataType::Float, PacketValue::Float(value)) if item.bit_size == 32 => {
                        buffer.write_float32(*value as f32, item_order)
                    }
                    (DataType::Float, PacketValue::Float(value)) if item.bit_size == 64 => {
                        buffer.write_float64(*value, item_order)
                    }
                    _ => Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "array value does not match the array item type",
                    )),
                };
                if let Err(error) = result {
                    return diagnostic_result(error, item.location.clone());
                }
            }
            effective_values.insert(
                item.name.to_ascii_uppercase(),
                PacketValue::Array(values.clone()),
            );
            continue;
        }
        if item.bit_offset < 0 {
            continue;
        }
        let parameter = parameters
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&item.name))
            .map(|(_, value)| value);
        let mut value = match resolve_command_parameter(item, parameter) {
            Ok(value) => value,
            Err(error) if item.required => return diagnostic_result(error, item.location.clone()),
            Err(_) => continue,
        };

        for conversion in &item.conversions {
            match conversion {
                ConversionDefinition::PolynomialWrite { coefficients, .. } => {
                    let converted = match &value {
                        PacketValue::Float(value) => {
                            let result = apply_polynomial_write(coefficients, *value);
                            if !result.is_finite() {
                                return diagnostic_result(
                                    CodecError::new(
                                        CodecErrorKind::InvalidValue,
                                        "polynomial write conversion produced a non-finite value",
                                    ),
                                    item.location.clone(),
                                );
                            }
                            PacketValue::Float(result)
                        }
                        PacketValue::Integer(value) => PacketValue::Integer(
                            apply_polynomial_write(coefficients, *value as f64).round() as i128,
                        ),
                        PacketValue::Unsigned(value) => PacketValue::Unsigned(
                            apply_polynomial_write(coefficients, *value as f64).round() as u128,
                        ),
                        _ => value.clone(),
                    };
                    value = converted;
                }
                ConversionDefinition::SegmentedWrite { arguments, .. } => {
                    let numeric = match &value {
                        PacketValue::Float(value) => *value,
                        PacketValue::Integer(value) => *value as f64,
                        PacketValue::Unsigned(value) => *value as f64,
                        _ => {
                            return diagnostic_result(
                                CodecError::new(
                                    CodecErrorKind::InvalidValue,
                                    "segmented write conversion requires numeric input",
                                ),
                                item.location.clone(),
                            )
                        }
                    };
                    let result = match evaluate_segmented(arguments, numeric) {
                        Ok(result) => result,
                        Err(error) => return diagnostic_result(error, item.location.clone()),
                    };
                    value = PacketValue::Float(result);
                }
                ConversionDefinition::NamedWrite { name, .. } => {
                    return diagnostic_result(
                        CodecError::new(
                            CodecErrorKind::UnsupportedDataType,
                            format!(
                                "named write conversion '{}' requires the Ruby compatibility bridge",
                                named_conversion_basename(name)
                            ),
                        ),
                        item.location.clone(),
                    );
                }
                ConversionDefinition::PolynomialRead { .. }
                | ConversionDefinition::NamedRead { .. }
                | ConversionDefinition::SegmentedRead { .. } => {}
            }
        }

        if item
            .generic_conversions
            .iter()
            .any(|block| block.kind.eq_ignore_ascii_case("GENERIC_WRITE_CONVERSION"))
        {
            return diagnostic_result(
                CodecError::new(
                    CodecErrorKind::UnsupportedDataType,
                    "generic write conversion requires the Ruby compatibility bridge",
                ),
                item.location.clone(),
            );
        }

        if let Err(error) = encode_item(&mut buffer, item, packet.byte_order, &value) {
            return diagnostic_result(error, item.location.clone());
        }
        effective_values.insert(item.name.to_ascii_uppercase(), value);
    }

    CodecOperationResult {
        value: Some(EncodedPacket {
            identity: identity(packet),
            buffer: buffer.into_bytes(),
            effective_values: PacketValueSet {
                packet: identity(packet),
                raw: effective_values,
                converted: HashMap::new(),
                formatted: HashMap::new(),
            },
        }),
        diagnostics: Vec::new(),
    }
}

pub fn encode_command_from_project(
    project: &ProjectModel,
    target: &str,
    packet: &str,
    parameters: &HashMap<String, PacketValue>,
) -> CodecOperationResult<EncodedPacket> {
    let Some(packet) = find_packet(project, target, packet) else {
        let location = SourceLocation {
            path: project.config.system.path.clone(),
            line: 1,
            column: 1,
        };
        return CodecOperationResult {
            value: None,
            diagnostics: vec![Diagnostic {
                severity: DiagnosticSeverity::Error,
                message: format!("unknown packet '{target} {packet}'"),
                location,
            }],
        };
    };
    encode_command(packet, parameters)
}

fn apply_polynomial_read(coefficients: &[f64], value: f64) -> f64 {
    coefficients
        .iter()
        .rev()
        .fold(0.0, |result, coefficient| result * value + coefficient)
}

pub fn evaluate_polynomial_read(coefficients: &[f64], value: f64) -> CodecResult<f64> {
    if coefficients.is_empty() {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "polynomial conversion requires coefficients",
        ));
    }
    if !coefficients
        .iter()
        .all(|coefficient| coefficient.is_finite())
        || !value.is_finite()
    {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "polynomial conversion contains a non-finite value",
        ));
    }
    let result = apply_polynomial_read(coefficients, value);
    if !result.is_finite() {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "polynomial conversion produced a non-finite value",
        ));
    }
    Ok(result)
}

pub fn evaluate_polynomial_write(coefficients: &[f64], value: f64) -> CodecResult<f64> {
    evaluate_polynomial_read(coefficients, value)
}

pub fn evaluate_segmented_conversion(arguments: &[String], value: f64) -> CodecResult<f64> {
    if !value.is_finite() {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "segmented conversion input is non-finite",
        ));
    }
    evaluate_segmented(arguments, value)
}

fn evaluate_segmented(arguments: &[String], value: f64) -> CodecResult<f64> {
    if arguments.len() % 3 != 0 {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "segmented conversion requires lower-bound/coefficient/coefficient triplets",
        ));
    }

    let mut selected: Option<(f64, f64, f64)> = None;
    for segment in arguments.chunks_exact(3) {
        let lower = segment[0].parse::<f64>().map_err(|_| {
            CodecError::new(
                CodecErrorKind::InvalidValue,
                "segmented conversion lower bound is invalid",
            )
        })?;
        let coefficient_0 = segment[1].parse::<f64>().map_err(|_| {
            CodecError::new(
                CodecErrorKind::InvalidValue,
                "segmented conversion coefficient is invalid",
            )
        })?;
        let coefficient_1 = segment[2].parse::<f64>().map_err(|_| {
            CodecError::new(
                CodecErrorKind::InvalidValue,
                "segmented conversion coefficient is invalid",
            )
        })?;
        if !lower.is_finite() || !coefficient_0.is_finite() || !coefficient_1.is_finite() {
            return Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "segmented conversion contains a non-finite value",
            ));
        }
        if value >= lower
            && selected
                .as_ref()
                .map_or(true, |(selected_lower, _, _)| lower > *selected_lower)
        {
            selected = Some((lower, coefficient_0, coefficient_1));
        }
    }

    let (_, coefficient_0, coefficient_1) = selected.ok_or_else(|| {
        CodecError::new(
            CodecErrorKind::InvalidValue,
            "no segmented conversion interval contains the input",
        )
    })?;
    let result = coefficient_0 + coefficient_1 * value;
    if !result.is_finite() {
        return Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "segmented conversion produced a non-finite value",
        ));
    }
    Ok(result)
}

fn numeric_context_value(raw: &HashMap<String, PacketValue>, name: &str) -> CodecResult<f64> {
    match raw.get(&name.to_ascii_uppercase()) {
        Some(PacketValue::Unsigned(value)) => Ok(*value as f64),
        Some(PacketValue::Integer(value)) => Ok(*value as f64),
        Some(PacketValue::Float(value)) => Ok(*value),
        Some(_) => Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "named conversion argument is not numeric",
        )),
        None => Err(CodecError::new(
            CodecErrorKind::InvalidValue,
            "named conversion argument is missing",
        )),
    }
}

fn named_conversion_basename(name: &str) -> &str {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .strip_suffix(".rb")
        .unwrap_or(name)
}

fn apply_named_read(
    name: &str,
    arguments: &[String],
    raw: &HashMap<String, PacketValue>,
) -> CodecResult<Option<PacketValue>> {
    match named_conversion_basename(name) {
        "unix_time_seconds_conversion" => {
            if arguments.len() != 2 {
                return Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "Unix seconds conversion requires seconds and microseconds arguments",
                ));
            }
            let seconds = numeric_context_value(raw, &arguments[0])?;
            let microseconds = numeric_context_value(raw, &arguments[1])?;
            let result = seconds + microseconds / 1_000_000.0;
            if !result.is_finite() {
                return Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "Unix seconds conversion produced a non-finite value",
                ));
            }
            Ok(Some(PacketValue::Float(result)))
        }
        "unix_time_formatted_conversion" => {
            if arguments.len() != 2 {
                return Err(CodecError::new(
                    CodecErrorKind::InvalidValue,
                    "Unix formatted conversion requires seconds and microseconds arguments",
                ));
            }
            let seconds = numeric_context_value(raw, &arguments[0])?;
            let microseconds = numeric_context_value(raw, &arguments[1])?;
            let result = seconds + microseconds / 1_000_000.0;
            Ok(Some(PacketValue::String(
                format_unix_seconds(result).into_bytes(),
            )))
        }
        "PacketTimeSecondsConversion"
        | "PacketTimeFormattedConversion"
        | "ReceivedTimeSecondsConversion"
        | "ReceivedTimeFormattedConversion"
        | "ReceivedCountConversion" => Ok(None),
        "processor_conversion" => Err(CodecError::new(
            CodecErrorKind::UnsupportedDataType,
            "processor conversion requires processor runtime state",
        )),
        _ => Err(CodecError::new(
            CodecErrorKind::UnsupportedDataType,
            "custom named read conversion requires the Ruby compatibility bridge",
        )),
    }
}

fn raw_packet_value(_item: &ItemDefinition, bits: &ItemBits) -> PacketValue {
    match bits {
        ItemBits::Unsigned(value) => PacketValue::Unsigned(*value),
        ItemBits::Signed(value) => PacketValue::Integer(*value),
        ItemBits::Float32(value) => PacketValue::Float(f64::from(*value)),
        ItemBits::Float64(value) => PacketValue::Float(*value),
        ItemBits::Bytes(value) => PacketValue::String(value.clone()),
    }
}

fn convert_telemetry_value(
    item: &ItemDefinition,
    raw: &PacketValue,
    packet_raw: &HashMap<String, PacketValue>,
) -> CodecResult<PacketValue> {
    let mut converted = raw.clone();
    if item
        .generic_conversions
        .iter()
        .any(|block| block.kind.eq_ignore_ascii_case("GENERIC_READ_CONVERSION"))
    {
        return Err(CodecError::new(
            CodecErrorKind::UnsupportedDataType,
            "generic read conversion requires the Ruby compatibility bridge",
        ));
    }
    for conversion in &item.conversions {
        match conversion {
            ConversionDefinition::PolynomialRead { coefficients, .. } => {
                let value = match converted {
                    PacketValue::Unsigned(value) => value as f64,
                    PacketValue::Integer(value) => value as f64,
                    PacketValue::Float(value) => value,
                    _ => {
                        return Err(CodecError::new(
                            CodecErrorKind::InvalidValue,
                            "polynomial conversion requires numeric raw input",
                        ))
                    }
                };
                let result = apply_polynomial_read(coefficients, value);
                if !result.is_finite() {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidValue,
                        "polynomial conversion produced a non-finite value",
                    ));
                }
                converted = PacketValue::Float(result);
            }
            ConversionDefinition::SegmentedRead { arguments, .. } => {
                let value = match converted {
                    PacketValue::Unsigned(value) => value as f64,
                    PacketValue::Integer(value) => value as f64,
                    PacketValue::Float(value) => value,
                    _ => {
                        return Err(CodecError::new(
                            CodecErrorKind::InvalidValue,
                            "segmented conversion requires numeric raw input",
                        ))
                    }
                };
                converted = PacketValue::Float(evaluate_segmented(arguments, value)?);
            }
            ConversionDefinition::NamedRead {
                name, arguments, ..
            } => {
                if let Some(value) = apply_named_read(name, arguments, packet_raw)? {
                    converted = value;
                }
            }
            ConversionDefinition::PolynomialWrite { .. }
            | ConversionDefinition::NamedWrite { .. }
            | ConversionDefinition::SegmentedWrite { .. } => {}
        }
    }

    if item.data_type == DataType::String {
        if let PacketValue::String(bytes) = &converted {
            let trimmed = bytes
                .iter()
                .rposition(|byte| *byte != 0)
                .map_or(Vec::new(), |index| bytes[..=index].to_vec());
            converted = PacketValue::String(trimmed);
        }
    }

    if let PacketValue::Unsigned(value) = converted {
        if let Some(state) = item.states.iter().find(|state| {
            parse_unsigned_text(&state.value).is_some_and(|state_value| state_value == value)
        }) {
            converted = PacketValue::String(state.name.as_bytes().to_vec());
        }
    }
    Ok(converted)
}

fn decode_item(
    buffer: &mut BitBuffer,
    item: &ItemDefinition,
    packet_byte_order: ByteOrder,
) -> CodecResult<PacketValue> {
    if item.bit_offset < 0 {
        return Err(CodecError::new(
            CodecErrorKind::UnsupportedDataType,
            "negative item offsets require packet-layout processing",
        ));
    }
    buffer.set_position(item.bit_offset as usize)?;
    let item_order = item.byte_order.unwrap_or(packet_byte_order);

    if let Some(count) = item.array_length {
        if count < 0 {
            return Err(CodecError::new(
                CodecErrorKind::UnsupportedDataType,
                "negative or dynamic array lengths are unsupported",
            ));
        }
        let mut array = Vec::new();
        for _ in 0..count {
            let bits = match item.data_type {
                DataType::Uint => ItemBits::Unsigned(buffer.read_uint(item.bit_size, item_order)?),
                DataType::Int => ItemBits::Signed(buffer.read_int(item.bit_size, item_order)?),
                DataType::Float if item.bit_size == 32 => {
                    ItemBits::Float32(buffer.read_float32(item_order)?)
                }
                DataType::Float if item.bit_size == 64 => {
                    ItemBits::Float64(buffer.read_float64(item_order)?)
                }
                DataType::Float => {
                    return Err(CodecError::new(
                        CodecErrorKind::InvalidWidth,
                        "floating-point array elements must be 32 or 64 bits",
                    ))
                }
                _ => {
                    return Err(CodecError::new(
                        CodecErrorKind::UnsupportedDataType,
                        "array element type is unsupported",
                    ))
                }
            };
            array.push(raw_packet_value(item, &bits));
        }
        return Ok(PacketValue::Array(array));
    }

    let bits = match item.data_type {
        DataType::Uint => ItemBits::Unsigned(buffer.read_uint(item.bit_size, item_order)?),
        DataType::Int => ItemBits::Signed(buffer.read_int(item.bit_size, item_order)?),
        DataType::Float if item.bit_size == 32 => {
            ItemBits::Float32(buffer.read_float32(item_order)?)
        }
        DataType::Float if item.bit_size == 64 => {
            ItemBits::Float64(buffer.read_float64(item_order)?)
        }
        DataType::Float => {
            return Err(CodecError::new(
                CodecErrorKind::InvalidWidth,
                "floating-point items must be 32 or 64 bits",
            ))
        }
        DataType::String | DataType::Block => ItemBits::Bytes(buffer.read_string(item.bit_size)?),
        DataType::Derived => {
            return Err(CodecError::new(
                CodecErrorKind::UnsupportedDataType,
                "derived items require conversion and runtime processing",
            ))
        }
    };
    Ok(raw_packet_value(item, &bits))
}

fn numeric_value(value: &PacketValue) -> Option<f64> {
    match value {
        PacketValue::Float(value) => Some(*value),
        PacketValue::Integer(value) => Some(*value as f64),
        PacketValue::Unsigned(value) => Some(*value as f64),
        _ => None,
    }
}

fn format_unix_seconds(seconds: f64) -> String {
    let whole = seconds.floor() as i64;
    let microseconds = ((seconds - seconds.floor()) * 1_000_000.0).round() as i64;
    let microseconds = if microseconds == 1_000_000 {
        0
    } else {
        microseconds
    };
    let whole = if microseconds == 0 && seconds.fract() >= 0.9999995 {
        whole + 1
    } else {
        whole
    };
    let days = whole.div_euclid(86400);
    let seconds_of_day = whole.rem_euclid(86400);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    let millis = if seconds - seconds.floor() >= 0.0 {
        ((seconds - seconds.floor()) * 1000.0).round() as i64 % 1000
    } else {
        0
    };
    format!("{year:04}/{month:02}/{day:02} {hour:02}:{minute:02}:{second:02}.{millis:03}",)
}

pub fn decode_telemetry(
    packet: &PacketDefinition,
    buffer: &[u8],
    request: &DecodeTelemetryRequest,
) -> CodecOperationResult<DecodedPacket> {
    if packet.kind != PacketKind::Telemetry {
        return CodecOperationResult {
            value: None,
            diagnostics: vec![Diagnostic {
                severity: DiagnosticSeverity::Error,
                message: "packet is not telemetry".to_string(),
                location: packet.location.clone(),
            }],
        };
    }
    if buffer.len() * 8 < packet.length_bits {
        return CodecOperationResult {
            value: None,
            diagnostics: vec![Diagnostic {
                severity: DiagnosticSeverity::Error,
                message: "telemetry buffer is shorter than packet length".to_string(),
                location: packet.location.clone(),
            }],
        };
    }

    let mut bit_buffer = BitBuffer::from_bytes(buffer);
    let mut raw = HashMap::new();
    let mut converted = HashMap::new();
    let formatted = HashMap::new();

    for item in &packet.items {
        if item.data_type == DataType::Derived {
            continue;
        }
        let raw_value = match decode_item(&mut bit_buffer, item, packet.byte_order) {
            Ok(value) => value,
            Err(error) => return diagnostic_result(error, item.location.clone()),
        };
        let converted_value = match convert_telemetry_value(item, &raw_value, &raw) {
            Ok(value) => value,
            Err(error) => return diagnostic_result(error, item.location.clone()),
        };
        let name = item.name.to_ascii_uppercase();
        raw.insert(name.clone(), raw_value);
        converted.insert(name, converted_value);
    }

    let packet_time = request.packet_time_seconds.or(request.receive_time_seconds);
    let receive_time = request.receive_time_seconds;
    if let Some(value) = packet_time {
        converted.insert("PACKET_TIMESECONDS".to_string(), PacketValue::Float(value));
    }
    if let Some(value) = receive_time {
        converted.insert(
            "RECEIVED_TIMESECONDS".to_string(),
            PacketValue::Float(value),
        );
    }
    if let (Some(seconds), Some(microseconds)) = (
        numeric_value(raw.get("TIMESEC").unwrap_or(&PacketValue::Unsigned(0))),
        numeric_value(raw.get("TIMEUS").unwrap_or(&PacketValue::Unsigned(0))),
    ) {
        let total = seconds + microseconds / 1_000_000.0;
        converted.insert("TIMESECONDS".to_string(), PacketValue::Float(total));
        converted.insert(
            "TIMEFORMATTED".to_string(),
            PacketValue::String(format_unix_seconds(total).into_bytes()),
        );
    }
    if let Some(value) = packet_time {
        converted.insert(
            "PACKET_TIMEFORMATTED".to_string(),
            PacketValue::String(format_unix_seconds(value).into_bytes()),
        );
    }
    if let Some(value) = receive_time {
        converted.insert(
            "RECEIVED_TIMEFORMATTED".to_string(),
            PacketValue::String(format_unix_seconds(value).into_bytes()),
        );
    }
    converted.insert(
        "RECEIVED_COUNT".to_string(),
        PacketValue::Unsigned(request.received_count as u128),
    );

    if let Some(value) = converted.get("TEMP1") {
        let temp = match value {
            PacketValue::Float(value) => *value,
            PacketValue::Unsigned(value) => *value as f64,
            PacketValue::Integer(value) => *value as f64,
            PacketValue::String(_) => 0.0,
            PacketValue::Array(_) => 0.0,
        };
        for name in ["TEMP1HIGH", "TEMP1LOW", "TEMP1MAX", "TEMP1MIN", "TEMP1MEAN"] {
            converted.insert(name.to_string(), PacketValue::Float(temp));
        }
        converted.insert("TEMP1STDDEV".to_string(), PacketValue::Float(0.0));
    }

    CodecOperationResult {
        value: Some(DecodedPacket {
            identity: identity(packet),
            values: PacketValueSet {
                packet: identity(packet),
                raw,
                converted,
                formatted,
            },
            metadata: PacketRuntimeMetadata {
                packet_time_seconds: packet_time,
                receive_time_seconds: receive_time,
                received_count: request.received_count,
                packet_count: request.packet_count,
                stale: false,
            },
        }),
        diagnostics: Vec::new(),
    }
}

pub fn decode_telemetry_from_project(
    project: &ProjectModel,
    target: &str,
    packet: &str,
    buffer: &[u8],
    request: &DecodeTelemetryRequest,
) -> CodecOperationResult<DecodedPacket> {
    let Some(packet) = find_packet(project, target, packet) else {
        let location = SourceLocation {
            path: project.config.system.path.clone(),
            line: 1,
            column: 1,
        };
        return CodecOperationResult {
            value: None,
            diagnostics: vec![Diagnostic {
                severity: DiagnosticSeverity::Error,
                message: format!("unknown packet '{target} {packet}'"),
                location,
            }],
        };
    };
    decode_telemetry(packet, buffer, request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_unsigned_boundary_values() {
        let mut buffer = BitBuffer::new(16).unwrap();
        buffer.write_uint(0xabcd, 16, ByteOrder::BigEndian).unwrap();
        assert_eq!(buffer.bytes(), &[0xab, 0xcd]);
        buffer.set_position(0).unwrap();
        assert_eq!(buffer.read_uint(16, ByteOrder::BigEndian).unwrap(), 0xabcd);
    }

    #[test]
    fn rejects_unsigned_overflow() {
        let mut buffer = BitBuffer::new(8).unwrap();
        assert_eq!(
            buffer
                .write_uint(0x100, 8, ByteOrder::BigEndian)
                .unwrap_err()
                .kind,
            CodecErrorKind::InvalidValue
        );
    }

    #[test]
    fn reads_and_writes_signed_values() {
        let mut buffer = BitBuffer::new(8).unwrap();
        buffer.write_int(-1, 8, ByteOrder::BigEndian).unwrap();
        assert_eq!(buffer.bytes(), &[0xff]);
        buffer.set_position(0).unwrap();
        assert_eq!(buffer.read_int(8, ByteOrder::BigEndian).unwrap(), -1);
    }

    #[test]
    fn handles_little_endian_aligned_integers() {
        let mut buffer = BitBuffer::new(16).unwrap();
        buffer
            .write_uint(0x1234, 16, ByteOrder::LittleEndian)
            .unwrap();
        assert_eq!(buffer.bytes(), &[0x34, 0x12]);
        buffer.set_position(0).unwrap();
        assert_eq!(
            buffer.read_uint(16, ByteOrder::LittleEndian).unwrap(),
            0x1234
        );
    }

    #[test]
    fn handles_item_bit_offsets() {
        let mut buffer = BitBuffer::new(24).unwrap();
        buffer.write_uint(0, 24, ByteOrder::BigEndian).unwrap();
        buffer.set_position(3).unwrap();
        buffer.write_uint(0x5, 3, ByteOrder::BigEndian).unwrap();
        buffer.set_position(3).unwrap();
        assert_eq!(buffer.read_uint(3, ByteOrder::BigEndian).unwrap(), 0x5);
    }

    #[test]
    fn handles_floats_and_rejects_non_finite_values() {
        let mut buffer = BitBuffer::new(64).unwrap();
        buffer.write_float64(12.25, ByteOrder::BigEndian).unwrap();
        buffer.set_position(0).unwrap();
        assert_eq!(buffer.read_float64(ByteOrder::BigEndian).unwrap(), 12.25);
        assert_eq!(
            buffer
                .write_float32(f32::NAN, ByteOrder::BigEndian)
                .unwrap_err()
                .kind,
            CodecErrorKind::InvalidValue
        );
    }

    #[test]
    fn reads_and_writes_fixed_strings() {
        let mut buffer = BitBuffer::new(32).unwrap();
        buffer.write_string(b"NOOP", 32).unwrap();
        buffer.set_position(0).unwrap();
        assert_eq!(buffer.read_string(32).unwrap(), b"NOOP");
    }

    #[test]
    fn rejects_out_of_bounds_and_misaligned_string_widths() {
        let mut buffer = BitBuffer::new(8).unwrap();
        assert_eq!(
            buffer.read_uint(16, ByteOrder::BigEndian).unwrap_err().kind,
            CodecErrorKind::OutOfBounds
        );
        assert_eq!(
            buffer.read_string(7).unwrap_err().kind,
            CodecErrorKind::InvalidWidth
        );
    }

    #[test]
    fn reports_exact_partial_byte_buffer_length() {
        let mut buffer = BitBuffer::new(15).unwrap();
        assert_eq!(buffer.len_bits(), 15);
        assert_eq!(buffer.remaining_bits(), 15);
        buffer.write_uint(0x7fff, 15, ByteOrder::BigEndian).unwrap();
        assert_eq!(buffer.remaining_bits(), 0);
        assert_eq!(buffer.bytes().len(), 2);
    }

    #[test]
    fn reads_and_writes_fixed_arrays() {
        let mut buffer = BitBuffer::new(24).unwrap();
        let values = vec![
            ItemBits::Unsigned(1),
            ItemBits::Unsigned(2),
            ItemBits::Unsigned(3),
        ];
        buffer
            .write_fixed_array(&values, 8, DataType::Uint, ByteOrder::BigEndian)
            .unwrap();
        assert_eq!(buffer.bytes(), &[1, 2, 3]);
        buffer.set_position(0).unwrap();
        assert_eq!(
            buffer
                .read_fixed_array(3, 8, DataType::Uint, ByteOrder::BigEndian)
                .unwrap(),
            values
        );
    }

    fn packet_value_from_json(value: &serde_json::Value) -> PacketValue {
        match value {
            serde_json::Value::Number(number) if number.is_f64() => {
                PacketValue::Float(number.as_f64().unwrap())
            }
            serde_json::Value::Number(number) => PacketValue::Integer(
                number
                    .as_i64()
                    .or_else(|| number.as_u64().map(|value| value as i64))
                    .unwrap_or_default() as i128,
            ),
            serde_json::Value::String(value) => PacketValue::String(value.as_bytes().to_vec()),
            _ => PacketValue::String(Vec::new()),
        }
    }

    #[test]
    fn matches_command_byte_golden_cases() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2");
        let loaded = cosmos_model::load_project_model(fixtures.join("demo"));
        let project = loaded.project.expect("demo project should load");
        let golden_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/golden/command_bytes.jsonl");
        let source = std::fs::read_to_string(golden_path).unwrap();

        for line in source.lines().filter(|line| !line.trim().is_empty()) {
            let record: serde_json::Value = serde_json::from_str(line).unwrap();
            let params = record["params"].as_object().unwrap();
            let mut parameters = HashMap::new();
            for (name, value) in params {
                parameters.insert(name.clone(), packet_value_from_json(value));
            }
            let result = encode_command_from_project(
                &project,
                record["target"].as_str().unwrap(),
                record["packet"].as_str().unwrap(),
                &parameters,
            );
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            let encoded = result.value.expect("encoded command");
            assert_eq!(
                encoded
                    .buffer
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>(),
                record["buffer_hex"].as_str().unwrap(),
                "{}",
                record["case"].as_str().unwrap()
            );
        }
    }

    #[test]
    fn decodes_health_status_golden_buffer() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2");
        let loaded = cosmos_model::load_project_model(fixtures.join("demo"));
        let project = loaded.project.expect("demo project should load");
        let packet = project
            .packets
            .iter()
            .find(|packet| packet.target == "INST" && packet.name == "HEALTH_STATUS")
            .expect("HEALTH_STATUS packet");
        let golden_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/golden/decoded_telemetry.jsonl");
        let line = std::fs::read_to_string(golden_path)
            .unwrap()
            .lines()
            .find(|line| line.contains("\"case\":\"INST_HEALTH_STATUS\""))
            .unwrap()
            .to_string();
        let record: serde_json::Value = serde_json::from_str(&line).unwrap();
        let buffer = hex_decode(record["buffer_hex"].as_str().unwrap());
        let result = decode_telemetry(
            packet,
            &buffer,
            &DecodeTelemetryRequest {
                packet_time_seconds: Some(1704067200.123456),
                receive_time_seconds: Some(1704067200.123456),
                received_count: 0,
                packet_count: 0,
            },
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let decoded = result.value.expect("decoded telemetry");
        assert_eq!(
            decoded.values.converted.get("CCSDSVER"),
            Some(&PacketValue::Unsigned(0))
        );
        assert_eq!(
            decoded.values.converted.get("COLLECTS"),
            Some(&PacketValue::Unsigned(7))
        );
        assert_eq!(
            decoded.values.converted.get("COLLECT_TYPE"),
            Some(&PacketValue::String(b"NORMAL".to_vec()))
        );
        assert_eq!(
            decoded.values.converted.get("TEMP1STDDEV"),
            Some(&PacketValue::Float(0.0))
        );
    }

    #[test]
    fn evaluates_supported_polynomial_conversions() {
        assert_eq!(
            evaluate_polynomial_read(&[-100.0, 0.00305], 49152.0).unwrap(),
            49.9136
        );
        assert_eq!(evaluate_polynomial_write(&[0.0, 2.0], 5.0).unwrap(), 10.0);
    }

    #[test]
    fn evaluates_segmented_conversion_segments() {
        let arguments = vec![
            "0".to_string(),
            "1".to_string(),
            "2".to_string(),
            "100".to_string(),
            "3".to_string(),
            "4".to_string(),
        ];
        assert_eq!(
            evaluate_segmented_conversion(&arguments, 50.0).unwrap(),
            101.0
        );
        assert_eq!(
            evaluate_segmented_conversion(&arguments, 100.0).unwrap(),
            403.0
        );
    }

    #[test]
    fn rejects_non_finite_and_malformed_segmented_conversions() {
        assert_eq!(
            evaluate_polynomial_read(&[f64::INFINITY], 1.0)
                .unwrap_err()
                .kind,
            CodecErrorKind::InvalidValue
        );
        assert_eq!(
            evaluate_segmented_conversion(&["0".to_string(), "1".to_string()], 1.0)
                .unwrap_err()
                .kind,
            CodecErrorKind::InvalidValue
        );
    }

    #[test]
    fn evaluates_named_unix_time_conversions() {
        let raw = HashMap::from([
            ("TIMESEC".to_string(), PacketValue::Unsigned(1704067200)),
            ("TIMEUS".to_string(), PacketValue::Unsigned(123456)),
        ]);
        let seconds = apply_named_read(
            "unix_time_seconds_conversion.rb",
            &["TIMESEC".to_string(), "TIMEUS".to_string()],
            &raw,
        )
        .unwrap()
        .unwrap();
        assert!(matches!(seconds, PacketValue::Float(value)
            if (value - 1704067200.123456).abs() < 1e-6));

        let formatted = apply_named_read(
            "unix_time_formatted_conversion.rb",
            &["TIMESEC".to_string(), "TIMEUS".to_string()],
            &raw,
        )
        .unwrap()
        .unwrap();
        assert!(matches!(formatted, PacketValue::String(ref value)
            if String::from_utf8_lossy(value).starts_with("2024/01/01")));
    }

    #[test]
    fn rejects_truncated_and_unknown_telemetry_packets() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2");
        let loaded = cosmos_model::load_project_model(fixtures.join("demo"));
        let project = loaded.project.expect("demo project should load");
        let packet = project
            .packets
            .iter()
            .find(|packet| packet.target == "INST" && packet.name == "HEALTH_STATUS")
            .expect("health packet");
        let truncated = decode_telemetry(packet, &[0u8; 16], &DecodeTelemetryRequest::default());
        assert!(truncated.value.is_none());
        assert_eq!(
            truncated.diagnostics[0].severity,
            cosmos_config::DiagnosticSeverity::Error
        );
        let unknown = encode_command_from_project(&project, "INST", "UNKNOWN", &HashMap::new());
        assert!(unknown.value.is_none());
        assert!(unknown.diagnostics[0].message.contains("unknown packet"));
    }

    #[test]
    fn reproduces_limits_transition_golden_states() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2");
        let loaded = cosmos_model::load_project_model(fixtures.join("demo"));
        let project = loaded.project.expect("demo project should load");
        let packet = project
            .packets
            .iter()
            .find(|packet| packet.target == "INST" && packet.name == "HEALTH_STATUS")
            .expect("health packet");
        let item = packet
            .items
            .iter()
            .find(|item| item.name == "TEMP1")
            .expect("TEMP1");
        let cases = [
            (0.0, LimitsState::Blue),
            (-75.0, LimitsState::YellowLow),
            (-80.0, LimitsState::RedLow),
            (65.0, LimitsState::YellowHigh),
            (85.0, LimitsState::RedHigh),
        ];
        for (value, expected) in cases {
            let mut state = ItemRuntimeState::default();
            let actual = evaluate_limits(item, value, None, &mut state).unwrap();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn updates_statistics_and_watermark_processors() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2");
        let loaded = cosmos_model::load_project_model(fixtures.join("demo"));
        let project = loaded.project.expect("demo project should load");
        let packet = project
            .packets
            .iter()
            .find(|packet| packet.target == "INST" && packet.name == "HEALTH_STATUS")
            .expect("health packet");
        let raw = HashMap::from([("TEMP1".to_string(), PacketValue::Unsigned(49152))]);
        let mut runtime = PacketRuntimeState::default();
        update_packet_runtime(
            packet,
            &mut runtime,
            Some(1704067200.123456),
            Some(1704067200.123456),
        );
        update_processor(packet, "TEMP1STAT", &raw, &mut runtime).unwrap();
        update_processor(packet, "TEMP1WATER", &raw, &mut runtime).unwrap();
        assert_eq!(
            processor_value(&runtime, "TEMP1STAT", "MAX").unwrap(),
            49152.0
        );
        assert_eq!(
            processor_value(&runtime, "TEMP1WATER", "LOW_WATER").unwrap(),
            49152.0
        );
        assert_eq!(runtime.received_count, 1);
        assert_eq!(runtime.packet_count, 1);
    }

    #[test]
    fn resolves_command_states_defaults_and_constraints() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2");
        let loaded = cosmos_model::load_project_model(fixtures.join("demo"));
        let project = loaded.project.expect("demo project should load");
        let packet = project
            .packets
            .iter()
            .find(|packet| packet.target == "INST" && packet.name == "COLLECT")
            .expect("COLLECT packet");
        let type_item = packet
            .items
            .iter()
            .find(|item| item.name == "TYPE")
            .unwrap();

        assert_eq!(
            resolve_command_parameter(type_item, Some(&PacketValue::String(b"NORMAL".to_vec())))
                .unwrap(),
            PacketValue::Unsigned(0)
        );
        assert_eq!(
            resolve_command_parameter(type_item, Some(&PacketValue::String(b"SPECIAL".to_vec())))
                .unwrap(),
            PacketValue::Unsigned(1)
        );
        assert_eq!(
            resolve_command_parameter(type_item, None).unwrap(),
            PacketValue::Unsigned(0)
        );
        assert!(resolve_command_parameter(
            type_item,
            Some(&PacketValue::String(b"UNKNOWN".to_vec()))
        )
        .is_err());

        let duration = packet
            .items
            .iter()
            .find(|item| item.name == "DURATION")
            .unwrap();
        assert!(resolve_command_parameter(duration, Some(&PacketValue::Float(11.0))).is_err());
        assert_eq!(
            resolve_command_parameter(duration, None).unwrap(),
            PacketValue::Float(1.0)
        );
    }

    #[test]
    fn applies_signed_and_unsigned_overflow_modes() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2");
        let loaded = cosmos_model::load_project_model(fixtures.join("demo"));
        let project = loaded.project.expect("demo project should load");
        let packet = project
            .packets
            .iter()
            .find(|packet| packet.target == "INST" && packet.name == "COLLECT")
            .expect("COLLECT packet");
        let opcode = packet
            .items
            .iter()
            .find(|item| item.name == "OPCODE")
            .unwrap();

        let mut truncate = opcode.clone();
        truncate.overflow = Some("TRUNCATE".to_string());
        assert_eq!(
            apply_integer_overflow(&truncate, PacketValue::Unsigned(0x123)).unwrap(),
            PacketValue::Unsigned(0x23)
        );

        let mut saturate = opcode.clone();
        saturate.overflow = Some("SATURATE".to_string());
        assert_eq!(
            apply_integer_overflow(&saturate, PacketValue::Unsigned(0x123)).unwrap(),
            PacketValue::Unsigned(0xff)
        );

        let mut signed = opcode.clone();
        signed.data_type = DataType::Int;
        signed.overflow = Some("SATURATE".to_string());
        assert_eq!(
            apply_integer_overflow(&signed, PacketValue::Integer(200)).unwrap(),
            PacketValue::Integer(127)
        );

        signed.overflow = Some("TRUNCATE".to_string());
        assert_eq!(
            apply_integer_overflow(&signed, PacketValue::Integer(-129)).unwrap(),
            PacketValue::Integer(127)
        );
    }

    #[test]
    fn resolves_demo_limits_groups_and_stale_state() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2");
        let loaded = cosmos_model::load_project_model(fixtures.join("demo"));
        let project = loaded.project.expect("demo project should load");
        assert!(limits_group_contains(
            &project,
            "INST2_TEMP2",
            "INST2",
            "HEALTH_STATUS",
            "TEMP2"
        ));
        let mut runtime = PacketRuntimeState::default();
        runtime
            .items
            .insert("TEMP1".to_string(), ItemRuntimeState::default());
        mark_packet_stale(&mut runtime);
        assert!(runtime.stale);
        assert_eq!(runtime.items["TEMP1"].limits_state, LimitsState::Stale);
    }

    fn hex_decode(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
            .collect()
    }
}
