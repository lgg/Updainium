//! Bounded independent PE architecture and embedded build identity evidence.
use std::io::{Read,Seek,SeekFrom};
fn u16le(b:&[u8],i:usize)->u16{u16::from_le_bytes([b[i],b[i+1]])}
fn u32le(b:&[u8],i:usize)->u32{u32::from_le_bytes(b[i..i+4].try_into().unwrap())}
fn invalid()->String{"Invalid or mismatched portable binary identity.".into()}
pub(crate) fn require_identity(file:&mut (impl Read+Seek),machine:u16,version:&str,role:&str)->Result<(),String>{
    let len=file.seek(SeekFrom::End(0)).map_err(|_|invalid())?;
    if !(64..=2*1024*1024*1024).contains(&len){return Err(invalid());}
    file.seek(SeekFrom::Start(0)).map_err(|_|invalid())?;
    let mut dos=[0;64];file.read_exact(&mut dos).map_err(|_|invalid())?;
    let pe=u32le(&dos,60) as u64;
    if &dos[..2]!=b"MZ"||!(64..=1024*1024).contains(&pe)||pe+26>len{return Err(invalid());}
    file.seek(SeekFrom::Start(pe)).map_err(|_|invalid())?;
    let mut header=[0;26];file.read_exact(&mut header).map_err(|_|invalid())?;
    let sections=u16le(&header,6) as u64;let optional=u16le(&header,20) as u64;
    if &header[..4]!=b"PE\0\0"||u16le(&header,4)!=machine||u16le(&header,24)!=0x20b||
        !(1..=96).contains(&sections)||!(112..=4096).contains(&optional){return Err(invalid());}
    let table=pe+24+optional;
    let end=table+40*sections;if end>len{return Err(invalid());}
    let expected=format!("UPDAINIUM-BINARY-V1|{role}|{version}|END\0");
    let mut found=false;
    for i in 0..sections{
        file.seek(SeekFrom::Start(table+40*i)).map_err(|_|invalid())?;
        let mut section=[0;40];file.read_exact(&mut section).map_err(|_|invalid())?;
        if &section[..8]!=b".updid\0\0"{continue;}
        let virtual_size=u32le(&section,8) as usize;
        let size=u32le(&section,16) as u64;
        let start=u32le(&section,20) as u64;
        if found||virtual_size!=expected.len()||size<virtual_size as u64||size>4096||start<end||start+size>len{return Err(invalid());}
        let mut bytes=vec![0;size as usize];
        file.seek(SeekFrom::Start(start)).map_err(|_|invalid())?;file.read_exact(&mut bytes).map_err(|_|invalid())?;
        if &bytes[..virtual_size]!=expected.as_bytes()||bytes[virtual_size..].iter().any(|v|*v!=0){return Err(invalid());}
        found=true;
    }
    if !found{return Err(invalid());}Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;use std::io::Cursor;
    fn fixture(role:&str,version:&str,machine:u16)->Vec<u8>{
        let mut bytes=vec![0;1024];bytes[..2].copy_from_slice(b"MZ");bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
        let h=64;bytes[h..h+4].copy_from_slice(b"PE\0\0");bytes[h+4..h+6].copy_from_slice(&machine.to_le_bytes());
        bytes[h+6..h+8].copy_from_slice(&1u16.to_le_bytes());bytes[h+20..h+22].copy_from_slice(&240u16.to_le_bytes());bytes[h+24..h+26].copy_from_slice(&0x20bu16.to_le_bytes());
        let s=h+24+240;bytes[s..s+8].copy_from_slice(b".updid\0\0");let value=format!("UPDAINIUM-BINARY-V1|{role}|{version}|END\0");
        bytes[s+8..s+12].copy_from_slice(&(value.len() as u32).to_le_bytes());bytes[s+16..s+20].copy_from_slice(&512u32.to_le_bytes());bytes[s+20..s+24].copy_from_slice(&512u32.to_le_bytes());bytes[512..512+value.len()].copy_from_slice(value.as_bytes());bytes
    }
    #[test]fn refuses_wrong_role_version_architecture_and_missing_or_duplicate_identity(){
        let good=fixture("gui","2.0.4",0x8664);
        assert!(require_identity(&mut Cursor::new(good.clone()),0x8664,"2.0.4","gui").is_ok());
        for (machine,version,role) in [(0xaa64,"2.0.4","gui"),(0x8664,"2.0.3","gui"),(0x8664,"2.0.4","cli")]{
            assert!(require_identity(&mut Cursor::new(good.clone()),machine,version,role).is_err());
        }
        let mut missing=good.clone();missing[328]=0;
        assert!(require_identity(&mut Cursor::new(missing),0x8664,"2.0.4","gui").is_err());
        let mut duplicate=good.clone();duplicate[70..72].copy_from_slice(&2u16.to_le_bytes());duplicate.copy_within(328..368,368);
        assert!(require_identity(&mut Cursor::new(duplicate),0x8664,"2.0.4","gui").is_err());
        let mut tampered=good;tampered[1000]=1;
        assert!(require_identity(&mut Cursor::new(tampered),0x8664,"2.0.4","gui").is_err());
    }
}
