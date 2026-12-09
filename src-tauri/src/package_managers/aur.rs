use super::*;
// Foreign packages in pacman's database are not proof of AUR provenance.
pub const ADAPTER:Adapter=Adapter{id:"aur",name:"AUR helper",os:"linux",executables:&["paru","yay"],inventory:None,search:None,observe:None,update_check:None,mutation:None};
