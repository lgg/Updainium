//! ZIP extraction into an empty transaction staging directory. Never applies archive
//! permissions, links, or special-file metadata to the filesystem.
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use zip::{CompressionMethod, ZipArchive};

const MAX_ENTRIES: usize = 100_000;
const MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_LZMA_DICTIONARY: u32 = 128 * 1024 * 1024;
const MAX_PATH_DEPTH: usize = 128;

fn failure(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn check_directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(failure(format!("Unsafe staging directory: {}", path.display())));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(failure("Reparse points in staging paths are not supported."));
        }
    }
    Ok(())
}

fn check_stage(stage: &Path) -> io::Result<()> {
    if !stage.is_absolute() || stage.parent().is_none() {
        return Err(failure("ZIP staging directory must be absolute."));
    }
    for ancestor in stage.ancestors() {
        check_directory(ancestor)?;
    }
    if fs::read_dir(stage)?.next().is_some() {
        return Err(failure("ZIP staging directory must be empty."));
    }
    Ok(())
}

fn valid_component(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." ||
        name.ends_with([' ', '.']) || name.encode_utf16().count() > 255 ||
        name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c) || c == '\u{fffd}') ||
        name.eq_ignore_ascii_case(".updainium-portable.json") {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").trim_end_matches(' ').to_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return false;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(suffix) = stem.strip_prefix(prefix) {
            if suffix.chars().count() == 1 && "0123456789¹²³".contains(suffix) {
                return false;
            }
        }
    }
    true
}

fn parts(name: &str, directory: bool) -> io::Result<Vec<String>> {
    let normalized = name.replace('\\', "/");
    let path = if directory { normalized.strip_suffix('/').unwrap_or(&normalized) } else { &normalized };
    let components: Vec<String> = path.split('/').map(str::to_owned).collect();
    if components.len() > MAX_PATH_DEPTH || !components.iter().all(|part| valid_component(part)) {
        return Err(failure(format!("Unsafe Windows ZIP path: {name:?}")));
    }
    Ok(components)
}

#[derive(Default)]
struct Paths {
    entries: HashSet<String>,
    nodes: HashMap<String, (String, bool)>,
}
impl Paths {
    fn create(&mut self, stage: &Path, parts: &[String], directory: bool) -> io::Result<PathBuf> {
        let spelling = parts.join("/");
        if !self.entries.insert(spelling.to_uppercase()) {
            return Err(failure(format!("Duplicate ZIP path: {spelling}")));
        }
        let mut path = stage.to_path_buf();
        let mut prefix = String::new();
        for (index, component) in parts.iter().enumerate() {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(component);
            path.push(component);
            let dir = index + 1 < parts.len() || directory;
            let key = prefix.to_uppercase();
            if let Some((existing, was_dir)) = self.nodes.get(&key) {
                if existing != &prefix || !dir || !was_dir {
                    return Err(failure(format!("Conflicting ZIP path: {prefix}")));
                }
                check_directory(&path)?;
            } else {
                if dir {
                    // Create rather than silently accepting an existing directory (including 8.3 aliases).
                    fs::create_dir(&path)?;
                    check_directory(&path)?;
                }
                self.nodes.insert(key, (prefix.clone(), dir));
            }
        }
        Ok(path)
    }
}

fn copy_checked(
    reader: &mut impl Read, writer: &mut impl Write, expected: u64, crc: u32,
    total: &mut u64, limit: u64, check:&impl Fn()->io::Result<()>,
) -> io::Result<()> {
    if expected > limit.saturating_sub(*total) {
        return Err(failure("ZIP exceeds the extraction size limit."));
    }
    let mut buffer = [0u8; 64 * 1024];
    let mut written = 0u64;
    let mut hasher = crc32fast::Hasher::new();
    loop {
        check()?;
        let count = reader.read(&mut buffer)?;
        if count == 0 { break; }
        let count64 = count as u64;
        if count64 > expected.saturating_sub(written) || count64 > limit.saturating_sub(*total) {
            return Err(failure("ZIP exceeded its declared size or extraction limit."));
        }
        writer.write_all(&buffer[..count])?;
        hasher.update(&buffer[..count]);
        written += count64;
        *total += count64;
    }
    if written != expected || hasher.finalize() != crc {
        return Err(failure("ZIP entry is incomplete or has an invalid CRC-32."));
    }
    Ok(())
}

#[cfg(test)]
fn extract_into<R:Read+Seek>(reader:R,stage:&Path,max_entries:usize,limit:u64)->io::Result<()>{extract_into_control(reader,stage,max_entries,limit,&||Ok(()))}
fn extract_into_control<R: Read + Seek>(reader: R, stage: &Path, max_entries: usize, limit: u64, check:&impl Fn()->io::Result<()>) -> io::Result<()> {
    check()?;
    check_stage(stage)?;
    let mut zip = ZipArchive::new(reader).map_err(|e| failure(format!("Invalid ZIP archive: {e}")))?;
    if zip.len() > max_entries { return Err(failure("ZIP has too many entries.")); }
    if zip.has_duplicate_names() { return Err(failure("Duplicate ZIP path.")); }
    zip.validate_header_consistency().map_err(|e| failure(format!("Invalid ZIP headers: {e}")))?;
    let mut paths = Paths::default();
    let mut total = 0u64;
    for index in 0..zip.len() {
        check()?;
        let entry = zip.by_index_data(index).map_err(|e| failure(e.to_string()))?;
        let name = entry.name().map_err(|e| failure(e.to_string()))?.into_owned();
        let directory = name.ends_with('/') || name.ends_with('\\');
        let attrs = entry.external_attributes();
        let kind = (attrs >> 16) & 0xf000;
        if attrs & 0x400 != 0 || !matches!(kind, 0 | 0x4000 | 0x8000) ||
            (kind == 0x4000 && !directory) || (kind == 0x8000 && directory) ||
            (attrs & 0x10 != 0 && !directory) {
            return Err(failure(format!("Unsupported ZIP link or special file: {name:?}")));
        }
        if entry.encrypted() { return Err(failure(format!("Encrypted ZIP entry: {name:?}"))); }
        let method = entry.compression();
        if ![CompressionMethod::STORE, CompressionMethod::DEFLATE, CompressionMethod::BZIP2,
            CompressionMethod::LZMA, CompressionMethod::ZSTD, CompressionMethod::ZSTD_DEPRECATED].contains(&method) {
            return Err(failure(format!("Unsupported ZIP compression method {method:?} in {name:?}")));
        }
        let size = entry.size();
        let crc = entry.crc32();
        if size > limit.saturating_sub(total) || (directory && size != 0) {
            return Err(failure("ZIP exceeds the extraction size limit or has a nonempty directory entry."));
        }
        let components = parts(&name, directory)?;
        if method == CompressionMethod::LZMA {
            let mut raw = zip.by_index_raw(index).map_err(|e| failure(e.to_string()))?;
            let mut header = [0u8; 9];
            raw.read_exact(&mut header)?;
            let dictionary = u32::from_le_bytes(header[5..9].try_into().unwrap());
            if u16::from_le_bytes([header[2], header[3]]) != 5 || dictionary > MAX_LZMA_DICTIONARY {
                return Err(failure("Invalid LZMA header or dictionary exceeds 128 MiB."));
            }
        }
        let target = paths.create(stage, &components, directory)?;
        let mut output: Box<dyn Write> = if directory {
            Box::new(io::sink())
        } else {
            Box::new(OpenOptions::new().write(true).create_new(true).open(&target)?)
        };
        // ZIP's retired Zstandard method ID 20 uses the same frame format as ID 93.
        // Decode both through zstd directly so the frame window has an explicit memory limit.
        let result = if method == CompressionMethod::ZSTD || method == CompressionMethod::ZSTD_DEPRECATED {
            let raw = zip.by_index_raw(index).map_err(|e| failure(e.to_string()))?;
            let mut decoder = zstd::stream::read::Decoder::new(raw)?;
            decoder.window_log_max(27)?;
            copy_checked(&mut decoder, &mut output, size, crc, &mut total, limit, check)
        } else {
            let mut reader = zip.by_index(index).map_err(|e| failure(e.to_string()))?;
            copy_checked(&mut reader, &mut output, size, crc, &mut total, limit, check)
        };
        result.map_err(|e| failure(format!("Could not extract {name:?}: {e}")))?;
        output.flush()?;
    }
    Ok(())
}

pub fn extract_verified(archive: &Path, stage: &Path, expected_hash: &str) -> io::Result<()> {extract_verified_control(archive,stage,expected_hash,&||Ok(()))}
pub(crate) fn extract_verified_control(archive: &Path, stage: &Path, expected_hash: &str, check:&impl Fn()->io::Result<()>) -> io::Result<()> {
    check()?;
    if expected_hash.len() != 64 || !expected_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(failure("Invalid ZIP checksum."));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ: the verified handle denies writers and deletion.
    }
    let file: File = options.open(archive)?;
    if !file.metadata()?.is_file() { return Err(failure("ZIP archive is not a regular file.")); }
    let mut reader = BufReader::new(file);
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop { check()?; let count = reader.read(&mut buffer)?; if count == 0 { break; } digest.update(&buffer[..count]); }
    if !format!("{:x}", digest.finalize()).eq_ignore_ascii_case(expected_hash) {
        return Err(failure("Downloaded ZIP checksum changed."));
    }
    reader.seek(SeekFrom::Start(0))?;
    extract_into_control(reader, stage, MAX_ENTRIES, MAX_BYTES,check)
}

pub fn extract_from_environment() -> io::Result<()> {
    let archive = std::env::var_os("UPDAINIUM_ZIP_ARCHIVE").ok_or_else(|| failure("Missing ZIP archive."))?;
    let stage = std::env::var_os("UPDAINIUM_ZIP_STAGE").ok_or_else(|| failure("Missing ZIP staging directory."))?;
    let digest = std::env::var("UPDAINIUM_ZIP_SHA256").map_err(|_| failure("Missing ZIP checksum."))?;
    extract_verified(Path::new(&archive), Path::new(&stage), &digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, time::{SystemTime, UNIX_EPOCH}};
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    struct Stage(PathBuf);
    impl Stage {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("updainium-zip-{}-{}-{}", std::process::id(),
                SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }
    }
    impl Drop for Stage { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    fn hex(input: &str) -> Vec<u8> {
        input.as_bytes().chunks_exact(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(),16).unwrap()).collect()
    }
    fn u16le(out: &mut Vec<u8>, value: u16) { out.extend(value.to_le_bytes()); }
    fn u32le(out: &mut Vec<u8>, value: u32) { out.extend(value.to_le_bytes()); }
    // Build local and central records independently of the ZIP writer, including
    // methods that zip-rs can read but cannot write and intentionally invalid metadata.
    fn fixture(entries: &[(&str, u16, u16, u32, Vec<u8>, u32, u32)]) -> Vec<u8> {
        let mut body = Vec::new();
        let mut central = Vec::new();
        for (name, method, flags, attrs, compressed, size, crc) in entries {
            let offset = body.len() as u32;
            u32le(&mut body, 0x04034b50);
            for v in [63, *flags, *method, 0, 0] { u16le(&mut body, v); }
            for v in [*crc, compressed.len() as u32, *size] { u32le(&mut body, v); }
            u16le(&mut body, name.len() as u16); u16le(&mut body, 0);
            body.extend(name.as_bytes()); body.extend(compressed);
            u32le(&mut central, 0x02014b50);
            for v in [0x033f, 63, *flags, *method, 0, 0] { u16le(&mut central,v); }
            for v in [*crc, compressed.len() as u32, *size] { u32le(&mut central,v); }
            for v in [name.len() as u16, 0, 0, 0, 0] { u16le(&mut central,v); }
            u32le(&mut central,*attrs); u32le(&mut central,offset); central.extend(name.as_bytes());
        }
        let offset = body.len() as u32;
        let size = central.len() as u32;
        body.extend(central);
        u32le(&mut body,0x06054b50);
        for v in [0,0,entries.len() as u16,entries.len() as u16] { u16le(&mut body,v); }
        u32le(&mut body,size); u32le(&mut body,offset); u16le(&mut body,0);
        body
    }

    #[test]
    fn supported_methods_decode_identical_content() {
        let data = b"portable ZIP test data\n".repeat(20);
        for (method, flags, compressed) in [
            (0,0,data.clone()),
            (8,0,hex("2bc82f2a494cca495588f20c5028492d2e5148492c49e42a18151e7ac200")),
            (12,0,hex("425a6839314159265359ecb1fbd30000a9d78000104000002040103604dc0020007053000014aa864f5369a6a724fc4d93e9304c1304e04e89827c2649c1324d13b2689a26c9d1364c93f8bb9229c28487658fde98")),
            (14,2,hex("090405005d0000800000381bcaac20bba62512a4eabee5ec39e09165049ea4c808e6440c59d9e11eb3d75fff734a0000")),
            (20,0,hex("28b52ffd60cc00f50000b8706f727461626c65205a4950207465737420646174610a010065559d4d")),
            (93,0,hex("28b52ffd60cc00f50000b8706f727461626c65205a4950207465737420646174610a010065559d4d")),
        ] {
            let archive = fixture(&[("App.exe",method,flags,0x81a40000,compressed,data.len() as u32,crc32fast::hash(&data))]);
            let stage = Stage::new();
            extract_into(Cursor::new(archive),&stage.0,100,10000).unwrap_or_else(|e| panic!("method {method}: {e}"));
            assert_eq!(fs::read(stage.0.join("App.exe")).unwrap(),data);
        }
    }

    #[test]
    fn rejects_unsafe_paths_links_encryption_and_corruption() {
        let data = vec![1u8];
        let crc = crc32fast::hash(&data);
        for name in ["../escape.exe","C:/app.exe","/absolute","a//b","a/../b","CON.txt","COM¹.exe","foo:stream","foo. ",".updainium-portable.json","a\\..\\b"] {
            let stage = Stage::new();
            assert!(extract_into(Cursor::new(fixture(&[(name,0,0,0,data.clone(),1,crc)])),&stage.0,100,100).is_err(),"{name}");
        }
        for (method,flags,attrs,size,checksum) in [(0,0,0xa1ff0000,1,crc),(0,0,0x400,1,crc),(0,1,0,1,crc),(99,0,0,1,crc),(0,0,0,1,0),(0,0,0,2,crc)] {
            let stage = Stage::new();
            assert!(extract_into(Cursor::new(fixture(&[("App.exe",method,flags,attrs,data.clone(),size,checksum)])),&stage.0,100,100).is_err());
        }
        for names in [("App.exe","app.EXE"),("App.exe","App.exe"),("foo/a","FOO/b"),("foo","foo/b")] {
            let stage = Stage::new();
            assert!(extract_into(Cursor::new(fixture(&[(names.0,0,0,0,data.clone(),1,crc),(names.1,0,0,0,data.clone(),1,crc)])),&stage.0,100,100).is_err());
        }
    }

    #[test]
    fn limits_and_sha256_are_enforced() {
        let data = vec![1u8;8];
        let archive = fixture(&[("App.exe",0,0,0,data.clone(),8,crc32fast::hash(&data))]);
        let stage = Stage::new();
        assert!(extract_into(Cursor::new(archive.clone()),&stage.0,0,100).is_err());
        assert!(extract_into(Cursor::new(archive.clone()),&stage.0,100,7).is_err());
        let files = Stage::new();
        let path = files.0.join("app.zip");
        fs::write(&path,&archive).unwrap();
        assert!(extract_verified(&path,&stage.0,&"0".repeat(64)).is_err());
        assert!(fs::read_dir(&stage.0).unwrap().next().is_none());
        extract_verified(&path,&stage.0,&format!("{:x}",Sha256::digest(&archive))).unwrap();
        assert_eq!(fs::read(stage.0.join("App.exe")).unwrap(),data);
    }
}
