//! Installed-only projection of Lutris's documented local pga.db schema.
//! No launcher, configuration scripts, account queries or game execution.
use super::{Candidate,Scan,local_directory,valid_text,checked_relative_file,validate_file_mount};
use serde::Deserialize;
use std::{fs,path::{Path,PathBuf}};
const MAX_DATABASE:u64=32*1024*1024;
const SCRIPT:&str=r#"
import json, pathlib, sqlite3, sys, time
p = pathlib.Path(sys.argv[1])
db = sqlite3.connect(p.as_uri() + '?mode=ro&immutable=1', uri=True, timeout=0.25)
try:
    db.execute('PRAGMA query_only=ON')
    db.execute('PRAGMA trusted_schema=OFF')
    if not hasattr(db, 'setlimit'):
        raise ValueError('SQLite runtime limit API unavailable')
    db.setlimit(sqlite3.SQLITE_LIMIT_LENGTH, 32768)
    db.setlimit(sqlite3.SQLITE_LIMIT_COLUMN, 128)
    deadline = time.monotonic() + 5.0
    db.set_progress_handler(lambda: int(time.monotonic() >= deadline), 1000)
    # Reject views, virtual tables and shadow tables without querying them.
    kind = db.execute("PRAGMA table_list('games')").fetchall()
    if len(kind) != 1 or kind[0][:3] != ('main','games','table'):
        raise ValueError('unsupported games table')
    allowed = {'id','name','directory','executable','runner','installed'}
    def authorize(action, a, b, schema, source):
        if source is not None:
            return sqlite3.SQLITE_DENY
        if action == sqlite3.SQLITE_SELECT:
            return sqlite3.SQLITE_OK
        if action == sqlite3.SQLITE_READ and a == 'games' and b in allowed and schema == 'main':
            return sqlite3.SQLITE_OK
        return sqlite3.SQLITE_DENY
    db.set_authorizer(authorize)
    db.row_factory = sqlite3.Row
    rows = db.execute('SELECT id,name,directory,executable,runner FROM games WHERE installed=1 LIMIT 4097')
    items = []
    size = 2
    for row in rows:
        encoded = json.dumps(dict(row), ensure_ascii=True, separators=(',',':'))
        size += len(encoded) + 1
        if size > 3 * 1024 * 1024:
            raise ValueError('Lutris output limit')
        items.append(encoded)
    print('[' + ','.join(items) + ']')
finally:
    db.close()
"#;
#[derive(Deserialize)]
struct Row{id:i64,name:String,directory:Option<String>,executable:Option<String>,runner:Option<String>}
fn check_database(root:&Path)->Result<fs::Metadata,String>{
    local_directory(root)?;
    for sidecar in ["pga.db-wal","pga.db-shm","pga.db-journal"]{
        let path=root.join(sidecar);validate_file_mount(&path)?;
        match fs::symlink_metadata(path){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
            _=>return Err("Lutris database has active or unverified journal files; close Lutris before inspection.".into()),
        }
    }
    let path=root.join("pga.db");validate_file_mount(&path)?;
    let file=crate::open_regular_file(&path)?;
    let meta=file.metadata().map_err(|_|"Lutris database unavailable.")?;
    if meta.len()==0||meta.len()>MAX_DATABASE{return Err("Lutris database size limit.".into());}
    Ok(meta)
}
fn candidate(row:Row,namespace:&str)->Result<Candidate,String>{
    if row.id<=0||!valid_text(&row.name,256)||!matches!(row.runner.as_deref(),Some("linux"|"wine")){return Err("Unsupported Lutris installed application.".into());}
    let directory=row.directory.filter(|v|valid_text(v,4096)).ok_or("Lutris installation directory unknown.")?;
    let path=PathBuf::from(directory);local_directory(&path)?;
    let executable=row.executable.filter(|v|valid_text(v,4096)).ok_or("Lutris executable unknown.")?;
    let file=Path::new(&executable);
    let relative=if file.is_absolute(){file.strip_prefix(&path).map_err(|_|"Lutris executable outside installation.")?.to_str().ok_or("Invalid Lutris executable path.")?}else{&executable};
    checked_relative_file(&path,relative)?;
    Ok(Candidate{product_id:format!("{namespace}:{}",row.id),name:row.name,path,build:None})
}
pub(super) fn candidates(root:&Path,scan:&mut Scan<'_>)->Result<Vec<Result<Candidate,String>>,String>{
    use std::os::unix::fs::MetadataExt;
    use sha2::{Digest,Sha256};
    if scan.interrupted(){return Ok(vec![]);}
    let before=check_database(root)?;
    let canonical=fs::canonicalize(root).map_err(|_|"Lutris database directory unavailable.")?;
    let namespace=format!("{:x}",Sha256::digest(canonical.as_os_str().as_encoded_bytes()));
    if before.len()>scan.remaining{return Err("Lutris inventory byte budget.".into());}
    scan.remaining-=before.len();
    let path=root.join("pga.db");
    let python=Path::new("/usr/bin/python3");
    if !python.is_file(){return Err("System Python 3 with sqlite3 is required for Lutris inventory.".into());}
    let args=vec!["-I".into(),"-S".into(),"-c".into(),SCRIPT.into(),path.to_str().ok_or("Invalid Lutris database path.")?.into()];
    let raw=crate::package_managers::query::run(python,&args,scan.deadline,false,Some(scan.cancel))?;
    let after=check_database(root)?;
    if before.dev()!=after.dev()||before.ino()!=after.ino()||before.len()!=after.len()||before.mtime()!=after.mtime()||before.mtime_nsec()!=after.mtime_nsec()||before.ctime()!=after.ctime()||before.ctime_nsec()!=after.ctime_nsec(){return Err("Lutris database changed during inspection.".into());}
    let rows:Vec<Row>=serde_json::from_str(&raw).map_err(|_|"Invalid Lutris installed inventory.")?;
    if rows.len()>super::MAX_ENTRIES{return Err("Lutris installed inventory row limit.".into());}
    let mut output=Vec::new();
    for row in rows{
        if scan.interrupted(){break;}
        scan.visited+=1;output.push(candidate(row,&namespace));
    }
    Ok(output)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn rejects_unscoped_or_unsupported_rows(){
        let row=|runner:&str,executable:&str|Row{id:1,name:"Fixture".into(),directory:Some("/tmp".into()),executable:Some(executable.into()),runner:Some(runner.into())};
        assert!(candidate(row("steam","game"),"fixture").is_err());
        assert!(candidate(row("linux","/outside/game"),"fixture").is_err());
    }
}
