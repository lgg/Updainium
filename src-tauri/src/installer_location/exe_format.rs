//! Conservative installer-family evidence. No executable is loaded or run.
use std::io::{self,Read,Seek,SeekFrom};
const PREFIX_LIMIT:u64=8*1024*1024;
const CRC_LIMIT:u64=512*1024*1024;
const INNO_MAGIC:[u8;12]=[b'r',b'D',b'l',b'P',b't',b'S',0xcd,0xe6,0xd7,0x7b,0x0b,0x2a];
const INNO_DATA:&[u8]=b"Inno Setup Setup Data (";
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum Family{Inno,Nsis}
fn u16_at(b:&[u8],i:usize)->Option<u16>{Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?))}
fn u32_at(b:&[u8],i:usize)->Option<u32>{Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?))}
fn u64_at(b:&[u8],i:usize)->Option<u64>{Some(u64::from_le_bytes(b.get(i..i.checked_add(8)?)?.try_into().ok()?))}
// Require a valid bounded PE section table, then find the end of on-disk sections.
fn pe_overlay(b:&[u8],length:u64)->Option<u64>{
    if b.get(..2)?!=b"MZ"{return None}
    let pe=u32_at(b,0x3c)? as usize;
    if pe<64||b.get(pe..pe.checked_add(4)?)?!=b"PE\0\0"{return None}
    let count=u16_at(b,pe+6)? as usize;
    let optional=u16_at(b,pe+20)? as usize;
    let characteristics=u16_at(b,pe+22)?;
    if count==0||count>96||characteristics&2==0||characteristics&0x2000!=0||optional<64{return None}
    let opt=pe.checked_add(24)?;
    if !matches!(u16_at(b,opt)?,0x10b|0x20b){return None}
    let sections=opt.checked_add(optional)?;
    let table_end=sections.checked_add(count.checked_mul(40)?)?;
    b.get(sections..table_end)?;
    let mut end=u32_at(b,opt+60)? as u64;
    if end<table_end as u64||end>length{return None}
    for i in 0..count{
        let at=sections+i*40;
        let size=u32_at(b,at+16)? as u64;
        let offset=u32_at(b,at+20)? as u64;
        if size!=0{
            if offset<(table_end as u64)||offset.checked_add(size)?>length{return None}
            end=end.max(offset+size);
        }
    }
    Some(end)
}
fn inno_table(b:&[u8],overlay:u64,length:u64)->Option<u64>{
    if b.get(..12)?!=INNO_MAGIC{return None}
    let (size,total,exe,uncompressed,setup,data)=match u32_at(b,12)?{
        1=>(44,u32_at(b,16)? as u64,u32_at(b,20)? as u64,u32_at(b,24)?,u32_at(b,32)? as u64,u32_at(b,36)? as u64),
        2=>(64,u64_at(b,16)?,u64_at(b,24)?,u32_at(b,32)?,u64_at(b,40)?,u64_at(b,48)?),
        _=>return None,
    };
    if crc32fast::hash(b.get(..size-4)?)!=u32_at(b,size-4)?||total>length||total<=overlay||uncompressed==0||
       exe<overlay||exe>=total||setup<overlay||setup.checked_add(64)?>total||
       (data!=0&&(data<overlay||data>=total)){return None}
    Some(setup)
}
fn valid_setup_marker(b:&[u8])->bool{
    let Some(rest)=b.strip_prefix(INNO_DATA)else{return false};
    let Some(end)=rest.iter().position(|v|*v==b')')else{return false};
    end>0&&end<=32&&rest[..end].iter().all(|v|v.is_ascii_digit()||*v==b'.')&&rest[..end].contains(&b'.')
}
fn nsis_end(b:&[u8],offset:u64,length:u64)->Option<u64>{
    let flags=u32_at(b,0)?;
    // No silent/uninstall/no-CRC variants. Force-CRC is compatible.
    if flags&!8!=0||u32_at(b,4)?!=0xdeadbeef||b.get(8..20)?!=b"NullsoftInst"{return None}
    let header=u32_at(b,20)?;
    let data=u32_at(b,24)? as u64;
    if header==0||header>64*1024*1024||data<36||data>CRC_LIMIT{return None}
    let end=offset.checked_add(data)?;
    (end<=length&&end<=CRC_LIMIT).then_some(end)
}
fn nsis_crc<R:Read+Seek>(f:&mut R,end:u64)->io::Result<bool>{
    f.seek(SeekFrom::Start(512))?;
    let mut remaining=end-512-4;
    let mut hash=crc32fast::Hasher::new();
    let mut buf=[0u8;65536];
    while remaining>0{
        let n=remaining.min(buf.len() as u64) as usize;
        f.read_exact(&mut buf[..n])?;
        hash.update(&buf[..n]);remaining-=n as u64;
    }
    let mut expected=[0u8;4];f.read_exact(&mut expected)?;
    Ok(hash.finalize()==u32::from_le_bytes(expected))
}
pub(super) fn validate_standalone<R:Read+Seek>(f:&mut R,arch:&str)->io::Result<()>{
    let invalid=|message:&str|io::Error::new(io::ErrorKind::InvalidData,message.to_owned());
    let length=f.seek(SeekFrom::End(0))?;
    f.seek(SeekFrom::Start(0))?;
    let mut prefix=vec![0;length.min(PREFIX_LIMIT) as usize];f.read_exact(&mut prefix)?;
    let overlay=pe_overlay(&prefix,length).ok_or_else(||invalid("Invalid or unsupported PE executable."))?;
    let pe=u32_at(&prefix,0x3c).ok_or_else(||invalid("Invalid PE header."))? as usize;
    let machine=u16_at(&prefix,pe+4).ok_or_else(||invalid("Missing PE architecture."))?;
    let magic=u16_at(&prefix,pe+24).ok_or_else(||invalid("Missing PE optional header."))?;
    let compatible=matches!((arch,machine,magic),("x86",0x14c,0x10b)|("x86_64",0x14c,0x10b)|("x86_64",0x8664,0x20b)|("aarch64",0xaa64,0x20b)|("aarch64",0x14c,0x10b));
    if !compatible{return Err(invalid("Executable architecture is not supported on this Updainium build."));}
    if detect(f)?.is_some(){return Err(invalid("Recognized setup executable is not a standalone portable application."));}
    // Unknown/corrupt installer structures must not be reinterpreted as portable.
    // These are structural signatures, not arbitrary name or publisher heuristics.
    // A large PE stub can place a setup overlay beyond the initial file prefix.
    // Probe the bounded beginning of the actual overlay, including a marker
    // crossing the end of the prefix, instead of treating it as absent.
    let overlay_bytes=read_overlay(f,overlay,length)?;
    if installer_marker(&prefix)||installer_marker(&overlay_bytes){
        return Err(invalid("Installer structure detected; use an installer rather than a standalone managed EXE."));
    }
    Ok(())
}
fn installer_marker(bytes:&[u8])->bool{
    bytes.windows(INNO_MAGIC.len()).any(|w|w==INNO_MAGIC)||
        bytes.windows(b"NullsoftInst".len()+4).any(|w|w.starts_with(&0xdeadbeefu32.to_le_bytes())&&w[4..]==b"NullsoftInst"[..])
}
fn read_overlay<R:Read+Seek>(f:&mut R,overlay:u64,length:u64)->io::Result<Vec<u8>>{
    // At most eight MiB beyond the section table's end. For files without
    // an overlay this is an empty, allocation-free probe.
    let mut bytes=vec![0;length.saturating_sub(overlay).min(PREFIX_LIMIT) as usize];
    f.seek(SeekFrom::Start(overlay))?;
    f.read_exact(&mut bytes)?;
    Ok(bytes)
}
pub(super) fn detect<R:Read+Seek>(f:&mut R)->io::Result<Option<Family>>{
    let length=f.seek(SeekFrom::End(0))?;
    f.seek(SeekFrom::Start(0))?;
    let mut prefix=vec![0;length.min(PREFIX_LIMIT) as usize];f.read_exact(&mut prefix)?;
    let Some(overlay)=pe_overlay(&prefix,length)else{return Ok(None)};
    if overlay>=length{return Ok(None)}
    let prefix_end=prefix.len().min(overlay as usize);
    let mut found_inno=0;
    for (i,w) in prefix[..prefix_end].windows(INNO_MAGIC.len()).enumerate(){
        if w!=INNO_MAGIC{continue}
        let Some(setup)=inno_table(&prefix[i..prefix_end],overlay,length)else{continue};
        f.seek(SeekFrom::Start(setup))?;
        let mut marker=[0u8;64];f.read_exact(&mut marker)?;
        if valid_setup_marker(&marker){found_inno+=1;if found_inno>1{return Ok(None)}}
    }
    // A standard NSIS stub probes the executable on 512-byte boundaries.
    let first=(overlay.max(512)+511)&!511;
    let overlay_bytes=read_overlay(f,overlay,length)?;
    let mut candidate=None;
    for at in (first..overlay+overlay_bytes.len() as u64).step_by(512){
        let bytes=&overlay_bytes[(at-overlay) as usize..];
        if u32_at(bytes,4)!=Some(0xdeadbeef)||bytes.get(8..20)!=Some(&b"NullsoftInst"[..]){continue}
        // Never reinterpret a second header after an unsupported/malformed first one.
        if candidate.is_some(){return Ok(None)}
        let Some(end)=nsis_end(bytes,at,length)else{return Ok(None)};
        candidate=Some(end);
    }
    let found_nsis=if let Some(end)=candidate{nsis_crc(f,end)?}else{false};
    Ok(match (found_inno,found_nsis){(1,false) if candidate.is_none()=>Some(Family::Inno),(0,true)=>Some(Family::Nsis),_=>None})
}
#[cfg(test)]
mod tests{
    use super::*;
    use std::io::Cursor;
    fn put32(b:&mut [u8],i:usize,v:u32){b[i..i+4].copy_from_slice(&v.to_le_bytes());}
    fn pe()->Vec<u8>{
        let mut b=vec![0;4096];b[..2].copy_from_slice(b"MZ");put32(&mut b,0x3c,64);
        b[64..68].copy_from_slice(b"PE\0\0");b[70]=1;b[84]=96;b[86]=2;
        b[88..90].copy_from_slice(&0x10bu16.to_le_bytes());put32(&mut b,88+60,512);
        put32(&mut b,184+16,512);put32(&mut b,184+20,512);b
    }
    #[test]fn inno_requires_checksummed_table_and_setup_data(){
        let mut b=pe();let at=600;
        b[at..at+12].copy_from_slice(&INNO_MAGIC);
        for (off,value) in [(12,1),(16,4096),(20,1100),(24,123),(32,2048),(36,3000)]{put32(&mut b,at+off,value)}
        let crc=crc32fast::hash(&b[at..at+40]);put32(&mut b,at+40,crc);
        let marker=b"Inno Setup Setup Data (6.4.3)";b[2048..2048+marker.len()].copy_from_slice(marker);
        assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),Some(Family::Inno));
        b[at+20]^=1;assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),None);
        b[at+20]^=1;b[2048]=0;assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),None);
    }
    #[test]fn nsis_requires_overlay_alignment_flags_bounds_and_crc(){
        let mut b=pe();let at=1024;
        put32(&mut b,at+4,0xdeadbeef);b[at+8..at+20].copy_from_slice(b"NullsoftInst");
        put32(&mut b,at+20,100);put32(&mut b,at+24,1024);
        let crc=crc32fast::hash(&b[512..2044]);put32(&mut b,2044,crc);
        assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),Some(Family::Nsis));
        b[2044]^=1;assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),None);b[2044]^=1;
        b[at]=1;assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),None);
        b[at]=2;assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),None);
        b[at]=0;put32(&mut b,at+24,u32::MAX);assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),None);
    }
    #[test]fn standalone_pe_checks_machine_and_rejects_installer(){
        let mut b=pe();b[68..70].copy_from_slice(&0x14cu16.to_le_bytes());
        assert!(validate_standalone(&mut Cursor::new(&b),"x86_64").is_ok());
        assert!(validate_standalone(&mut Cursor::new(&b),"unknown").is_err());
        assert!(validate_standalone(&mut Cursor::new(b"MZ"),"x86_64").is_err());
        let at=1024;put32(&mut b,at+4,0xdeadbeef);b[at+8..at+20].copy_from_slice(b"NullsoftInst");put32(&mut b,at+20,100);put32(&mut b,at+24,1024);let crc=crc32fast::hash(&b[512..2044]);put32(&mut b,2044,crc);
        assert!(validate_standalone(&mut Cursor::new(&b),"x86_64").is_err());
        b[2044]^=1;assert!(validate_standalone(&mut Cursor::new(&b),"x86_64").is_err());
    }
    #[test]fn setup_overlay_after_large_pe_stub_is_not_mistaken_for_portable(){
        let mut b=pe();b[68..70].copy_from_slice(&0x14cu16.to_le_bytes());
        let at=PREFIX_LIMIT as usize+512;
        b.resize(at+1024,0);
        put32(&mut b,184+16,(at-512) as u32);
        put32(&mut b,at+4,0xdeadbeef);
        b[at+8..at+20].copy_from_slice(b"NullsoftInst");
        put32(&mut b,at+20,100);put32(&mut b,at+24,1024);
        let crc=crc32fast::hash(&b[512..at+1020]);put32(&mut b,at+1020,crc);
        assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),Some(Family::Nsis));
        assert!(validate_standalone(&mut Cursor::new(&b),"x86_64").is_err());
        b[at+1020]^=1;
        assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),None);
        assert!(validate_standalone(&mut Cursor::new(&b),"x86_64").is_err());
        // A genuinely large executable without setup evidence is still supported.
        b.truncate(at);
        assert!(validate_standalone(&mut Cursor::new(&b),"x86_64").is_ok());
    }
    #[test]fn bare_signature_or_truncated_pe_is_not_evidence(){
        assert_eq!(detect(&mut Cursor::new(INNO_MAGIC)).unwrap(),None);
        assert_eq!(detect(&mut Cursor::new(b"MZ")).unwrap(),None);
        let mut b=pe();b[86]=0;assert_eq!(detect(&mut Cursor::new(&b)).unwrap(),None);
    }
}
