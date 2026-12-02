//! Bounded, single-member gzip streams around the existing portable TAR
//! implementation. DEFLATE itself is provided by miniz_oxide.
use super::*;
use miniz_oxide::{
    DataFormat, MZError, MZFlush, MZStatus,
    deflate::{core::CompressorOxide, stream::deflate},
    inflate::stream::{InflateState, inflate},
};
use std::io::{BufRead, BufReader, Seek};

const CHUNK: usize = 65536;
const MAX_HEADER: usize = 1024 * 1024;

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb88320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC_TABLE: [u32; 256] = crc_table();

pub(super) fn update_crc(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc = (crc >> 8) ^ CRC_TABLE[((crc ^ u32::from(byte)) & 255) as usize];
    }
    crc
}

fn checkpoint(permissions: &OsPermissions) -> Result<()> {
    if permissions.is_cancelled() {
        bail!("gzip operation cancelled");
    }
    Ok(())
}

pub(super) fn compress(
    input: &mut fs::File,
    output: &mut fs::File,
    permissions: &OsPermissions,
) -> Result<()> {
    // RFC 1952, no optional fields, no original filename, no timestamp.
    output.write_all(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255])?;
    let mut compressor = Box::<CompressorOxide>::default();
    compressor.set_format_and_level(DataFormat::Raw, 6);
    let mut input_buffer = vec![0u8; CHUNK];
    let mut output_buffer = vec![0u8; CHUNK];
    let mut crc = !0u32;
    let mut total = 0u64;
    let expected = input.metadata()?.len();
    loop {
        checkpoint(permissions)?;
        let n = input.read(&mut input_buffer)?;
        total = total.checked_add(n as u64).context("gzip size overflow")?;
        crc = update_crc(crc, &input_buffer[..n]);
        let finishing = n == 0;
        let flush = if finishing {
            MZFlush::Finish
        } else {
            MZFlush::None
        };
        let mut remaining = &input_buffer[..n];
        loop {
            checkpoint(permissions)?;
            let step = deflate(&mut compressor, remaining, &mut output_buffer, flush);
            let status = step.status.map_err(|e| anyhow!("DEFLATE failed: {e:?}"))?;
            output.write_all(&output_buffer[..step.bytes_written])?;
            remaining = &remaining[step.bytes_consumed..];
            if status == MZStatus::StreamEnd {
                if !finishing || !remaining.is_empty() || total != expected {
                    bail!("gzip input changed or compressor ended early");
                }
                output.write_all(&(!crc).to_le_bytes())?;
                output.write_all(&(total as u32).to_le_bytes())?;
                return Ok(());
            }
            if !finishing && remaining.is_empty() {
                break;
            }
            if step.bytes_consumed == 0 && step.bytes_written == 0 {
                bail!("DEFLATE made no progress");
            }
        }
        permissions.report_progress(
            json!({"phase":"compressing","completed":total,"total":expected,"unit":"bytes"}),
        );
    }
}

// Read and validate optional header fields without allocating an unbounded
// filename/comment. Gzip member names are metadata only, never output paths.
fn read_header(input: &mut impl Read, permissions: &OsPermissions) -> Result<()> {
    let mut header = [0u8; 10];
    input
        .read_exact(&mut header)
        .context("truncated gzip header")?;
    if header[..3] != [0x1f, 0x8b, 8] || header[3] & 0xe0 != 0 {
        bail!("unsupported gzip header");
    }
    let flags = header[3];
    let mut crc = update_crc(!0, &header);
    let mut size = header.len();
    if flags & 4 != 0 {
        let mut len = [0u8; 2];
        input.read_exact(&mut len)?;
        crc = update_crc(crc, &len);
        let mut extra = vec![0u8; u16::from_le_bytes(len) as usize];
        input.read_exact(&mut extra)?;
        crc = update_crc(crc, &extra);
        size += 2 + extra.len();
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            loop {
                if size >= MAX_HEADER {
                    bail!("gzip header exceeds size limit");
                }
                if size % CHUNK == 0 {
                    checkpoint(permissions)?;
                }
                let mut byte = [0];
                input.read_exact(&mut byte)?;
                size += 1;
                crc = update_crc(crc, &byte);
                if byte[0] == 0 {
                    break;
                }
            }
        }
    }
    if flags & 2 != 0 {
        let mut expected = [0u8; 2];
        input.read_exact(&mut expected)?;
        if u16::from_le_bytes(expected) != (!crc) as u16 {
            bail!("gzip header checksum mismatch");
        }
    }
    Ok(())
}

pub(super) fn decompress(
    input: &mut fs::File,
    output: &mut fs::File,
    limit: u64,
    permissions: &OsPermissions,
) -> Result<()> {
    let size = input.metadata()?.len();
    let mut reader = BufReader::with_capacity(CHUNK, input);
    read_header(&mut reader, permissions)?;
    // The final eight bytes are reserved for the gzip CRC32 and ISIZE.
    // Limiting DEFLATE's input to the payload also prevents footer lookahead.
    let compressed = size
        .checked_sub(reader.stream_position()?)
        .and_then(|remaining| remaining.checked_sub(8))
        .context("truncated gzip stream")?;
    let mut remaining = (&mut reader).take(compressed);
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let mut buffer = vec![0u8; CHUNK];
    let mut crc = !0u32;
    let mut total = 0u64;
    loop {
        checkpoint(permissions)?;
        let bytes = remaining.fill_buf()?;
        let at_end = bytes.is_empty();
        let step = inflate(
            &mut state,
            bytes,
            &mut buffer,
            if at_end {
                MZFlush::Finish
            } else {
                MZFlush::None
            },
        );
        remaining.consume(step.bytes_consumed);
        let written = &buffer[..step.bytes_written];
        total = total
            .checked_add(written.len() as u64)
            .context("gzip size overflow")?;
        if total > limit {
            bail!("decompressed archive exceeds size limit");
        }
        crc = update_crc(crc, written);
        output.write_all(written)?;
        permissions.report_progress(json!({"phase":"decompressing","completed":compressed-remaining.limit(),"total":compressed,"unit":"bytes","output_bytes":total}));
        match step.status {
            Ok(MZStatus::StreamEnd) => break,
            Ok(MZStatus::Ok) | Err(MZError::Buf)
                if step.bytes_written > 0 || step.bytes_consumed > 0 => {}
            _ => bail!(
                "invalid or truncated gzip DEFLATE stream: {:?}",
                step.status
            ),
        }
    }
    if remaining.limit() != 0 {
        bail!("multiple gzip members or trailing compressed data are unsupported");
    }
    let mut trailer = [0u8; 8];
    reader.read_exact(&mut trailer)?;
    if u32::from_le_bytes(trailer[..4].try_into().unwrap()) != !crc
        || u32::from_le_bytes(trailer[4..].try_into().unwrap()) != total as u32
    {
        bail!("gzip data checksum or length mismatch");
    }
    let mut extra = [0u8; 1];
    if reader.read(&mut extra)? != 0 {
        bail!("unexpected data after gzip member");
    }
    output.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_known_value() {
        assert_eq!(!update_crc(!0, b"123456789"), 0xcbf43926);
    }
}
