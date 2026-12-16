//! GGUF binary header parser and prompt format detection (plan §9.4).

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::error::ModelError;

const GGUF_MAGIC: [u8; 4] = *b"GGUF";
const MAX_STRING_BYTES: usize = 16 * 1024 * 1024;
const MAX_ARRAY_DEPTH: usize = 8;

/// Metadata extracted from a GGUF file header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GgufInfo {
    /// GGUF format version (`2` or `3`).
    pub version: u32,
    /// Number of tensors declared in the header.
    pub tensor_count: u64,
    /// Number of metadata key-value pairs declared in the header.
    pub metadata_kv_count: u64,
    /// Value of `general.architecture`, if present.
    pub architecture: Option<String>,
    /// Value of `general.name`, if present.
    pub name: Option<String>,
    /// Value of `tokenizer.chat_template`, if present.
    pub chat_template: Option<String>,
    /// Value of `<arch>.context_length`, if present.
    pub context_length: Option<u32>,
    /// Detected prompt format key (matching `catalog/models.json` `prompt_formats`).
    pub prompt_format: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum GgufValueType {
    Uint8 = 0,
    Int8 = 1,
    Uint16 = 2,
    Int16 = 3,
    Uint32 = 4,
    Int32 = 5,
    Float32 = 6,
    Bool = 7,
    String = 8,
    Array = 9,
    Uint64 = 10,
    Int64 = 11,
    Float64 = 12,
}

impl GgufValueType {
    fn from_u32(raw: u32) -> Result<Self, ModelError> {
        match raw {
            0 => Ok(Self::Uint8),
            1 => Ok(Self::Int8),
            2 => Ok(Self::Uint16),
            3 => Ok(Self::Int16),
            4 => Ok(Self::Uint32),
            5 => Ok(Self::Int32),
            6 => Ok(Self::Float32),
            7 => Ok(Self::Bool),
            8 => Ok(Self::String),
            9 => Ok(Self::Array),
            10 => Ok(Self::Uint64),
            11 => Ok(Self::Int64),
            12 => Ok(Self::Float64),
            _ => Err(ModelError::InvalidGguf(format!(
                "unknown GGUF metadata value type {raw}"
            ))),
        }
    }

    fn fixed_byte_size(self) -> Option<u64> {
        match self {
            Self::Uint8 | Self::Int8 | Self::Bool => Some(1),
            Self::Uint16 | Self::Int16 => Some(2),
            Self::Uint32 | Self::Int32 | Self::Float32 => Some(4),
            Self::Uint64 | Self::Int64 | Self::Float64 => Some(8),
            Self::String | Self::Array => None,
        }
    }
}

/// Reads the GGUF header and key metadata from `path`, detecting its prompt format.
pub fn read_gguf_metadata(path: &Path) -> Result<GgufInfo, ModelError> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);

    let mut magic = [0u8; 4];
    read_exact_gguf(&mut reader, &mut magic, "magic")?;
    if magic != GGUF_MAGIC {
        return Err(ModelError::InvalidGguf(
            "missing GGUF magic header".to_string(),
        ));
    }

    let version = read_u32(&mut reader, "version")?;
    if version != 2 && version != 3 {
        return Err(ModelError::InvalidGguf(format!(
            "unsupported GGUF version {version} (expected 2 or 3)"
        )));
    }

    let tensor_count = read_u64(&mut reader, "tensor_count")?;
    let metadata_kv_count = read_u64(&mut reader, "metadata_kv_count")?;

    let mut architecture: Option<String> = None;
    let mut name: Option<String> = None;
    let mut chat_template: Option<String> = None;
    let mut context_lengths: Vec<(String, u32)> = Vec::new();

    for _ in 0..metadata_kv_count {
        let key = read_gguf_string(&mut reader)?;
        let raw_type = read_u32(&mut reader, "metadata value type")?;
        let value_type = GgufValueType::from_u32(raw_type)?;

        match key.as_str() {
            "general.architecture" => {
                if value_type != GgufValueType::String {
                    return Err(ModelError::InvalidGguf(
                        "general.architecture must be a string".to_string(),
                    ));
                }
                architecture = Some(read_gguf_string(&mut reader)?);
            }
            "general.name" => {
                if value_type != GgufValueType::String {
                    return Err(ModelError::InvalidGguf(
                        "general.name must be a string".to_string(),
                    ));
                }
                name = Some(read_gguf_string(&mut reader)?);
            }
            "tokenizer.chat_template" => {
                if value_type != GgufValueType::String {
                    return Err(ModelError::InvalidGguf(
                        "tokenizer.chat_template must be a string".to_string(),
                    ));
                }
                chat_template = Some(read_gguf_string(&mut reader)?);
            }
            _ if key.ends_with(".context_length") => {
                let ctx = read_context_length(&mut reader, value_type)?;
                context_lengths.push((key, ctx));
            }
            _ => {
                skip_value(&mut reader, value_type, 0)?;
            }
        }
    }

    let context_length = architecture.as_deref().and_then(|arch| {
        let expected_key = format!("{arch}.context_length");
        context_lengths
            .iter()
            .find(|(k, _)| k == &expected_key)
            .map(|(_, v)| *v)
    });

    let prompt_format =
        detect_prompt_format(architecture.as_deref(), chat_template.as_deref())?.to_string();

    Ok(GgufInfo {
        version,
        tensor_count,
        metadata_kv_count,
        architecture,
        name,
        chat_template,
        context_length,
        prompt_format,
    })
}

/// Detects the Handcraft prompt format ID from GGUF architecture and chat template (plan §9.4).
pub fn detect_prompt_format(
    architecture: Option<&str>,
    chat_template: Option<&str>,
) -> Result<&'static str, ModelError> {
    let arch_lower = architecture.map(|s| s.to_ascii_lowercase());
    let template = chat_template.unwrap_or("");

    if arch_lower.as_deref() == Some("lfm2") {
        return Ok("lfm2_chatml");
    }

    if template.contains("<|turn>") {
        return Ok("gemma4_turns");
    }

    if template.contains("<|startoftext|>") && template.contains("<think></think>") {
        return Ok("lfm3_chatml");
    }

    if arch_lower
        .as_deref()
        .is_some_and(|arch| arch.contains("granite"))
    {
        return Ok("granite42_chatml");
    }

    if template.contains("<think>") {
        let is_qwen = arch_lower
            .as_deref()
            .is_some_and(|arch| arch.contains("qwen"));
        if is_qwen && template.contains("<|im_start|>") {
            return Ok("qwen35_chatml");
        }
        return Ok("granite42_chatml");
    }

    if template.contains("<|im_start|>") {
        return Ok("chatml_plain");
    }

    Err(ModelError::UnsupportedFormat(
        "could not detect a supported chat template in GGUF metadata".to_string(),
    ))
}

fn read_exact_gguf<R: Read>(
    reader: &mut R,
    buf: &mut [u8],
    context: &str,
) -> Result<(), ModelError> {
    reader
        .read_exact(buf)
        .map_err(|e| ModelError::InvalidGguf(format!("failed reading {context}: {e}")))
}

fn read_u32<R: Read>(reader: &mut R, context: &str) -> Result<u32, ModelError> {
    let mut buf = [0u8; 4];
    read_exact_gguf(reader, &mut buf, context)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_i32<R: Read>(reader: &mut R, context: &str) -> Result<i32, ModelError> {
    let mut buf = [0u8; 4];
    read_exact_gguf(reader, &mut buf, context)?;
    Ok(i32::from_le_bytes(buf))
}

fn read_u64<R: Read>(reader: &mut R, context: &str) -> Result<u64, ModelError> {
    let mut buf = [0u8; 8];
    read_exact_gguf(reader, &mut buf, context)?;
    Ok(u64::from_le_bytes(buf))
}

fn read_i64<R: Read>(reader: &mut R, context: &str) -> Result<i64, ModelError> {
    let mut buf = [0u8; 8];
    read_exact_gguf(reader, &mut buf, context)?;
    Ok(i64::from_le_bytes(buf))
}

fn read_gguf_string<R: Read>(reader: &mut R) -> Result<String, ModelError> {
    let len = read_u64(reader, "string length")?;
    let len_usize = usize::try_from(len)
        .map_err(|_| ModelError::InvalidGguf("GGUF string length overflows usize".to_string()))?;
    if len_usize > MAX_STRING_BYTES {
        return Err(ModelError::InvalidGguf(format!(
            "GGUF string length {len_usize} exceeds maximum {MAX_STRING_BYTES}"
        )));
    }
    let mut buf = vec![0u8; len_usize];
    read_exact_gguf(reader, &mut buf, "string bytes")?;
    String::from_utf8(buf)
        .map_err(|e| ModelError::InvalidGguf(format!("invalid UTF-8 in GGUF string: {e}")))
}

fn read_context_length<R: Read>(
    reader: &mut R,
    value_type: GgufValueType,
) -> Result<u32, ModelError> {
    match value_type {
        GgufValueType::Uint32 => read_u32(reader, "context_length"),
        GgufValueType::Int32 => {
            let v = read_i32(reader, "context_length")?;
            u32::try_from(v)
                .map_err(|_| ModelError::InvalidGguf(format!("negative context_length {v}")))
        }
        GgufValueType::Uint64 => {
            let v = read_u64(reader, "context_length")?;
            u32::try_from(v).map_err(|_| {
                ModelError::InvalidGguf(format!("context_length {v} exceeds u32::MAX"))
            })
        }
        GgufValueType::Int64 => {
            let v = read_i64(reader, "context_length")?;
            u32::try_from(v).map_err(|_| {
                ModelError::InvalidGguf(format!("context_length {v} out of u32 range"))
            })
        }
        _ => Err(ModelError::InvalidGguf(format!(
            "unexpected value type {:?} for context_length",
            value_type
        ))),
    }
}

fn skip_bytes<R: Read + Seek>(reader: &mut R, count: u64) -> Result<(), ModelError> {
    let offset = i64::try_from(count)
        .map_err(|_| ModelError::InvalidGguf("skip offset overflows i64".to_string()))?;
    reader
        .seek(SeekFrom::Current(offset))
        .map_err(|e| ModelError::InvalidGguf(format!("failed seeking past GGUF value: {e}")))?;
    Ok(())
}

fn skip_value<R: Read + Seek>(
    reader: &mut R,
    value_type: GgufValueType,
    depth: usize,
) -> Result<(), ModelError> {
    if depth > MAX_ARRAY_DEPTH {
        return Err(ModelError::InvalidGguf(
            "GGUF array nesting exceeds maximum depth".to_string(),
        ));
    }

    if let Some(size) = value_type.fixed_byte_size() {
        return skip_bytes(reader, size);
    }

    match value_type {
        GgufValueType::String => {
            let len = read_u64(reader, "string length")?;
            skip_bytes(reader, len)
        }
        GgufValueType::Array => {
            let elem_raw = read_u32(reader, "array element type")?;
            let elem_type = GgufValueType::from_u32(elem_raw)?;
            let count = read_u64(reader, "array length")?;
            if let Some(elem_size) = elem_type.fixed_byte_size() {
                let total = count.checked_mul(elem_size).ok_or_else(|| {
                    ModelError::InvalidGguf("GGUF array byte size overflows u64".to_string())
                })?;
                return skip_bytes(reader, total);
            }
            for _ in 0..count {
                skip_value(reader, elem_type, depth + 1)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
