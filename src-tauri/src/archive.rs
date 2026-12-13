//! ZIP extraction into an empty transaction staging directory. Never applies archive
//! links or special-file metadata to the filesystem. Unix managed packages may opt into
//! owner-only executable permission; other archive permissions are never applied.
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
// The encoded package may include headers and compression overhead beyond the output budget.
const MAX_ZIP_ARCHIVE_BYTES: u64 = 9 * 1024 * 1024 * 1024;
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
        name.to_ascii_lowercase().starts_with(".updainium-") {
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
    if path.len()>4096 || components.len() > MAX_PATH_DEPTH || !components.iter().all(|part| valid_component(part)) {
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
                if self.nodes.len()>=MAX_ENTRIES{return Err(failure("Archive path-node limit exceeded."));}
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

// Cap actual central-directory records and bytes before the ZIP library can
// reserve parser metadata from an untrusted EOCD count. Keep the admitted
// metadata immutable across parser construction (including concurrent file changes).
const MAX_CENTRAL_BYTES:u64=64*1024*1024;
const MAX_ZIP64_RECORD:u64=65536;
fn zip_u16(bytes:&[u8],offset:usize)->u16{u16::from_le_bytes(bytes[offset..offset+2].try_into().unwrap())}
fn zip_u32(bytes:&[u8],offset:usize)->u32{u32::from_le_bytes(bytes[offset..offset+4].try_into().unwrap())}
fn zip_u64(bytes:&[u8],offset:usize)->u64{u64::from_le_bytes(bytes[offset..offset+8].try_into().unwrap())}
struct ZipAdmission<R,F>{reader:R,metadata:Vec<u8>,start:u64,len:u64,pos:u64,raw_pos:u64,count:usize,check:F}
impl<R:Read+Seek,F:Fn()->io::Result<()>> Read for ZipAdmission<R,F>{
    fn read(&mut self,out:&mut [u8])->io::Result<usize>{
        (self.check)()?;
        if self.pos>=self.len||out.is_empty(){return Ok(0);}
        if self.pos>=self.start{
            let offset=(self.pos-self.start) as usize;
            let n=out.len().min(self.metadata.len()-offset);
            out[..n].copy_from_slice(&self.metadata[offset..offset+n]);self.pos+=n as u64;return Ok(n);
        }
        let count=(self.start-self.pos).min(out.len() as u64) as usize;
        if self.raw_pos!=self.pos{self.raw_pos=self.reader.seek(SeekFrom::Start(self.pos))?;}
        let n=self.reader.read(&mut out[..count])?;
        self.pos+=n as u64;self.raw_pos+=n as u64;Ok(n)
    }
}
impl<R:Read+Seek,F:Fn()->io::Result<()>> Seek for ZipAdmission<R,F>{
    fn seek(&mut self,position:SeekFrom)->io::Result<u64>{
        (self.check)()?;
        let pos=match position{SeekFrom::Start(v)=>i128::from(v),SeekFrom::Current(v)=>i128::from(self.pos)+i128::from(v),SeekFrom::End(v)=>i128::from(self.len)+i128::from(v)};
        self.pos=u64::try_from(pos).map_err(|_|failure("Invalid ZIP seek."))?;Ok(self.pos)
    }
}
fn admit_zip<R:Read+Seek,F:Fn()->io::Result<()>>(mut reader:R,max_entries:usize,check:F)->io::Result<ZipAdmission<R,F>>{
    check()?;
    let len=reader.seek(SeekFrom::End(0))?;
    if !(22..=MAX_ZIP_ARCHIVE_BYTES).contains(&len){return Err(failure("Invalid ZIP archive length."));}
    let tail_len=len.min(65535+22) as usize;
    let tail_start=len-tail_len as u64;
    let mut tail=vec![0;tail_len];reader.seek(SeekFrom::Start(tail_start))?;reader.read_exact(&mut tail)?;
    let mut candidates=(0..=tail_len-22).rev().filter(|&i|tail[i..i+4]==[0x50,0x4b,0x05,0x06]&&i+22+zip_u16(&tail,i+20) as usize==tail_len);
    let at=candidates.next().ok_or_else(||failure("ZIP end record is missing or malformed."))?;
    if candidates.next().is_some(){return Err(failure("Ambiguous ZIP end record."));}
    let eocd=tail_start+at as u64;
    let end=&tail[at..];
    if zip_u16(end,4)!=0||zip_u16(end,6)!=0||zip_u16(end,8)!=zip_u16(end,10){return Err(failure("Split or inconsistent ZIP archive."));}
    let count32=zip_u16(end,10) as u64;let size32=zip_u32(end,12) as u64;let offset32=zip_u32(end,16) as u64;
    let mut locator=[0u8;20];
    let has_zip64=if eocd>=20{reader.seek(SeekFrom::Start(eocd-20))?;reader.read_exact(&mut locator)?;zip_u32(&locator,0)==0x07064b50}else{false};
    let (count,size,start,central_end)=if has_zip64{
        if zip_u32(&locator,4)!=0||zip_u32(&locator,16)!=1{return Err(failure("Split ZIP64 archive."));}
        let record_offset=zip_u64(&locator,8);
        if record_offset.checked_add(56).is_none_or(|v|v>eocd-20){return Err(failure("Invalid ZIP64 end offset."));}
        let mut record=[0u8;56];reader.seek(SeekFrom::Start(record_offset))?;reader.read_exact(&mut record)?;
        let record_size=zip_u64(&record,4);
        if zip_u32(&record,0)!=0x06064b50||!(44..=MAX_ZIP64_RECORD).contains(&record_size)||
            record_offset.checked_add(12).and_then(|v|v.checked_add(record_size))!=Some(eocd-20)||
            zip_u32(&record,16)!=0||zip_u32(&record,20)!=0||zip_u64(&record,24)!=zip_u64(&record,32){return Err(failure("Invalid or inconsistent ZIP64 end record."));}
        let count=zip_u64(&record,32);let size=zip_u64(&record,40);let start=zip_u64(&record,48);
        if count32!=u16::MAX as u64&&count32!=count||size32!=u32::MAX as u64&&size32!=size||offset32!=u32::MAX as u64&&offset32!=start{return Err(failure("ZIP and ZIP64 directory metadata disagree."));}
        (count,size,start,record_offset)
    }else{
        if count32==u16::MAX as u64||size32==u32::MAX as u64||offset32==u32::MAX as u64{return Err(failure("Missing required ZIP64 end record."));}
        (count32,size32,offset32,eocd)
    };
    if count==0||count>max_entries as u64||count>MAX_ENTRIES as u64||size>MAX_CENTRAL_BYTES||
        count.checked_mul(46).is_none_or(|n|n>size)||start.checked_add(size)!=Some(central_end){
        return Err(failure("ZIP central-directory count, range or metadata budget exceeded."));
    }
    let metadata_len=len.checked_sub(start).filter(|v|*v<=MAX_CENTRAL_BYTES+MAX_ZIP64_RECORD+65535+100).ok_or_else(||failure("ZIP metadata budget exceeded."))? as usize;
    let mut metadata=vec![0;metadata_len];reader.seek(SeekFrom::Start(start))?;
    for chunk in metadata.chunks_mut(65536){check()?;reader.read_exact(chunk)?;}
    let snapshot_end=(eocd-start) as usize;
    if metadata.get(snapshot_end..)!=Some(end){return Err(failure("ZIP end record changed during admission."));}
    if has_zip64{
        let locator_offset=(eocd-20-start) as usize;
        if metadata.get(locator_offset..locator_offset+20)!=Some(&locator[..]){return Err(failure("ZIP64 locator changed during admission."));}
        let record_offset=(central_end-start) as usize;
        let record=&metadata[record_offset..record_offset+56];
        if zip_u32(record,0)!=0x06064b50||zip_u64(record,32)!=count||zip_u64(record,24)!=count||
            zip_u64(record,40)!=size||zip_u64(record,48)!=start||zip_u32(record,16)!=0||zip_u32(record,20)!=0||
            central_end.checked_add(12).and_then(|v|v.checked_add(zip_u64(record,4)))!=Some(eocd-20){return Err(failure("ZIP64 end record changed during admission."));}
    }
    // Count actual central headers, not only the untrusted declaration.
    let central=&metadata[..size as usize];let mut cursor=0usize;let mut actual=0usize;
    while cursor<central.len(){
        check()?;
        if actual>=max_entries||actual>=MAX_ENTRIES||central.len()-cursor<46{return Err(failure("ZIP central-directory entry budget exceeded."));}
        let header=&central[cursor..cursor+46];
        if zip_u32(header,0)!=0x02014b50{return Err(failure("Unexpected ZIP central-directory record."));}
        let name=zip_u16(header,28) as usize;let extra=zip_u16(header,30) as usize;let comment=zip_u16(header,32) as usize;
        if name==0||name>4096||!matches!(zip_u16(header,34),0|u16::MAX){return Err(failure("Invalid ZIP central-directory entry."));}
        cursor=cursor.checked_add(46+name+extra+comment).filter(|v|*v<=central.len()).ok_or_else(||failure("Truncated ZIP central-directory entry."))?;
        actual+=1;
        if actual>count as usize{return Err(failure("ZIP central-directory count disagrees with actual records."));}
    }
    if actual!=count as usize{return Err(failure("ZIP central-directory count disagrees with actual records."));}
    check()?;
    Ok(ZipAdmission{reader,metadata,start,len,pos:0,raw_pos:len,count:actual,check})
}

#[cfg(test)]
fn extract_into<R:Read+Seek>(reader:R,stage:&Path,max_entries:usize,limit:u64)->io::Result<()>{extract_into_control(reader,stage,max_entries,limit,&||Ok(()),false)}
fn extract_into_control<R: Read + Seek>(reader: R, stage: &Path, max_entries: usize, limit: u64, check:&impl Fn()->io::Result<()>, unix_exec:bool) -> io::Result<()> {
    check()?;
    check_stage(stage)?;
    let admitted=admit_zip(reader,max_entries,check)?;
    let count=admitted.count;
    let mut zip = ZipArchive::new(admitted).map_err(|e| failure(format!("Invalid ZIP archive: {e}")))?;
    if zip.len()!=count { return Err(failure("ZIP parser count differs from admitted directory.")); }
    if zip.has_duplicate_names() { return Err(failure("Duplicate ZIP path.")); }
    zip.validate_header_consistency().map_err(|e| failure(format!("Invalid ZIP headers: {e}")))?;
    let mut paths = Paths::default();
    let mut total = 0u64;
    let mut regular_files=0usize;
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
        if unix_exec&&name.contains('\\'){return Err(failure("Backslashes are not valid Unix package separators."));}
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
        drop(output);
        #[cfg(unix)] if unix_exec&&!directory { set_unix_mode(&target, (attrs>>16)&0o111!=0)?; }
        if !directory { OpenOptions::new().write(true).open(&target)?.sync_all()?; regular_files+=1; }
    }
    if regular_files==0{return Err(failure("ZIP contains no regular files."));}
    Ok(())
}

fn verify_archive_bytes(reader: &mut impl Read, expected_length: u64, limit: u64, expected_hash: &str, check: &impl Fn() -> io::Result<()>) -> io::Result<()> {
    if expected_length == 0 || expected_length > limit {
        return Err(failure("ZIP archive is empty or exceeds the encoded size limit."));
    }
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut bytes = 0u64;
    loop {
        check()?;
        let count = reader.read(&mut buffer)?;
        if count == 0 { break; }
        bytes += count as u64;
        if bytes > expected_length || bytes > limit {
            return Err(failure("ZIP archive changed during verification or exceeds the encoded size limit."));
        }
        digest.update(&buffer[..count]);
    }
    if bytes != expected_length || !format!("{:x}", digest.finalize()).eq_ignore_ascii_case(expected_hash) {
        return Err(failure("Downloaded ZIP checksum or length changed."));
    }
    Ok(())
}

pub fn extract_verified(archive: &Path, stage: &Path, expected_hash: &str) -> io::Result<()> {extract_verified_control(archive,stage,expected_hash,&||Ok(()))}
pub(crate) fn extract_verified_control(archive: &Path, stage: &Path, expected_hash: &str, check:&impl Fn()->io::Result<()>) -> io::Result<()> {
    check()?;
    if expected_hash.len() != 64 || !expected_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(failure("Invalid ZIP checksum."));
    }
    // The common opener rejects non-regular files and reparse points and,
    // on Windows, denies writers/deletion for the entire verified extraction.
    let file: File = crate::open_regular_file(archive).map_err(failure)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() { return Err(failure("ZIP archive is not a regular file.")); }
    let length = metadata.len();
    let mut reader = BufReader::new(file);
    verify_archive_bytes(&mut reader, length, MAX_ZIP_ARCHIVE_BYTES, expected_hash, check)?;
    reader.seek(SeekFrom::Start(0))?;
    extract_into_control(&mut reader, stage, MAX_ENTRIES, MAX_BYTES,check,false)?;
    // Windows denies concurrent writers through the open handle. Other platforms
    // must recheck the same handle before publishing the extracted transaction.
    #[cfg(not(windows))]
    {
        reader.seek(SeekFrom::Start(0))?;
        verify_archive_bytes(&mut reader, length, MAX_ZIP_ARCHIVE_BYTES, expected_hash, check)?;
    }
    Ok(())
}

#[cfg(unix)]
fn set_unix_mode(path:&Path,executable:bool)->io::Result<()>{
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path,fs::Permissions::from_mode(if executable{0o700}else{0o600}))
}
#[cfg(unix)]
fn tar_text(raw:&[u8])->io::Result<&str>{
    let end=raw.iter().position(|b|*b==0).unwrap_or(raw.len());
    if raw[end..].iter().any(|b|*b!=0){return Err(failure("Invalid TAR text padding."));}
    std::str::from_utf8(&raw[..end]).map_err(|_|failure("Non-UTF-8 TAR name."))
}
#[cfg(unix)]
fn tar_octal(raw:&[u8])->io::Result<u64>{
    let text=std::str::from_utf8(raw).map_err(|_|failure("Invalid TAR numeric field."))?.trim_matches([' ','\0']);
    if text.is_empty(){return Ok(0);}
    if !text.bytes().all(|b|matches!(b,b'0'..=b'7')){return Err(failure("Unsupported TAR numeric encoding."));}
    u64::from_str_radix(text,8).map_err(|_|failure("TAR numeric field overflow."))
}
#[cfg(unix)]
fn extract_tar<R:Read>(mut reader:R,stage:&Path,check:&impl Fn()->io::Result<()>)->io::Result<()>{
    check_stage(stage)?;
    let mut paths=Paths::default();let mut total=0u64;let mut count=0usize;let mut regular_files=0usize;
    loop{
        check()?;
        let mut h=[0u8;512];reader.read_exact(&mut h)?;
        if h.iter().all(|b|*b==0){
            reader.read_exact(&mut h)?;
            if h.iter().any(|b|*b!=0){return Err(failure("Invalid TAR end marker."));}
            let mut trailer=0usize;
            loop{check()?;let n=reader.read(&mut h)?;if n==0{break;}trailer+=n;if trailer>1024*1024||h[..n].iter().any(|b|*b!=0){return Err(failure("Unexpected TAR trailer."));}}
            return if regular_files==0{Err(failure("TAR contains no regular files."))}else{Ok(())};
        }
        count+=1;if count>MAX_ENTRIES{return Err(failure("TAR entry budget exceeded."));}
        let checksum=h.iter().enumerate().map(|(i,b)|if (148..156).contains(&i){32}else{*b as u64}).sum::<u64>();
        if tar_octal(&h[148..156])?!=checksum||!matches!(&h[257..263],b"ustar\0"|b"ustar "){return Err(failure("Unsupported or damaged TAR header."));}
        let gnu=&h[257..263]==b"ustar ";
        let name=tar_text(&h[..100])?;
        let prefix=if gnu{""}else{tar_text(&h[345..500])?};
        let name=if prefix.is_empty(){name.to_owned()}else{format!("{prefix}/{name}")};
        let name=name.strip_prefix("./").unwrap_or(&name);
        let mode=tar_octal(&h[100..108])?;
        let size=tar_octal(&h[124..136])?;
        let directory=h[156]==b'5';
        if !matches!(h[156],0|b'0'|b'5')||h[157..257].iter().any(|b|*b!=0)||name.contains('\\')||size>MAX_BYTES.saturating_sub(total)||(directory&&size!=0){return Err(failure("TAR links, extensions, special files and oversized entries are unsupported."));}
        if directory&&(name.is_empty()||name=="."){continue;}
        let components=parts(name,directory)?;
        let target=paths.create(stage,&components,directory)?;
        if !directory{
            let mut output=OpenOptions::new().write(true).create_new(true).open(&target)?;
            let mut remaining=size;let mut buffer=[0u8;65536];
            while remaining>0{
                check()?;let n=remaining.min(buffer.len() as u64) as usize;reader.read_exact(&mut buffer[..n])?;
                output.write_all(&buffer[..n])?;remaining-=n as u64;
            }
            output.sync_all()?;drop(output);set_unix_mode(&target,mode&0o111!=0)?;
            total+=size;regular_files+=1;
            let padding=((512-size%512)%512) as usize;
            reader.read_exact(&mut h[..padding])?;
            if h[..padding].iter().any(|b|*b!=0){return Err(failure("Invalid TAR entry padding."));}
        }
    }
}
#[cfg(unix)]
pub(crate) fn extract_unix_verified(archive:&Path,stage:&Path,expected_hash:&str,format:&str,check:&impl Fn()->io::Result<()>)->io::Result<()>{
    check()?;
    if expected_hash.len()!=64||!expected_hash.bytes().all(|b|b.is_ascii_hexdigit()){return Err(failure("Invalid archive checksum."));}
    let metadata=fs::symlink_metadata(archive)?;
    if !metadata.is_file()||metadata.file_type().is_symlink()||metadata.len()>MAX_BYTES{return Err(failure("Unsafe or oversized archive."));}
    let mut reader=BufReader::new(crate::open_regular_file(archive).map_err(failure)?);
    let mut sha=Sha256::new();let mut buffer=[0u8;65536];let mut bytes=0u64;
    loop{check()?;let n=reader.read(&mut buffer)?;if n==0{break;}bytes+=n as u64;if bytes>MAX_BYTES||bytes>metadata.len(){return Err(failure("Archive changed during verification."));}sha.update(&buffer[..n]);}
    if bytes!=metadata.len()||!format!("{:x}",sha.finalize()).eq_ignore_ascii_case(expected_hash){return Err(failure("Archive checksum mismatch."));}
    reader.seek(SeekFrom::Start(0))?;
    match format{
        "zip"=>extract_into_control(&mut reader,stage,MAX_ENTRIES,MAX_BYTES,check,true)?,
        "tar.gz"=>extract_tar(flate2::read::MultiGzDecoder::new(&mut reader),stage,check)?,
        _=>return Err(failure("Unsupported Unix archive format.")),
    }
    // A second digest of the same handle detects mutation during decompression.
    reader.seek(SeekFrom::Start(0))?;let mut sha=Sha256::new();let mut reread=0u64;
    loop{check()?;let n=reader.read(&mut buffer)?;if n==0{break;}reread+=n as u64;if reread>bytes{return Err(failure("Archive changed during extraction."));}sha.update(&buffer[..n]);}
    if reread!=bytes||!format!("{:x}",sha.finalize()).eq_ignore_ascii_case(expected_hash){return Err(failure("Archive changed during extraction."));}
    Ok(())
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
    fn preadmission_checks_actual_counts_ranges_zip64_and_cancellation(){
        let data=vec![7u8];let crc=crc32fast::hash(&data);
        let ordinary=fixture(&[("App.exe",0,0,0,data.clone(),1,crc),("Helper.exe",0,0,0,data.clone(),1,crc)]);
        let end=ordinary.len()-22;
        assert_eq!(admit_zip(Cursor::new(ordinary.clone()),2,||Ok(())).unwrap().count,2);
        assert!(admit_zip(Cursor::new(ordinary.clone()),1,||Ok(())).is_err());
        for declared in [1u16,3,65534]{
            let mut bad=ordinary.clone();bad[end+8..end+10].copy_from_slice(&declared.to_le_bytes());bad[end+10..end+12].copy_from_slice(&declared.to_le_bytes());
            assert!(admit_zip(Cursor::new(bad),100000,||Ok(())).is_err());
        }
        let mut bad=ordinary.clone();bad[end+12..end+16].copy_from_slice(&((MAX_CENTRAL_BYTES+1) as u32).to_le_bytes());
        assert!(admit_zip(Cursor::new(bad),100000,||Ok(())).is_err());
        let offset=zip_u32(&ordinary[end..],16) as u64;let size=zip_u32(&ordinary[end..],12) as u64;
        let mut zip64=ordinary[..end].to_vec();let record_offset=zip64.len() as u64;
        u32le(&mut zip64,0x06064b50);zip64.extend(44u64.to_le_bytes());u16le(&mut zip64,45);u16le(&mut zip64,45);
        u32le(&mut zip64,0);u32le(&mut zip64,0);zip64.extend(2u64.to_le_bytes());zip64.extend(2u64.to_le_bytes());zip64.extend(size.to_le_bytes());zip64.extend(offset.to_le_bytes());
        u32le(&mut zip64,0x07064b50);u32le(&mut zip64,0);zip64.extend(record_offset.to_le_bytes());u32le(&mut zip64,1);
        u32le(&mut zip64,0x06054b50);for field in [0,0,u16::MAX,u16::MAX]{u16le(&mut zip64,field);}
        u32le(&mut zip64,u32::MAX);u32le(&mut zip64,u32::MAX);u16le(&mut zip64,0);
        assert_eq!(admit_zip(Cursor::new(zip64.clone()),2,||Ok(())).unwrap().count,2);
        let stage=Stage::new();extract_into(Cursor::new(zip64.clone()),&stage.0,2,100).unwrap();
        assert_eq!(fs::read(stage.0.join("App.exe")).unwrap(),data);
        zip64[record_offset as usize+32..record_offset as usize+40].copy_from_slice(&3u64.to_le_bytes());
        assert!(admit_zip(Cursor::new(zip64),100,||Ok(())).is_err());
        let checks=std::cell::Cell::new(0);
        assert!(admit_zip(Cursor::new(ordinary),2,||{checks.set(checks.get()+1);if checks.get()>=3{Err(failure("Cancelled"))}else{Ok(())}}).is_err());
    }
    #[test]
    fn directory_only_zip_is_not_a_package() {
        let stage=Stage::new();
        let zip=fixture(&[("folder/",0,0,0x10,vec![],0,0)]);
        assert!(extract_into(std::io::Cursor::new(zip),&stage.0,10,1024).is_err());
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
    fn encoded_archive_budget_and_exact_length_are_enforced() {
        let bytes = b"encoded archive";
        let digest = format!("{:x}", Sha256::digest(bytes));
        let n = bytes.len() as u64;
        assert!(verify_archive_bytes(&mut &bytes[..], n, n, &digest, &|| Ok(())).is_ok());
        assert!(verify_archive_bytes(&mut &bytes[..], n, n - 1, &digest, &|| Ok(())).is_err());
        assert!(verify_archive_bytes(&mut &bytes[..], n - 1, n, &digest, &|| Ok(())).is_err());
        assert!(verify_archive_bytes(&mut &bytes[..], n + 1, n + 1, &digest, &|| Ok(())).is_err());
        assert!(verify_archive_bytes(&mut &bytes[..], n, n, &"0".repeat(64), &|| Ok(())).is_err());
        assert!(verify_archive_bytes(&mut &bytes[..], n, n, &digest, &|| Err(failure("Cancelled"))).is_err());
        let stage = Stage::new();
        assert!(extract_into(Cursor::new(fixture(&[])), &stage.0, 100, 100).is_err());
        assert!(fs::read_dir(&stage.0).unwrap().next().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn verified_archive_rejects_symbolic_link_input(){
        let files=Stage::new();let stage=Stage::new();
        let data=fixture(&[("App.exe",0,0,0,vec![1],1,crc32fast::hash(&[1]))]);
        let archive=files.0.join("original.zip");let alias=files.0.join("alias.zip");
        fs::write(&archive,&data).unwrap();std::os::unix::fs::symlink(&archive,&alias).unwrap();
        let digest=format!("{:x}",Sha256::digest(&data));
        assert!(extract_verified(&alias,&stage.0,&digest).is_err());
        assert!(fs::read_dir(&stage.0).unwrap().next().is_none());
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

#[cfg(all(test,unix))]
mod unix_tests{
    use super::*;
    fn header(name:&str,kind:u8,size:usize,mode:u32)->[u8;512]{
        let mut h=[0u8;512];h[..name.len()].copy_from_slice(name.as_bytes());h[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());h[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());h[148..156].fill(b' ');h[156]=kind;h[257..263].copy_from_slice(b"ustar\0");h[263..265].copy_from_slice(b"00");
        let sum=h.iter().map(|b|*b as u32).sum::<u32>();h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());h
    }
    #[test]fn tar_extracts_owner_executable_without_special_permissions(){
        use std::os::unix::fs::PermissionsExt;
        let stage=std::env::temp_dir().join(format!("updainium-tar-test-{}",std::process::id()));fs::create_dir(&stage).unwrap();
        let stage=stage.canonicalize().unwrap();let mut tar=header("app",b'0',3,0o4755).to_vec();tar.extend(b"abc");tar.resize(1024,0);tar.resize(2048,0);
        let result=extract_tar(&tar[..],&stage,&||Ok(()));
        assert!(result.is_ok());assert_eq!(fs::read(stage.join("app")).unwrap(),b"abc");assert_eq!(fs::metadata(stage.join("app")).unwrap().permissions().mode()&0o7777,0o700);
        fs::remove_dir_all(stage).unwrap();
    }
    #[test]fn tar_root_only_is_not_a_package(){
        let stage=std::env::temp_dir().join(format!("updainium-tar-empty-test-{}",std::process::id()));fs::create_dir(&stage).unwrap();
        let stage=stage.canonicalize().unwrap();let mut tar=header("./",b'5',0,0o755).to_vec();tar.resize(1536,0);
        let result=extract_tar(&tar[..],&stage,&||Ok(()));fs::remove_dir_all(stage).unwrap();assert!(result.is_err());
    }
    #[test]fn tar_numeric_and_link_headers_are_restricted(){assert!(tar_octal(b"0000009\0").is_err());assert!(tar_octal(b"\x80000000").is_err());assert_eq!(tar_octal(b"0000755\0").unwrap(),0o755);}
}
