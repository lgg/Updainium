//! Per-executable compile-time identity in a dedicated PE section.
//! The packager and self-updater inspect it without executing either binary.
pub(super) const fn copy_bytes<const N:usize>(bytes:&[u8])->[u8;N]{
    let mut out=[0;N];let mut i=0;
    while i<N{out[i]=bytes[i];i+=1;}
    out
}
macro_rules! embed_identity {
    ($role:literal)=>{
        const IDENTITY_BYTES:&[u8]=concat!("UPDAINIUM-BINARY-V1|",$role,"|",env!("CARGO_PKG_VERSION"),"|END\0").as_bytes();
        #[used]
        #[link_section=".updid"]
        static BINARY_IDENTITY:[u8;IDENTITY_BYTES.len()]=binary_identity::copy_bytes(IDENTITY_BYTES);
    }
}
pub(super) use embed_identity;
