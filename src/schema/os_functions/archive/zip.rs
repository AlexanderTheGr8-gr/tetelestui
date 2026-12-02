//! Single-volume ZIP32 archives, using STORE and raw DEFLATE. No ZIP64,
//! encryption, links or special files. Keep the same limits and extraction
//! policy as the portable TAR backend.
use super::*;
use miniz_oxide::{
    DataFormat, MZError, MZFlush, MZStatus,
    deflate::{core::CompressorOxide, stream::deflate},
    inflate::stream::{InflateState, inflate},
};
use std::io::{BufRead, BufReader};

const LOCAL: u32 = 0x04034b50;
const CENTRAL: u32 = 0x02014b50;
const END: u32 = 0x06054b50;
const DESCRIPTOR: u32 = 0x08074b50;
const UTF8: u16 = 0x0800;
const DATA_DESCRIPTOR: u16 = 0x0008;
const MAX_COUNT: usize = u16::MAX as usize - 1;
const CHUNK: usize = 65536;

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn put16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn zip32(value: u64) -> Result<u32> {
    u32::try_from(value)
        .ok()
        .filter(|value| *value != u32::MAX)
        .context("ZIP64 is not supported (ZIP32 size or offset limit exceeded)")
}

struct ZipEntry {
    member: Entry,
    method: u16,
    crc: u32,
    compressed: u32,
    local: u32,
}

fn flags_valid(flags: u16, method: u16) -> bool {
    let allowed = UTF8 | DATA_DESCRIPTOR | if method == 8 { 0x0006 } else { 0 };
    flags & !allowed == 0
}

fn validate_extra(extra: &[u8]) -> Result<()> {
    let mut remaining = extra;
    while !remaining.is_empty() {
        if remaining.len() < 4 {
            bail!("truncated ZIP extra field");
        }
        let kind = u16_at(remaining, 0);
        let length = usize::from(u16_at(remaining, 2));
        if kind == 1 {
            bail!("ZIP64 is not supported");
        }
        remaining = remaining
            .get(4 + length..)
            .context("truncated ZIP extra field")?;
    }
    Ok(())
}

fn read_extra(file: &mut fs::File, length: u16) -> Result<()> {
    let mut extra = vec![0; usize::from(length)];
    file.read_exact(&mut extra)?;
    validate_extra(&extra)
}

fn directory_kind(name: &str, host: u8, attrs: u32) -> Result<bool> {
    let directory = name.ends_with('/');
    if attrs & 0x400 != 0 {
        bail!("ZIP reparse-point members are unsupported");
    }
    if matches!(host, 3 | 19) {
        // Unix and OS X store the POSIX mode in the high sixteen bits.
        match (attrs >> 16) & 0o170000 {
            0 => {}
            0o040000 if directory => {}
            0o100000 if !directory => {}
            _ => bail!("ZIP links, special files and inconsistent directory types are unsupported"),
        }
    }
    if attrs & 0x10 != 0 && !directory {
        bail!("ZIP directory must have a trailing slash");
    }
    Ok(directory)
}

fn read_local(file: &mut fs::File, entry: &mut ZipEntry, flags: u16, central: u64) -> Result<u64> {
    let local = u64::from(entry.local);
    if local + 30 > central {
        bail!("ZIP local header overlaps the central directory");
    }
    file.seek(SeekFrom::Start(local))?;
    let mut header = [0; 30];
    file.read_exact(&mut header)?;
    if u32_at(&header, 0) != LOCAL
        || u16_at(&header, 6) != flags
        || u16_at(&header, 8) != entry.method
    {
        bail!("ZIP local and central headers disagree");
    }
    if u16_at(&header, 4) > 20 {
        bail!("unsupported ZIP version needed to extract");
    }
    let sizes = [
        u32_at(&header, 14),
        u32_at(&header, 18),
        u32_at(&header, 22),
    ];
    let expected = [entry.crc, entry.compressed, zip32(entry.member.size)?];
    let descriptor = flags & DATA_DESCRIPTOR != 0;
    if sizes
        .iter()
        .zip(expected)
        .any(|(&actual, expected)| actual != expected && (!descriptor || actual != 0))
    {
        bail!("ZIP local and central sizes or checksums disagree");
    }
    let name_len = u16_at(&header, 26);
    let extra_len = u16_at(&header, 28);
    let offset = local + 30 + u64::from(name_len) + u64::from(extra_len);
    let end = offset + u64::from(entry.compressed);
    if end > central || usize::from(name_len) != entry.member.name.len() {
        bail!("invalid ZIP local member bounds");
    }
    let mut name = vec![0; usize::from(name_len)];
    file.read_exact(&mut name)?;
    if name != entry.member.name.as_bytes() {
        bail!("ZIP local and central filenames disagree");
    }
    read_extra(file, extra_len)?;
    entry.member.offset = offset;
    if !descriptor {
        return Ok(end);
    }
    // Streaming writers may append a descriptor, with or without its optional
    // signature. Try the unsigned form first (CRC can equal the signature).
    if end + 12 > central {
        bail!("truncated ZIP data descriptor");
    }
    file.seek(SeekFrom::Start(end))?;
    let mut bytes = [0; 16];
    file.read_exact(&mut bytes[..12])?;
    if [u32_at(&bytes, 0), u32_at(&bytes, 4), u32_at(&bytes, 8)] == expected {
        return Ok(end + 12);
    }
    if u32_at(&bytes, 0) == DESCRIPTOR && end + 16 <= central {
        file.read_exact(&mut bytes[12..])?;
        if [u32_at(&bytes, 4), u32_at(&bytes, 8), u32_at(&bytes, 12)] == expected {
            return Ok(end + 16);
        }
    }
    bail!("ZIP data descriptor does not match central directory")
}

fn index(
    file: &mut fs::File,
    limits: &Limits,
    permissions: &OsPermissions,
) -> Result<Vec<ZipEntry>> {
    let length = file.metadata()?.len();
    zip32(length)?;
    if length < 22 {
        bail!("truncated ZIP archive");
    }
    let tail_len = length.min(65535 + 22) as usize;
    let mut tail = vec![0; tail_len];
    file.seek(SeekFrom::Start(length - tail_len as u64))?;
    file.read_exact(&mut tail)?;
    let end_pos = (0..=tail_len - 22)
        .rev()
        .find(|&i| {
            u32_at(&tail, i) == END && i + 22 + usize::from(u16_at(&tail, i + 20)) == tail_len
        })
        .context("ZIP end record not found")?;
    let end = &tail[end_pos..];
    let count = usize::from(u16_at(end, 10));
    if u16_at(end, 4) != 0 || u16_at(end, 6) != 0 || u16_at(end, 8) != u16_at(end, 10) {
        bail!("multi-volume ZIP archives are unsupported");
    }
    if count > MAX_COUNT {
        bail!("ZIP64 is not supported");
    }
    limits.check(count, 0)?;
    let central = u64::from(u32_at(end, 16));
    let central_size = u64::from(u32_at(end, 12));
    let central_end = length - tail_len as u64 + end_pos as u64;
    zip32(central)?;
    zip32(central_size)?;
    if central + central_size != central_end {
        bail!("invalid ZIP central directory bounds");
    }
    let mut entries = Vec::with_capacity(count);
    let mut ranges = Vec::with_capacity(count);
    let mut paths = HashSet::new();
    let mut total = 0u64;
    file.seek(SeekFrom::Start(central))?;
    for i in 0..count {
        checkpoint(permissions)?;
        if file.stream_position()? + 46 > central_end {
            bail!("truncated ZIP central directory");
        }
        let mut header = [0; 46];
        file.read_exact(&mut header)?;
        let method = u16_at(&header, 10);
        let flags = u16_at(&header, 8);
        if u32_at(&header, 0) != CENTRAL
            || u16_at(&header, 6) > 20
            || u16_at(&header, 34) != 0
            || !matches!(method, 0 | 8)
            || !flags_valid(flags, method)
        {
            bail!("unsupported ZIP member (version, encryption, compression or volume)");
        }
        let name_len = usize::from(u16_at(&header, 28));
        let extra_len = u16_at(&header, 30);
        let comment_len = u16_at(&header, 32);
        let next = file.stream_position()?
            + name_len as u64
            + u64::from(extra_len)
            + u64::from(comment_len);
        if name_len == 0 || name_len > 257 || next > central_end {
            bail!("invalid ZIP central member bounds");
        }
        let mut name = vec![0; name_len];
        file.read_exact(&mut name)?;
        let name = String::from_utf8(name).context("ZIP member name must be UTF-8 (or ASCII)")?;
        // Non-ASCII names without the UTF-8 flag may have a legacy encoding.
        if flags & UTF8 == 0 && !name.is_ascii() {
            bail!("non-ASCII ZIP member must declare UTF-8 encoding");
        }
        let path = member_path(&name)?;
        let directory = directory_kind(&name, header[5], u32_at(&header, 38))?;
        if !paths.insert(path.clone()) {
            bail!("duplicate ZIP member `{name}`");
        }
        read_extra(file, extra_len)?;
        let size = u64::from(u32_at(&header, 24));
        let compressed = u32_at(&header, 20);
        zip32(size)?;
        zip32(u64::from(compressed))?;
        if directory && size != 0 || method == 0 && u64::from(compressed) != size {
            bail!("invalid ZIP member size");
        }
        total = total.checked_add(size).context("archive size overflow")?;
        limits.check(i + 1, total)?;
        let local = u32_at(&header, 42);
        let mut entry = ZipEntry {
            member: Entry {
                name,
                path,
                directory,
                size,
                offset: 0,
            },
            method,
            crc: u32_at(&header, 16),
            compressed,
            local,
        };
        let end = read_local(file, &mut entry, flags, central)?;
        ranges.push((u64::from(local), end));
        entries.push(entry);
        file.seek(SeekFrom::Start(next))?;
        if (i + 1) % 128 == 0 {
            permissions.report_progress(
                json!({"phase":"indexing","completed":i+1,"total":count,"unit":"entries"}),
            );
        }
    }
    if file.stream_position()? != central_end {
        bail!("ZIP central directory size mismatch");
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        bail!("overlapping ZIP members");
    }
    let files: HashSet<&Path> = entries
        .iter()
        .filter(|e| !e.member.directory)
        .map(|e| e.member.path.as_path())
        .collect();
    for entry in &entries {
        if entry
            .member
            .path
            .ancestors()
            .skip(1)
            .any(|parent| files.contains(parent))
        {
            bail!("ZIP member has a regular file as its parent");
        }
    }
    permissions.report_progress(
        json!({"phase":"indexing","completed":count,"total":count,"unit":"entries"}),
    );
    Ok(entries)
}

fn write_payload(
    input: &mut fs::File,
    output: &mut fs::File,
    size: u64,
    method: u16,
    permissions: &OsPermissions,
) -> Result<u32> {
    let mut crc = !0u32;
    let mut total = 0u64;
    let mut source = vec![0; CHUNK];
    let mut destination = vec![0; CHUNK];
    let mut compressor = (method == 8).then(|| {
        let mut compressor = Box::<CompressorOxide>::default();
        compressor.set_format_and_level(DataFormat::Raw, 6);
        compressor
    });
    loop {
        checkpoint(permissions)?;
        let n = input.read(&mut source)?;
        total = total
            .checked_add(n as u64)
            .context("ZIP source size overflow")?;
        if total > size || n == 0 && total != size {
            bail!("source size changed during archiving");
        }
        crc = gzip::update_crc(crc, &source[..n]);
        if let Some(compressor) = compressor.as_mut() {
            let finishing = n == 0;
            let mut remaining = &source[..n];
            loop {
                checkpoint(permissions)?;
                let step = deflate(
                    compressor,
                    remaining,
                    &mut destination,
                    if finishing {
                        MZFlush::Finish
                    } else {
                        MZFlush::None
                    },
                );
                let status = step
                    .status
                    .map_err(|error| anyhow!("ZIP DEFLATE failed: {error:?}"))?;
                zip32(output.stream_position()? + step.bytes_written as u64)?;
                output.write_all(&destination[..step.bytes_written])?;
                remaining = &remaining[step.bytes_consumed..];
                if status == MZStatus::StreamEnd {
                    if !finishing || !remaining.is_empty() {
                        bail!("ZIP compressor ended early");
                    }
                    return Ok(!crc);
                }
                if !finishing && remaining.is_empty() {
                    break;
                }
                if step.bytes_consumed == 0 && step.bytes_written == 0 {
                    bail!("ZIP compressor made no progress");
                }
            }
        } else {
            zip32(output.stream_position()? + n as u64)?;
            output.write_all(&source[..n])?;
            if n == 0 {
                return Ok(!crc);
            }
        }
        permissions.report_progress(
            json!({"phase":"archiving","completed":total,"total":size,"unit":"bytes"}),
        );
    }
}

fn local_header(entry: &ZipEntry) -> Result<[u8; 30]> {
    let mut header = [0; 30];
    put32(&mut header, 0, LOCAL);
    put16(&mut header, 4, 20);
    put16(&mut header, 6, UTF8);
    put16(&mut header, 8, entry.method);
    put16(&mut header, 12, 0x21); // 1980-01-01, a valid DOS date.
    put32(&mut header, 14, entry.crc);
    put32(&mut header, 18, entry.compressed);
    put32(&mut header, 22, zip32(entry.member.size)?);
    put16(&mut header, 26, u16::try_from(entry.member.name.len())?);
    Ok(header)
}

fn central_header(entry: &ZipEntry) -> Result<[u8; 46]> {
    let mut header = [0; 46];
    put32(&mut header, 0, CENTRAL);
    put16(&mut header, 4, 0x0314); // Unix, version 2.0.
    header[6..30].copy_from_slice(&local_header(entry)?[4..28]);
    let attrs = if entry.member.directory {
        (0o040755 << 16) | 0x10
    } else {
        0o100644 << 16
    };
    put32(&mut header, 38, attrs);
    put32(&mut header, 42, entry.local);
    Ok(header)
}

pub(super) fn create(
    args: &Map<String, Value>,
    limits: &Limits,
    permissions: &OsPermissions,
) -> Result<Value> {
    let method = match args.get("compression").map(Value::as_str) {
        None | Some(Some("deflate")) => 8,
        Some(Some("store")) => 0,
        _ => bail!("ZIP compression must be deflate or store"),
    };
    let sources = paths_arg(args, "from")?;
    if sources.is_empty() {
        bail!("archive requires at least one source");
    }
    let target = path_arg(args, "to")?;
    let parent = fs::canonicalize(target.parent().context("archive destination parent")?)?;
    let mut names = HashSet::new();
    let mut pending = Vec::new();
    for source in sources {
        let meta = fs::symlink_metadata(&source)?;
        if !plain_file_or_dir(&meta) {
            bail!("archive sources must be regular files or directories");
        }
        if meta.is_dir() && parent.starts_with(fs::canonicalize(&source)?) {
            bail!("archive destination cannot be inside a source directory");
        }
        let name = source
            .file_name()
            .and_then(|v| v.to_str())
            .context("archive source needs a UTF-8 basename")?
            .to_owned();
        member_path(&name)?;
        if !names.insert(name.clone()) {
            bail!("duplicate source basename `{name}`");
        }
        pending.push((source, name));
    }
    let mut created = Created::default();
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)?;
    created.files.push(target.clone());
    let mut entries = Vec::new();
    let mut total = 0u64;
    while let Some((source, name)) = pending.pop() {
        checkpoint(permissions)?;
        let meta = fs::symlink_metadata(&source)?;
        if !plain_file_or_dir(&meta) {
            bail!("unsupported source type: {}", source.display());
        }
        let directory = meta.is_dir();
        let size = if directory { 0 } else { meta.len() };
        zip32(size)?;
        total = total.checked_add(size).context("archive size overflow")?;
        limits.check(entries.len() + 1, total)?;
        if entries.len() >= MAX_COUNT {
            bail!("ZIP32 member count limit exceeded");
        }
        let path = member_path(&name)?;
        let mut entry = ZipEntry {
            member: Entry {
                name: if directory {
                    format!("{name}/")
                } else {
                    name.clone()
                },
                path,
                directory,
                size,
                offset: 0,
            },
            method: if directory { 0 } else { method },
            crc: 0,
            compressed: 0,
            local: zip32(output.stream_position()?)?,
        };
        output.write_all(&local_header(&entry)?)?;
        output.write_all(entry.member.name.as_bytes())?;
        entry.member.offset = output.stream_position()?;
        if directory {
            for child in fs::read_dir(source)? {
                checkpoint(permissions)?;
                let child = child?;
                let filename = child
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow!("non-UTF-8 filename"))?;
                let child_name = format!("{name}/{filename}");
                member_path(&child_name)?;
                limits.check(entries.len() + pending.len() + 2, total)?;
                if entries.len() + pending.len() + 2 > MAX_COUNT {
                    bail!("ZIP32 member count limit exceeded");
                }
                pending.push((child.path(), child_name));
            }
        } else {
            let mut input = fs::File::open(source)?;
            entry.crc = write_payload(&mut input, &mut output, size, method, permissions)?;
            let end = output.stream_position()?;
            entry.compressed = zip32(end - entry.member.offset)?;
            output.seek(SeekFrom::Start(u64::from(entry.local)))?;
            output.write_all(&local_header(&entry)?)?;
            output.seek(SeekFrom::Start(end))?;
        }
        entries.push(entry);
        permissions.report_progress(json!({"phase":"archiving","completed":entries.len(),"total":null,"unit":"entries","bytes":total}));
    }
    let central = zip32(output.stream_position()?)?;
    for entry in &entries {
        checkpoint(permissions)?;
        output.write_all(&central_header(entry)?)?;
        output.write_all(entry.member.name.as_bytes())?;
    }
    let end = output.stream_position()?;
    zip32(end + 22)?;
    let mut header = [0; 22];
    put32(&mut header, 0, END);
    put16(&mut header, 8, entries.len() as u16);
    put16(&mut header, 10, entries.len() as u16);
    put32(&mut header, 12, zip32(end - u64::from(central))?);
    put32(&mut header, 16, central);
    output.write_all(&header)?;
    output.sync_all()?;
    checkpoint(permissions)?;
    drop(output);
    created.committed = true;
    Ok(json!({"path":path_text(&target)?,"entries":entries.len(),"bytes":total}))
}

fn extract_payload(
    file: &mut fs::File,
    output: &mut impl Write,
    entry: &ZipEntry,
    permissions: &OsPermissions,
) -> Result<()> {
    file.seek(SeekFrom::Start(entry.member.offset))?;
    let mut remaining = BufReader::with_capacity(CHUNK, file).take(u64::from(entry.compressed));
    let mut crc = !0u32;
    let mut total = 0u64;
    let mut buffer = vec![0; CHUNK];
    let mut state = (entry.method == 8).then(|| InflateState::new_boxed(DataFormat::Raw));
    loop {
        checkpoint(permissions)?;
        let bytes = remaining.fill_buf()?;
        let (consumed, written, ended) = if let Some(state) = state.as_mut() {
            let step = inflate(
                state,
                bytes,
                &mut buffer,
                if bytes.is_empty() {
                    MZFlush::Finish
                } else {
                    MZFlush::None
                },
            );
            let ended = match step.status {
                Ok(MZStatus::StreamEnd) => true,
                Ok(MZStatus::Ok) | Err(MZError::Buf)
                    if step.bytes_written > 0 || step.bytes_consumed > 0 =>
                {
                    false
                }
                _ => bail!("invalid or truncated ZIP DEFLATE stream: {:?}", step.status),
            };
            (step.bytes_consumed, &buffer[..step.bytes_written], ended)
        } else {
            (bytes.len(), bytes, bytes.is_empty())
        };
        total = total
            .checked_add(written.len() as u64)
            .context("ZIP member size overflow")?;
        if total > entry.member.size {
            bail!("ZIP member exceeds its declared size");
        }
        crc = gzip::update_crc(crc, written);
        output.write_all(written)?;
        remaining.consume(consumed);
        permissions.report_progress(json!({"phase":"extracting","completed":total,"total":entry.member.size,"unit":"bytes","path":entry.member.name}));
        if ended {
            break;
        }
    }
    if remaining.limit() != 0 || total != entry.member.size || !crc != entry.crc {
        bail!("ZIP member checksum, compressed length or expanded size mismatch");
    }
    Ok(())
}

pub(super) fn read(
    name: &str,
    args: &Map<String, Value>,
    file: &mut fs::File,
    limits: &Limits,
    permissions: &OsPermissions,
) -> Result<Value> {
    let entries = index(file, limits, permissions)?;
    if name == "$archive.list" {
        return Ok(Value::Array(
            entries.iter().map(|entry| entry.member.record()).collect(),
        ));
    }
    let target = path_arg(args, "to")?;
    let mut created = Created::default();
    fs::create_dir(&target)?;
    created.add_dir(target.clone());
    for (i, entry) in entries.iter().enumerate() {
        checkpoint(permissions)?;
        if entry.member.directory {
            extract_payload(file, &mut std::io::sink(), entry, permissions)?;
            ensure_dirs(&target, &entry.member.path, &mut created)?;
        } else {
            ensure_dirs(
                &target,
                entry.member.path.parent().unwrap_or(Path::new("")),
                &mut created,
            )?;
            let path = target.join(&entry.member.path);
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            created.files.push(path);
            extract_payload(file, &mut output, entry, permissions)?;
            output.sync_all()?;
        }
        permissions.report_progress(
            json!({"phase":"extracting","completed":i+1,"total":entries.len(),"unit":"entries"}),
        );
    }
    checkpoint(permissions)?;
    created.committed = true;
    Ok(
        json!({"path":path_text(&target)?,"entries":entries.len(),"bytes":entries.iter().map(|entry|entry.member.size).sum::<u64>()}),
    )
}
