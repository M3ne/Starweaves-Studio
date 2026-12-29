//! Packet identification, extraction, encoding, and validation.

use cosmos_config::{Diagnostic, DiagnosticSeverity, SourceLocation};
use cosmos_model::{ByteOrder, DataType, ItemDefinition};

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
        if bytes.len() != byte_length {
            return Err(CodecError::new(
                CodecErrorKind::InvalidValue,
                "string/block value length does not match item width",
            ));
        }
        self.write_bytes(bytes)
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
}
