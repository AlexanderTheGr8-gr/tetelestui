//! Portable POSIX ustar, gzip-compressed TAR and ZIP32 archives. Regular files and directories
//! only; never restore links, devices, ownership or permission metadata.
use super::*;
use std::{
    io::{Seek, SeekFrom},
    sync::atomic::AtomicU64,
};

mod zip;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

const BLOCK: usize = 512;
const DEFAULT_ARCHIVE_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 0o77777777777;

struct Limits {
    entries: usize,
    bytes: u64,
}

impl Limits {
    fn from_args(args: &Map<String, Value>) -> Result<Self> {
        let bytes = match args.get("max_bytes") {
            None => DEFAULT_ARCHIVE_BYTES,
            Some(value) => value
                .as_u64()
                .filter(|n| *n <= MAX_ARCHIVE_BYTES)
                .context("max_bytes must be a nonnegative integer up to 1 TiB")?,
        };
        Ok(Self {
            entries: bound(args, "limit", DEFAULT_ENTRIES, MAX_ENTRIES)?,
            bytes,
        })
    }

    fn check(&self, count: usize, total: u64) -> Result<()> {
        if count > self.entries {
            bail!("archive entry limit reached");
        }
        if total > self.bytes {
            bail!("archive byte limit reached");
        }
        Ok(())
    }
}

fn checkpoint(permissions: &OsPermissions) -> Result<()> {
    if permissions.is_cancelled() {
        bail!("archive operation cancelled");
    }
    Ok(())
}

fn plain_file_or_dir(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink() && (meta.is_file() || meta.is_dir())
}

// Archive paths use forward slashes even on Windows. The portable subset
// rejects traversal, drive/stream names and Windows device aliases.
fn member_path(name: &str) -> Result<PathBuf> {
    let mut path = PathBuf::new();
    let name = name.strip_suffix('/').unwrap_or(name);
    if name.is_empty() || name.len() > 256 {
        bail!("invalid archive member path");
    }
    for component in name.split('/') {
        if component.is_empty()
            || matches!(component, "." | "..")
            || component.chars().any(|c| {
                c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
            })
            || component.ends_with(['.', ' '])
        {
            bail!("unsupported archive member path `{name}`");
        }
        let stem = component
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(*prefix).is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        }) {
            bail!("unsupported device-like archive member `{name}`");
        }
        path.push(component);
    }
    Ok(path)
}

fn field_text(field: &[u8]) -> Result<&str> {
    let length = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    Ok(std::str::from_utf8(&field[..length])?)
}

fn octal(field: &[u8]) -> Result<u64> {
    let text = std::str::from_utf8(field)?.trim_matches(['\0', ' ']);
    if text.is_empty() {
        return Ok(0);
    }
    Ok(u64::from_str_radix(text, 8).context("invalid archive numeric field")?)
}

fn write_octal(field: &mut [u8], value: u64) -> Result<()> {
    let digits = format!("{:0width$o}", value, width = field.len() - 1);
    if digits.len() >= field.len() {
        bail!("value does not fit in ustar header");
    }
    field[..digits.len()].copy_from_slice(digits.as_bytes());
    Ok(())
}

fn checksum(header: &[u8; BLOCK]) -> u64 {
    header
        .iter()
        .enumerate()
        .map(|(i, b)| {
            if (148..156).contains(&i) {
                32
            } else {
                u64::from(*b)
            }
        })
        .sum()
}

fn header(name: &str, directory: bool, size: u64) -> Result<[u8; BLOCK]> {
    member_path(name)?;
    if size > MAX_FILE_BYTES {
        bail!("file exceeds ustar's size field");
    }
    let mut header = [0; BLOCK];
    let (prefix, basename) = if name.len() <= 100 {
        ("", name)
    } else {
        name.match_indices('/')
            .rev()
            .find_map(|(i, _)| {
                let (prefix, tail) = (&name[..i], &name[i + 1..]);
                (prefix.len() <= 155 && tail.len() <= 100).then_some((prefix, tail))
            })
            .context("path does not fit in ustar name/prefix fields")?
    };
    header[..basename.len()].copy_from_slice(basename.as_bytes());
    header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    write_octal(&mut header[100..108], if directory { 0o755 } else { 0o644 })?;
    write_octal(&mut header[108..116], 0)?;
    write_octal(&mut header[116..124], 0)?;
    write_octal(&mut header[124..136], size)?;
    write_octal(&mut header[136..148], 0)?;
    header[156] = if directory { b'5' } else { b'0' };
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let sum = checksum(&header);
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    Ok(header)
}

struct Entry {
    name: String,
    path: PathBuf,
    directory: bool,
    size: u64,
    offset: u64,
}

impl Entry {
    fn record(&self) -> Value {
        json!({"path":self.name,"kind":if self.directory {"directory"} else {"file"},"size":self.size})
    }
}

fn read_index(
    file: &mut fs::File,
    limits: &Limits,
    permissions: &OsPermissions,
) -> Result<Vec<Entry>> {
    let length = file.metadata()?.len();
    let mut entries = Vec::new();
    let mut names = HashSet::new();
    let mut total = 0u64;
    loop {
        checkpoint(permissions)?;
        let mut header = [0; BLOCK];
        file.read_exact(&mut header)
            .context("missing or truncated tar header")?;
        if header.iter().all(|b| *b == 0) {
            file.read_exact(&mut header)
                .context("missing second tar end block")?;
            if header.iter().any(|b| *b != 0) {
                bail!("invalid tar end marker");
            }
            break;
        }
        if &header[257..263] != b"ustar\0" || &header[263..265] != b"00" {
            bail!("unsupported archive format; expected uncompressed POSIX ustar");
        }
        if octal(&header[148..156])? != checksum(&header) {
            bail!("tar header checksum mismatch");
        }
        let directory = match header[156] {
            b'5' => true,
            b'0' | 0 => false,
            _ => bail!(
                "archive contains an unsupported member type (only regular files and directories are supported)"
            ),
        };
        let basename = field_text(&header[..100])?;
        let prefix = field_text(&header[345..500])?;
        let name = if prefix.is_empty() {
            basename.to_owned()
        } else {
            format!("{prefix}/{basename}")
        };
        if !directory && name.ends_with('/') {
            bail!("regular file has a directory name");
        }
        let path = member_path(&name)?;
        if !names.insert(path.clone()) {
            bail!("duplicate archive member `{name}`");
        }
        let size = octal(&header[124..136])?;
        if directory && size != 0 || size > MAX_FILE_BYTES {
            bail!("invalid tar member size");
        }
        total = total.checked_add(size).context("archive size overflow")?;
        limits.check(entries.len() + 1, total)?;
        let offset = file.stream_position()?;
        let next = offset
            .checked_add(size.div_ceil(BLOCK as u64) * BLOCK as u64)
            .context("archive offset overflow")?;
        if next > length {
            bail!("truncated archive member `{name}`");
        }
        entries.push(Entry {
            name,
            path,
            directory,
            size,
            offset,
        });
        if entries.len() % 128 == 0 {
            permissions.report_progress(
                json!({"phase":"indexing","completed":entries.len(),"total":null,"unit":"entries"}),
            );
        }
        file.seek(SeekFrom::Start(next))?;
    }
    permissions.report_progress(
        json!({"phase":"indexing","completed":entries.len(),"total":null,"unit":"entries"}),
    );
    Ok(entries)
}

fn copy_exact(
    input: &mut impl Read,
    output: &mut impl Write,
    size: u64,
    phase: &str,
    member: &str,
    permissions: &OsPermissions,
) -> Result<()> {
    let mut buffer = [0u8; 65536];
    let mut completed = 0u64;
    while completed < size {
        checkpoint(permissions)?;
        let length = (size - completed).min(buffer.len() as u64) as usize;
        input.read_exact(&mut buffer[..length])?;
        output.write_all(&buffer[..length])?;
        completed += length as u64;
        permissions.report_progress(
            json!({"phase":phase,"completed":completed,"total":size,"unit":"bytes","path":member}),
        );
    }
    checkpoint(permissions)?;
    Ok(())
}

// Roll back only entries that this operation created. Never remove an
// existing destination or unrelated files inserted by another process.
#[derive(Default)]
struct Created {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    dir_set: HashSet<PathBuf>,
    committed: bool,
}

impl Created {
    fn add_dir(&mut self, path: PathBuf) {
        self.dir_set.insert(path.clone());
        self.dirs.push(path);
    }
}

impl Drop for Created {
    fn drop(&mut self) {
        if !self.committed {
            for path in self.files.iter().rev() {
                let _ = fs::remove_file(path);
            }
            for path in self.dirs.iter().rev() {
                let _ = fs::remove_dir(path);
            }
        }
    }
}

fn create_archive(
    args: &Map<String, Value>,
    limits: &Limits,
    permissions: &OsPermissions,
) -> Result<Value> {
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
    let mut count = 0usize;
    let mut total = 0u64;
    while let Some((source, name)) = pending.pop() {
        checkpoint(permissions)?;
        let meta = fs::symlink_metadata(&source)?;
        if !plain_file_or_dir(&meta) {
            bail!("unsupported source type: {}", source.display());
        }
        let directory = meta.is_dir();
        let size = if directory { 0 } else { meta.len() };
        count += 1;
        total = total.checked_add(size).context("archive size overflow")?;
        limits.check(count, total)?;
        output.write_all(&header(&name, directory, size)?)?;
        if directory {
            for entry in fs::read_dir(source)? {
                checkpoint(permissions)?;
                let entry = entry?;
                let filename = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow!("non-UTF-8 filename"))?;
                let child = format!("{name}/{filename}");
                member_path(&child)?;
                limits.check(count + pending.len() + 1, total)?;
                pending.push((entry.path(), child));
            }
        } else {
            let mut input = fs::File::open(source)?;
            copy_exact(
                &mut input,
                &mut output,
                size,
                "archiving",
                &name,
                permissions,
            )?;
            let mut extra = [0u8; 1];
            if input.read(&mut extra)? != 0 {
                bail!("source size changed during archiving");
            }
            let padding = (BLOCK as u64 - size % BLOCK as u64) % BLOCK as u64;
            output.write_all(&[0; BLOCK][..padding as usize])?;
        }
        permissions.report_progress(json!({"phase":"archiving","completed":count,"total":null,"unit":"entries","bytes":total}));
    }
    output.write_all(&[0; BLOCK * 2])?;
    output.sync_all()?;
    checkpoint(permissions)?;
    drop(output);
    created.committed = true;
    Ok(json!({"path":path_text(&target)?,"entries":count,"bytes":total}))
}

fn ensure_dirs(root: &Path, relative: &Path, created: &mut Created) -> Result<()> {
    let mut path = root.to_path_buf();
    for component in relative.components() {
        path.push(component.as_os_str());
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() && plain_file_or_dir(&meta) => {
                if !created.dir_set.contains(&path) {
                    bail!("unexpected existing archive directory");
                }
            }
            Ok(_) => bail!("archive parent is not a directory"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&path)?;
                created.add_dir(path.clone());
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn extract_archive(
    args: &Map<String, Value>,
    file: &mut fs::File,
    entries: &[Entry],
    permissions: &OsPermissions,
) -> Result<Value> {
    let target = path_arg(args, "to")?;
    let mut created = Created::default();
    // Never merge into an existing directory. Validate the entire archive's
    // headers before creating this root (read_index runs before this function).
    fs::create_dir(&target)?;
    created.add_dir(target.clone());
    for (index, entry) in entries.iter().enumerate() {
        checkpoint(permissions)?;
        if entry.directory {
            ensure_dirs(&target, &entry.path, &mut created)?;
        } else {
            ensure_dirs(
                &target,
                entry.path.parent().unwrap_or(Path::new("")),
                &mut created,
            )?;
            let path = target.join(&entry.path);
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            created.files.push(path);
            file.seek(SeekFrom::Start(entry.offset))?;
            copy_exact(
                file,
                &mut output,
                entry.size,
                "extracting",
                &entry.name,
                permissions,
            )?;
            output.sync_all()?;
        }
        permissions.report_progress(json!({"phase":"extracting","completed":index+1,"total":entries.len(),"unit":"entries"}));
    }
    checkpoint(permissions)?;
    created.committed = true;
    Ok(
        json!({"path":path_text(&target)?,"entries":entries.len(),"bytes":entries.iter().map(|e|e.size).sum::<u64>()}),
    )
}

// A private, uniquely created staging directory holds one uncompressed TAR.
// This keeps memory bounded and lets the existing complete index validation
// run before creating any extraction destination.
struct TempTar {
    dir: PathBuf,
}

impl TempTar {
    fn new(parent: &Path) -> Result<Self> {
        let parent = fs::canonicalize(parent)?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        for _ in 0..128 {
            let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!(".tetelestui-tar-{}-{counter}", std::process::id()));
            match builder.create(&dir) {
                Ok(()) => return Ok(Self { dir }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        bail!("could not allocate a private archive staging directory")
    }

    fn path(&self) -> PathBuf {
        self.dir.join("archive.tar")
    }
}

impl Drop for TempTar {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path());
        let _ = fs::remove_dir(&self.dir);
    }
}

fn create_with_format(
    args: &Map<String, Value>,
    limits: &Limits,
    permissions: &OsPermissions,
) -> Result<Value> {
    let target = path_arg(args, "to")?;
    let format = match args.get("format") {
        Some(value) => value
            .as_str()
            .context("format must be tar, tar.gz or zip")?,
        None => {
            let name = path_text(&target)?.to_ascii_lowercase();
            if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
                "tar.gz"
            } else if name.ends_with(".zip") {
                "zip"
            } else {
                "tar"
            }
        }
    };
    if format == "tar" {
        return create_archive(args, limits, permissions);
    }
    if format == "zip" {
        return zip::create(args, limits, permissions);
    }
    if !matches!(format, "tar.gz" | "tgz") {
        bail!("unsupported archive format; expected tar, tar.gz or zip");
    }
    match fs::symlink_metadata(&target) {
        Ok(_) => bail!("archive destination already exists"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let temporary = TempTar::new(target.parent().context("archive destination parent")?)?;
    let tar_path = temporary.path();
    let mut tar_args = args.clone();
    tar_args.insert("to".into(), json!(path_text(&tar_path)?));
    let mut result = create_archive(&tar_args, limits, permissions)?;
    let mut input = fs::File::open(tar_path)?;
    let mut created = Created::default();
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)?;
    created.files.push(target.clone());
    gzip::compress(&mut input, &mut output, permissions)?;
    output.sync_all()?;
    checkpoint(permissions)?;
    drop(output);
    created.committed = true;
    result["path"] = json!(path_text(&target)?);
    Ok(result)
}

pub(super) fn run(name: &str, value: &Value, permissions: &OsPermissions) -> Result<Value> {
    let args = arguments(
        value,
        match name {
            "$archive.create" => &["from", "to"][..],
            "$archive.extract" => &["path", "to"][..],
            _ => &["path"][..],
        },
    )?;
    let limits = Limits::from_args(&args)?;
    let result = (|| -> Result<Value> {
        if name == "$archive.create" {
            return create_with_format(&args, &limits, permissions);
        }
        let path = path_arg(&args, "path")?;
        if !fs::metadata(&path)?.is_file() {
            bail!("archive must be a regular file");
        }
        let temporary;
        let mut file = fs::File::open(path)?;
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic)?;
        file.seek(SeekFrom::Start(0))?;
        if matches!(magic, [0x50, 0x4b, 3, 4] | [0x50, 0x4b, 5, 6]) {
            return zip::read(name, &args, &mut file, &limits, permissions);
        }
        if magic[..2] == [0x1f, 0x8b] {
            temporary = TempTar::new(&env::temp_dir())?;
            let tar_path = temporary.path();
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tar_path)?;
            // Each ustar member uses a header and at most 511 padding bytes.
            // Allow extra zero padding from conventional tar blocking factors.
            let expanded_limit = limits
                .bytes
                .saturating_add((limits.entries as u64).saturating_mul(1024))
                .saturating_add(65536);
            gzip::decompress(&mut file, &mut output, expanded_limit, permissions)?;
            drop(output);
            file = fs::File::open(tar_path)?;
        }
        let entries = read_index(&mut file, &limits, permissions)?;
        if name == "$archive.list" {
            Ok(Value::Array(entries.iter().map(Entry::record).collect()))
        } else {
            extract_archive(&args, &mut file, &entries, permissions)
        }
    })();
    match result {
        Ok(data) => Ok(success(name, data)),
        Err(_) if permissions.is_cancelled() => Ok(cancelled_result(name, Vec::new(), Vec::new())),
        Err(error) => Err(error),
    }
}
