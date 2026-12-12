//! Windows Galaxy installed-base-product registration, independent of GOG
//! distribution evidence. No account/library, playtime or credential queries.
//! A product ID association does not identify which copy Galaxy manages.
use super::{Context,InstalledRow};
use libloading::os::windows::{Library,LOAD_LIBRARY_SEARCH_SYSTEM32};
use std::{collections::{BTreeMap,BTreeSet},ffi::{c_char,c_int,c_void,CStr,CString},fs,path::{Path,PathBuf},ptr};
type Db=*mut c_void;
type Stmt=*mut c_void;
type Authorizer=unsafe extern "C" fn(*mut c_void,c_int,*const c_char,*const c_char,*const c_char,*const c_char)->c_int;
type Progress=unsafe extern "C" fn(*mut c_void)->c_int;
const OK:c_int=0;
const ROW:c_int=100;
const DONE:c_int=101;
const MAX_ROWS:usize=4096;
const MAX_DB:u64=128*1024*1024;
struct Sqlite{
    _library:Library,
    open:unsafe extern "C" fn(*const c_char,*mut Db,c_int,*const c_char)->c_int,
    close:unsafe extern "C" fn(Db)->c_int,
    prepare:unsafe extern "C" fn(Db,*const c_char,c_int,*mut Stmt,*mut *const c_char)->c_int,
    step:unsafe extern "C" fn(Stmt)->c_int,
    finalize:unsafe extern "C" fn(Stmt)->c_int,
    column_type:unsafe extern "C" fn(Stmt,c_int)->c_int,
    column_text:unsafe extern "C" fn(Stmt,c_int)->*const u8,
    column_bytes:unsafe extern "C" fn(Stmt,c_int)->c_int,
    limit:unsafe extern "C" fn(Db,c_int,c_int)->c_int,
    authorizer:unsafe extern "C" fn(Db,Option<Authorizer>,*mut c_void)->c_int,
    progress:unsafe extern "C" fn(Db,c_int,Option<Progress>,*mut c_void),
}
impl Sqlite{
    fn load()->Result<Self,String>{
        // Restrict DLL loading to the trusted system directory, no PATH,
        // working-directory or user-controlled SQLite DLL fallback.
        unsafe{
            let library=Library::load_with_flags("winsqlite3.dll",LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_|"Windows SQLite runtime is unavailable.")?;
            macro_rules! sym{($name:literal)=>{*library.get(concat!($name,"\0").as_bytes()).map_err(|_|"Windows SQLite capability is unavailable.")?};}
            Ok(Self{
                open:sym!("sqlite3_open_v2"),close:sym!("sqlite3_close"),
                prepare:sym!("sqlite3_prepare_v2"),step:sym!("sqlite3_step"),finalize:sym!("sqlite3_finalize"),
                column_type:sym!("sqlite3_column_type"),column_text:sym!("sqlite3_column_text"),column_bytes:sym!("sqlite3_column_bytes"),
                limit:sym!("sqlite3_limit"),authorizer:sym!("sqlite3_set_authorizer"),progress:sym!("sqlite3_progress_handler"),
                _library:library,
            })
        }
    }
}
struct Connection<'a>{api:&'a Sqlite,db:Db}
impl Drop for Connection<'_>{fn drop(&mut self){unsafe{(self.api.close)(self.db);}}}
struct Statement<'a>{api:&'a Sqlite,statement:Stmt}
impl Drop for Statement<'_>{fn drop(&mut self){unsafe{(self.api.finalize)(self.statement);}}}
impl Connection<'_>{
    fn statement(&self,sql:&CStr)->Result<Statement<'_>,String>{
        let mut statement=ptr::null_mut();
        let code=unsafe{(self.api.prepare)(self.db,sql.as_ptr(),-1,&mut statement,ptr::null_mut())};
        if code!=OK||statement.is_null(){
            if !statement.is_null(){unsafe{(self.api.finalize)(statement);}}
            return Err("Unsupported Galaxy installation database schema.".into());
        }
        Ok(Statement{api:self.api,statement})
    }
}
impl Statement<'_>{
    fn next(&self)->Result<bool,String>{
        match unsafe{(self.api.step)(self.statement)}{ROW=>Ok(true),DONE=>Ok(false),_=>Err("Galaxy installation database query failed.".into())}
    }
    fn text(&self,column:c_int,max:usize)->Result<String,String>{
        // SQLite columns are dynamically typed. Accept integer or text only;
        // never interpret blobs or NULL as product identity.
        unsafe{
            if !matches!((self.api.column_type)(self.statement,column),1|3){return Err("Invalid Galaxy installation record.".into());}
            let raw=(self.api.column_text)(self.statement,column);
            let len=(self.api.column_bytes)(self.statement,column);
            if raw.is_null()||len<=0||len as usize>max{return Err("Invalid Galaxy installation field.".into());}
            let bytes=std::slice::from_raw_parts(raw,len as usize);
            std::str::from_utf8(bytes).map(str::to_owned).map_err(|_|"Invalid Galaxy installation text.".into())
        }
    }
}
fn equals(raw:*const c_char,value:&[u8])->bool{
    !raw.is_null()&&unsafe{CStr::from_ptr(raw).to_bytes().eq_ignore_ascii_case(value)}
}
unsafe extern "C" fn authorize(_ctx:*mut c_void,action:c_int,table:*const c_char,column:*const c_char,schema:*const c_char,source:*const c_char)->c_int{
    if !source.is_null(){return 1;}
    // SQLITE_SELECT and precisely allowlisted SQLITE_READ operations.
    if action==21{return OK;}
    if action==20&&equals(schema,b"main"){
        if (equals(table,b"sqlite_master")||equals(table,b"sqlite_schema"))&&[b"type".as_slice(),b"sql",b"name"].iter().any(|key|equals(column,key)){return OK;}
        if equals(table,b"InstalledBaseProducts")&&equals(column,b"productId"){return OK;}
    }
    1
}
unsafe extern "C" fn progress(raw:*mut c_void)->c_int{
    if raw.is_null(){return 1;}
    if (&*(raw as *const Context<'_>)).check().is_ok(){0}else{1}
}
fn installed_ids(path:&Path,ctx:&Context<'_>)->Result<BTreeSet<String>,String>{
    let root=path.parent().ok_or("Missing Galaxy storage directory.")?;
    crate::store_inventory::validate_local_directory(root)?;
    let check_sidecars=||->Result<(),String>{
        for suffix in ["-wal","-shm","-journal"]{
            let sidecar=root.join(format!("galaxy-2.0.db{suffix}"));
            match fs::symlink_metadata(sidecar){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},_=>return Err("Galaxy database is active or has unverified journal files.".into())}
        }
        Ok(())
    };
    check_sidecars()?;
    // The Windows regular-file helper holds a read-sharing-only handle
    // throughout the query, preventing concurrent writers/replacement.
    let handle=crate::open_regular_file(path)?;
    let before=handle.metadata().map_err(|_|"Galaxy database unavailable.")?;
    if before.len()==0||before.len()>MAX_DB{return Err("Galaxy installation database size limit.".into());}
    let mut uri=url::Url::from_file_path(path).map_err(|_|"Invalid Galaxy installation database path.")?;
    uri.set_query(Some("mode=ro&immutable=1"));
    let uri=CString::new(uri.as_str()).map_err(|_|"Invalid Galaxy installation database URI.")?;
    let api=Sqlite::load()?;
    let mut db=ptr::null_mut();
    // SQLITE_OPEN_READONLY | SQLITE_OPEN_URI, no creation or read-write flags.
    let status=unsafe{(api.open)(uri.as_ptr(),&mut db,0x01|0x40,ptr::null())};
    if status!=OK||db.is_null(){
        if !db.is_null(){unsafe{(api.close)(db);}}
        return Err("Galaxy installation database could not be opened read-only.".into());
    }
    let connection=Connection{api:&api,db};
    unsafe{
        // SQLITE_LIMIT_LENGTH / SQL_LENGTH / COLUMN.
        (api.limit)(db,0,32768);(api.limit)(db,1,8192);(api.limit)(db,2,128);
        (api.progress)(db,1000,Some(progress),ctx as *const Context<'_> as *mut c_void);
        if (api.authorizer)(db,Some(authorize),ptr::null_mut())!=OK{return Err("Galaxy read-only query guard unavailable.".into());}
    }
    ctx.check()?;
    {
        let statement=connection.statement(c"SELECT type, sql FROM main.sqlite_master WHERE name='InstalledBaseProducts' LIMIT 2")?;
        if !statement.next()?||statement.text(0,32)?!="table"{return Err("Unsupported Galaxy installation table.".into());}
        let sql=statement.text(1,32768)?;
        let words=sql.split_ascii_whitespace().take(2).map(str::to_ascii_uppercase).collect::<Vec<_>>();
        if words.len()!=2||words[0]!="CREATE"||words[1]!="TABLE"||statement.next()?{return Err("Galaxy virtual/ambiguous installation tables are unsupported.".into());}
    }
    let mut ids=BTreeSet::new();
    {
        let statement=connection.statement(c"SELECT productId FROM main.InstalledBaseProducts LIMIT 4097")?;
        let mut count=0usize;
        while statement.next()?{
            ctx.check()?;count+=1;
            if count>MAX_ROWS{return Err("Galaxy installed product count limit.".into());}
            let id=statement.text(0,20)?;
            if !crate::store_inventory::valid_product_id(&id){return Err("Invalid Galaxy product identity.".into());}
            ids.insert(id);
        }
    }
    drop(connection);
    check_sidecars()?;
    let after=handle.metadata().map_err(|_|"Galaxy database unavailable.")?;
    if before.len()!=after.len()||before.modified().ok()!=after.modified().ok(){return Err("Galaxy database changed during inspection.".into());}
    Ok(ids)
}
pub(super) fn registered_products(ctx:&Context<'_>)->Result<Option<BTreeSet<String>>,String>{
    let program_data=std::env::var_os("ProgramData").map(PathBuf::from).ok_or("Windows ProgramData unavailable.")?;
    crate::store_inventory::validate_local_directory(&program_data)?;
    // Check each known component before descending; do not follow junctions.
    let mut root=program_data;
    for component in ["GOG.com","Galaxy","storage"]{
        root.push(component);
        match fs::symlink_metadata(&root){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("Galaxy storage directory unavailable.".into()),Ok(_)=>crate::store_inventory::validate_local_directory(&root)?}
    }
    let path=root.join("galaxy-2.0.db");
    match fs::symlink_metadata(&path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(None),Err(_)=>Err("Galaxy installation database unavailable.".into()),Ok(_)=>installed_ids(&path,ctx).map(Some)}
}
pub(super) fn annotate(rows:&mut [InstalledRow],ids:&BTreeSet<String>){
    let mut counts=BTreeMap::<String,usize>::new();
    for row in rows.iter().filter(|row|row.source=="gog-distribution"){*counts.entry(row.id.clone()).or_default()+=1;}
    for row in rows.iter_mut().filter(|row|row.source=="gog-distribution"){
        if ids.contains(&row.id)&&counts.get(&row.id)==Some(&1){
            row.evidence=Some("gog-galaxy-association".into());
            row.reason=Some("Galaxy reports this installed product ID; exact managed copy, ownership and update authority are not established.".into());
        }
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn fixture(path:&Path,commands:&[&CStr]){
        let api=Sqlite::load().expect("Windows SQLite runtime is required for native Galaxy acceptance");
        let uri=CString::new(url::Url::from_file_path(path).unwrap().as_str()).unwrap();
        let mut db=ptr::null_mut();
        let code=unsafe{(api.open)(uri.as_ptr(),&mut db,0x02|0x04|0x40,ptr::null())};
        assert_eq!(code,OK);assert!(!db.is_null());
        let connection=Connection{api:&api,db};
        for sql in commands{assert!(!connection.statement(sql).unwrap().next().unwrap());}
    }
    #[test]fn native_read_only_projection_accepts_product_id_casing_and_rejects_views(){
        use std::{sync::atomic::AtomicBool,time::{Instant,Duration,SystemTime,UNIX_EPOCH}};
        let root=std::env::temp_dir().join(format!("updainium-galaxy-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let flag=AtomicBool::new(false);
        let ctx=Context{cancel:&flag,deadline:Instant::now()+Duration::from_secs(10)};
        let database=root.join("galaxy-2.0.db");
        fixture(&database,&[
            c"CREATE TABLE InstalledBaseProducts(productID INTEGER, ignored TEXT)",
            c"INSERT INTO InstalledBaseProducts VALUES(42,'not queried')",
            c"INSERT INTO InstalledBaseProducts VALUES(42,'duplicate')",
            c"CREATE TABLE AccountData(secret TEXT)",
            c"INSERT INTO AccountData VALUES('not queried')",
        ]);
        let original=fs::read(&database).unwrap();
        assert_eq!(installed_ids(&database,&ctx).unwrap(),BTreeSet::from(["42".into()]));
        assert_eq!(fs::read(&database).unwrap(),original);
        fs::write(root.join("galaxy-2.0.db-wal"),b"fixture").unwrap();
        assert!(installed_ids(&database,&ctx).is_err());
        fs::remove_file(root.join("galaxy-2.0.db-wal")).unwrap();
        fs::remove_file(&database).unwrap();
        fixture(&database,&[c"CREATE VIEW InstalledBaseProducts AS SELECT 42 AS productID"]);
        assert!(installed_ids(&database,&ctx).is_err());
    }
    #[test]fn only_unambiguous_registered_distribution_products_gain_galaxy_evidence(){
        let row=|id:&str,source:&str|InstalledRow{id:id.into(),name:"Fixture".into(),scope:"machine".into(),source:source.into(),version:None,path:Some("C:/Games/Fixture".into()),can_link:false,reason:None,estimated_bytes:None,install_location:None,evidence:Some("launcher-registration".into())};
        let mut rows=vec![row("42","gog-distribution"),row("43","gog-distribution"),row("43","gog-distribution"),row("42","ubisoft"),row("44","gog-distribution")];
        annotate(&mut rows,&BTreeSet::from(["42".into(),"43".into()]));
        assert_eq!(rows[0].evidence.as_deref(),Some("gog-galaxy-association"));
        assert!(rows[1..].iter().all(|row|row.evidence.as_deref()==Some("launcher-registration")));
        assert!(rows.iter().all(|row|!row.can_link));
    }
}
