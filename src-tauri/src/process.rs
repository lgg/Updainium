use serde::Serialize;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningAppState {
    pub running: bool,
    pub launch_path: Option<String>,
    pub is_self: bool,
}

const QUIT_TIMEOUT: Duration = Duration::from_secs(15);
const QUIT_POLL_INTERVAL: Duration = Duration::from_millis(500);

pub fn validate_process_name(app_name: &str) -> Result<String, String> {
    let name = app_name.trim();
    if name.is_empty()
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || " .-_".contains(character))
    {
        return Err("The app name contains unsupported characters.".into());
    }
    Ok(name.to_owned())
}

pub fn validate_launch_path(launch_path: &str) -> Result<String, String> {
    let path = launch_path.trim();
    if path.is_empty() || path.chars().any(|character| character.is_control()) {
        return Err("The remembered app launch path is invalid.".into());
    }
    Ok(path.to_owned())
}

pub fn parse_launch_arguments(arguments: &str) -> Result<Vec<String>, String> {
    let mut parsed = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    let mut characters = arguments.chars();
    while let Some(character) = characters.next() {
        if character == '\0' {
            return Err("Launch arguments contain an unsupported character.".into());
        }
        match quote {
            Some(delimiter) => {
                if character == delimiter {
                    quote = None;
                } else if character == '\\' && delimiter == '"' {
                    let escaped = characters.next().ok_or_else(|| {
                        "Launch arguments end with an incomplete escape.".to_owned()
                    })?;
                    current.push(escaped);
                    started = true;
                } else {
                    current.push(character);
                    started = true;
                }
            }
            None => match character {
                '\'' | '"' => {
                    quote = Some(character);
                    started = true;
                }
                '\\' => {
                    let escaped = characters.next().ok_or_else(|| {
                        "Launch arguments end with an incomplete escape.".to_owned()
                    })?;
                    if escaped != '\n' {
                        current.push(escaped);
                        started = true;
                    }
                }
                character if character.is_whitespace() => {
                    if started {
                        parsed.push(std::mem::take(&mut current));
                        started = false;
                    }
                }
                _ => {
                    current.push(character);
                    started = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err("Launch arguments contain an unclosed quote.".into());
    }
    if started {
        parsed.push(current);
    }
    Ok(parsed)
}

pub fn parse_launch_environment(environment: &str) -> Result<Vec<(String, String)>, String> {
    let mut variables = Vec::new();
    for line in environment.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, value) = line
            .split_once('=')
            .ok_or_else(|| "Each environment variable must use NAME=value.".to_owned())?;
        let name = name.trim();
        let mut characters = name.chars();
        let valid_name = matches!(
            characters.next(),
            Some(first) if first.is_ascii_alphabetic() || first == '_'
        ) && characters
            .all(|character| character.is_ascii_alphanumeric() || character == '_');
        if !valid_name {
            return Err(
                "Environment variable names may contain only letters, numbers, and underscores, and cannot start with a number."
                    .into(),
            );
        }
        if value.contains('\0') {
            return Err("Environment variables contain an unsupported character.".into());
        }
        variables.push((name.to_owned(), value.to_owned()));
    }
    Ok(variables)
}

fn is_self_identity(
    own_identifier: &str,
    own_name: &str,
    requested_name: &str,
    requested_identifier: Option<&str>,
) -> bool {
    if let Some(identifier) = requested_identifier {
        if identifier.eq_ignore_ascii_case(own_identifier) {
            return true;
        }
    }
    let own = own_name.trim();
    !own.is_empty() && requested_name.trim().eq_ignore_ascii_case(own)
}

struct TimeBudget {
    deadline: Instant,
}

impl TimeBudget {
    fn start() -> Self {
        Self::after(QUIT_TIMEOUT)
    }

    fn after(duration: Duration) -> Self {
        Self {
            deadline: Instant::now() + duration,
        }
    }

    fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }
}

fn next_poll_sleep(budget: &TimeBudget) -> Duration {
    let remaining = budget.deadline.saturating_duration_since(Instant::now());
    std::cmp::min(QUIT_POLL_INTERVAL, remaining)
}

#[tauri::command]
pub async fn get_running_app_state(
    app: tauri::AppHandle,
    app_name: String,
    app_identifier: Option<String>,
) -> Result<RunningAppState, String> {
    let own_identifier = app.config().identifier.clone();
    let own_name = app.package_info().name.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let name = validate_process_name(&app_name)?;
        if let Some(identifier) = app_identifier.as_deref() {
            crate::validate_identifier(identifier)?;
        }
        if is_self_identity(
            &own_identifier,
            &own_name,
            &name,
            app_identifier.as_deref().map(str::trim),
        ) {
            return Ok(RunningAppState {
                running: true,
                launch_path: None,
                is_self: true,
            });
        }
        if let Some(id)=app_identifier.as_deref(){
            if crate::get_installed_app_version_inner(id.to_owned(),None)?.is_none(){
                return Ok(RunningAppState{running:false,launch_path:None,is_self:false});
            }
        }
        running_state(&name, app_identifier.as_deref())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn current_direct_source(app:&tauri::AppHandle,id:&str,name:&str,identifier:Option<&str>)->Result<serde_json::Value,String>{
    use tauri::Manager;
    let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
    let row=crate::tracked_authority::source(&config,id)?;
    crate::tracked_authority::direct(&row)?;
    let identifier=identifier.ok_or("An exact tracked native identifier is required.")?;
    crate::validate_identifier(identifier)?;
    if row["appIdentifier"].as_str()!=Some(identifier)||row["repo"].as_str().and_then(|v|v.rsplit('/').next())!=Some(name){
        return Err("Tracked native application binding changed.".into());
    }
    let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
    let root:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
    crate::tracked_authority::direct_identifier(&root,identifier)?;
    Ok(row)
}
#[cfg(any(windows,target_os="macos"))]
fn exact_native_launch_path(identifier:&str)->Result<String,String>{
    let (path,_)=crate::installed_inventory::exact_signature_target(identifier)?;
    path.to_str().map(str::to_owned).ok_or("Native launch path is not valid Unicode.".into())
}
#[cfg(target_os="linux")]
fn exact_linux_launch_path(name:&str,identifier:&str,hint:Option<&str>)->Result<String,String>{
    use std::{fs,path::PathBuf};
    let path=if let Some(hint)=hint{PathBuf::from(hint)}else{
        let output=crate::package_managers::query::run(Path::new("/usr/bin/which"),&[name.to_owned()],Instant::now()+Duration::from_secs(5),false,None)?;
        let mut lines=output.lines().filter(|v|!v.trim().is_empty());
        let path=PathBuf::from(lines.next().ok_or("Native executable unavailable.")?.trim());
        if lines.next().is_some(){return Err("Native launch path is ambiguous.".into());}
        path
    };
    if !path.is_absolute(){return Err("Native executable must have an absolute path.".into());}
    let path=fs::canonicalize(path).map_err(|_|"Native executable unavailable.")?;
    crate::check_regular_file(&path)?;
    let raw=path.to_str().ok_or("Invalid native executable path.")?.to_owned();
    let deadline=Instant::now()+Duration::from_secs(30);
    let canonical=crate::direct_linux::canonical_installed_id(identifier,deadline)?;
    if crate::direct_linux::identify_path_until(&path,deadline)?!=canonical{return Err("Native executable ownership does not match the tracked identifier.".into());}
    Ok(raw)
}
#[tauri::command]
pub async fn quit_running_app(
    app: tauri::AppHandle,
    source_id:String,
    app_name: String,
    app_identifier: Option<String>,
) -> Result<bool, String> {
    let own_identifier = app.config().identifier.clone();
    let own_name = app.package_info().name.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=crate::admit_gui_mutation(&app)?;
        let name = validate_process_name(&app_name)?;
        if let Some(identifier) = app_identifier.as_deref() {
            crate::validate_identifier(identifier)?;
        }
        if is_self_identity(
            &own_identifier,
            &own_name,
            &name,
            app_identifier.as_deref().map(str::trim),
        ) {
            return Err("Updainium will not quit itself; close it manually instead.".into());
        }
        let _row=current_direct_source(&app,&source_id,&name,app_identifier.as_deref())?;
        quit_app(&name, app_identifier.as_deref())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn open_installed_app(
    app: tauri::AppHandle,
    source_id:String,
    app_name: String,
    app_identifier: Option<String>,
    launch_path: Option<String>,
    explicit_launch:Option<bool>,
    launch_arguments: Option<String>,
    launch_environment: Option<String>,
) -> Result<bool, String> {
    let own_identifier = app.config().identifier.clone();
    let own_name = app.package_info().name.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=crate::admit_gui_mutation(&app)?;
        let name = validate_process_name(&app_name)?;
        if let Some(identifier) = app_identifier.as_deref() {
            crate::validate_identifier(identifier)?;
        }
        if let Some(path) = launch_path.as_deref() {
            validate_launch_path(path)?;
        }
        let arguments = launch_arguments
            .as_deref()
            .map(parse_launch_arguments)
            .transpose()?
            .unwrap_or_default();
        let environment = launch_environment
            .as_deref()
            .map(parse_launch_environment)
            .transpose()?
            .unwrap_or_default();
        if is_self_identity(
            &own_identifier,
            &own_name,
            &name,
            app_identifier.as_deref().map(str::trim),
        ) {
            return Err("Updainium is already running, so it will not relaunch itself.".into());
        }
        let identifier=app_identifier.as_deref().ok_or("Native identity unavailable.")?;
        let row=if explicit_launch==Some(true)&&launch_path.is_none(){
            use tauri::Manager;
            let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
            let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
            let root:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
            crate::tracked_authority::direct_launch_binding(&root,&source_id,identifier,&name)?
        }else{current_direct_source(&app,&source_id,&name,Some(identifier))?};
        crate::tracked_authority::reviewed_launch_options(&row,launch_arguments.as_deref(),launch_environment.as_deref())?;
        #[cfg(any(windows,target_os="macos"))]
        let launch_path=Some(exact_native_launch_path(identifier)?);
        #[cfg(target_os="linux")]
        let launch_path=Some(exact_linux_launch_path(&name,identifier,launch_path.as_deref())?);
        let state = running_state(&name, app_identifier.as_deref())?;
        if state.running {
            return Ok(false);
        }
        reopen_app(
            &name,
            app_identifier.as_deref(),
            launch_path.as_deref(),
            &arguments,
            &environment,
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

fn running_state(app_name: &str, app_identifier: Option<&str>) -> Result<RunningAppState, String> {
    #[cfg(target_os = "macos")]
    {
        return running_macos(app_name, app_identifier);
    }
    #[cfg(target_os = "windows")]
    {
        return running_windows(app_name,app_identifier);
    }
    #[cfg(target_os = "linux")]
    {
        return running_linux(app_name,app_identifier);
    }
    #[allow(unreachable_code)]
    Err("App state detection is not supported on this operating system.".into())
}

fn quit_app(#[cfg_attr(windows,allow(unused_variables))] app_name: &str, app_identifier: Option<&str>) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        return quit_macos(app_name, app_identifier);
    }
    #[cfg(target_os = "windows")]
    {
        return quit_windows(app_identifier.ok_or("Native identifier unavailable.")?);
    }
    #[cfg(target_os = "linux")]
    {
        return quit_linux(app_name,app_identifier.ok_or("Native identifier unavailable.")?);
    }
    #[allow(unreachable_code)]
    Err("Graceful app closing is not supported on this operating system.".into())
}

#[allow(unused_variables)]
fn reopen_app(
    app_name: &str,
    app_identifier: Option<&str>,
    launch_path: Option<&str>,
    arguments: &[String],
    environment: &[(String, String)],
) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        return open_macos(app_identifier, launch_path, arguments, environment);
    }
    #[cfg(target_os = "windows")]
    {
        return open_windows(app_identifier, launch_path, arguments, environment);
    }
    #[cfg(target_os = "linux")]
    {
        return open_linux(app_name, launch_path, arguments, environment);
    }
    #[allow(unreachable_code)]
    Err("Relaunching apps is not supported on this operating system.".into())
}

pub type PsProcess = (u32, String);

#[cfg(any(target_os = "macos", test))]
fn parse_ps_rows(output: &str) -> Vec<PsProcess> {
    output
        .lines()
        .filter_map(|line| {
            let (pid, command) = line.trim().split_once(' ')?;
            let pid = pid.parse::<u32>().ok()?;
            (pid > 0).then_some((pid, command.trim().to_owned()))
        })
        .collect()
}

#[cfg(any(target_os = "macos", test))]
fn bundle_matches_command(command: &str, bundle_path: &str) -> bool {
    command
        .to_ascii_lowercase()
        .starts_with(&format!("{}/Contents/", bundle_path.trim_end_matches('/')).to_ascii_lowercase())
}

#[cfg(any(target_os = "macos", test))]
fn bundle_from_command(command: &str) -> Option<String> {
    if !command.starts_with('/') {return None;}
    // ASCII folding preserves UTF-8 byte offsets when extracting the bundle.
    let haystack = command.to_ascii_lowercase();
    let index = haystack.find(".app/contents/")? + ".app".len();
    Some(command[..index].to_owned())
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn powershell_single_quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn windows_rows_from_output(output: &str) -> Vec<PsProcess> {
    output
        .lines()
        .filter_map(|line| {
            let (pid, path) = line.split_once('|')?;
            let pid = pid.trim().parse::<u32>().ok()?;
            Some((pid, path.trim().to_owned()))
        })
        .collect()
}

#[cfg(any(windows,test))]
fn strict_windows_rows(output:&str,expected:&str)->Result<Vec<PsProcess>,String>{
    let mut rows=Vec::new();
    let mut seen=std::collections::HashSet::new();
    for line in output.lines().filter(|line|!line.trim().is_empty()){
        let (pid,path)=line.split_once('|').ok_or("Malformed exact process evidence.")?;
        let pid=pid.trim().parse::<u32>().map_err(|_|"Malformed exact process identity.")?;
        if pid==0||!seen.insert(pid)||!path.eq_ignore_ascii_case(expected){return Err("Incomplete or changed exact process evidence.".into());}
        rows.push((pid,path.to_owned()));
    }
    Ok(rows)
}
#[cfg_attr(not(test), allow(dead_code))]
fn windows_exe_basename(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .find(|segment| !segment.is_empty())
        .unwrap_or("")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_windows_process_evidence_rejects_missing_or_malformed_paths(){
        let path=r"C:\Apps\Foo.exe";
        assert!(strict_windows_rows("",path).unwrap().is_empty());
        assert_eq!(strict_windows_rows("123|C:\\Apps\\Foo.exe\n",path).unwrap().len(),1);
        for output in ["123|","bad","0|C:\\Apps\\Foo.exe","123|C:\\Other\\Foo.exe","123|C:\\Apps\\Foo.exe\n123|C:\\Apps\\Foo.exe"]{
            assert!(strict_windows_rows(output,path).is_err(),"{output}");
        }
    }

    #[test]
    fn validate_process_name_accepts_display_names() {
        assert_eq!(
            validate_process_name("  Mozilla Firefox ").unwrap(),
            "Mozilla Firefox"
        );
        assert_eq!(validate_process_name("Foo-B_2.7").unwrap(), "Foo-B_2.7");
        assert!(validate_process_name("").is_err());
        assert!(validate_process_name("a'b\"c").is_err());
        assert!(validate_process_name("é").is_err());
        assert!(validate_process_name("foo;bar").is_err());
    }

    #[test]
    fn validate_launch_path_rejects_control_characters() {
        assert_eq!(
            validate_launch_path("/Applications/Foo.app").unwrap(),
            "/Applications/Foo.app"
        );
        assert!(validate_launch_path("bad\tid").is_err());
        assert!(validate_launch_path("").is_err());
        assert!(validate_launch_path("a\0b").is_err());
    }

    #[test]
    fn launch_arguments_split_on_whitespace_and_quotes() {
        assert_eq!(
            parse_launch_arguments("--ozone-platform=wayland --flag").unwrap(),
            vec!["--ozone-platform=wayland", "--flag"]
        );
        assert_eq!(
            parse_launch_arguments(r#"--title "Hello world" --path '/tmp/a b'"#).unwrap(),
            vec!["--title", "Hello world", "--path", "/tmp/a b"]
        );
        assert_eq!(
            parse_launch_arguments(r#"--name "say \"hi\"""#).unwrap(),
            vec!["--name", "say \"hi\""]
        );
        assert_eq!(parse_launch_arguments("   ").unwrap(), Vec::<String>::new());
        assert!(parse_launch_arguments("\"unclosed").is_err());
        assert!(parse_launch_arguments("bad\0arg").is_err());
    }

    #[test]
    fn launch_environment_parses_name_value_pairs() {
        assert_eq!(
            parse_launch_environment(
                "ELECTRON_OZONE_PLATFORM_HINT=auto\n\nWEBKIT_DISABLE_DMABUF_RENDERER=1\n"
            )
            .unwrap(),
            vec![
                ("ELECTRON_OZONE_PLATFORM_HINT".to_owned(), "auto".to_owned()),
                ("WEBKIT_DISABLE_DMABUF_RENDERER".to_owned(), "1".to_owned()),
            ]
        );
        assert_eq!(
            parse_launch_environment("VALUE=a=b").unwrap(),
            vec![("VALUE".to_owned(), "a=b".to_owned())]
        );
        assert!(parse_launch_environment("MISSING_EQUALS").is_err());
        assert!(parse_launch_environment("1INVALID=value").is_err());
        assert!(parse_launch_environment("BAD-NAME=value").is_err());
    }

    #[test]
    fn self_identity_matches_identifier_or_name() {
        assert!(is_self_identity(
            "com.livrasand.updainium",
            "updainium",
            "Updainium",
            Some("com.livrasand.updainium")
        ));
        assert!(is_self_identity(
            "com.other",
            "updainium",
            " Updainium ",
            None
        ));
        assert!(!is_self_identity(
            "com.livrasand.updainium",
            "updainium",
            "Firefox",
            Some("org.mozilla.firefox")
        ));
        assert!(!is_self_identity("com.other", "", "updainium", None));
    }

    #[test]
    fn parse_ps_rows_reads_pid_and_command() {
        let rows =
            parse_ps_rows("  123 /Applications/Foo.app/Contents/MacOS/Foo\n1   /usr/bin/x -y\n");
        assert_eq!(
            rows,
            vec![
                (
                    123_u32,
                    "/Applications/Foo.app/Contents/MacOS/Foo".to_owned()
                ),
                (1_u32, "/usr/bin/x -y".to_owned()),
            ]
        );
        assert!(parse_ps_rows("").is_empty());
        assert!(parse_ps_rows("not-a-pid /x").is_empty());
        assert!(parse_ps_rows("0 /dev/null").is_empty());
    }

    #[test]
    fn bundle_matching_is_case_insensitive() {
        assert!(bundle_matches_command(
            "/applications/FOO.app/Contents/MacOS/FOO --flag",
            "/Applications/Foo.app",
        ));
        assert!(!bundle_matches_command(
            "/usr/bin/other",
            "/Applications/Foo.app"
        ));
    }

    #[test]
    fn bundle_from_command_finds_bundle_roots() {
        assert_eq!(
            bundle_from_command("/Applications/Foo.app/Contents/MacOS/Foo --foo"),
            Some("/Applications/Foo.app".to_owned())
        );
        assert_eq!(
            bundle_from_command(
                "/Applications/Foo.app/Contents/Frameworks/Foo Helper.app/Contents/MacOS/Foo Helper"
            ),
            Some("/Applications/Foo.app".to_owned())
        );
        assert_eq!(bundle_from_command("/usr/bin/plain"), None);
        assert_eq!(bundle_from_command("/Applications/İ.app/Contents/MacOS/İ"),Some("/Applications/İ.app".into()));
        assert!(!bundle_matches_command("/usr/bin/cat /Applications/Foo.app/Contents/MacOS/Foo","/Applications/Foo.app"));
    }

    #[test]
    fn powershell_quoting_doubles_inner_quotes() {
        assert_eq!(powershell_single_quoted("Foo"), "'Foo'");
        assert_eq!(powershell_single_quoted("O'B"), "'O''B'");
    }

    #[test]
    fn windows_rows_parse_pid_and_path() {
        let rows = windows_rows_from_output("123|C:\\Apps\\Foo.exe\n456|\n");
        assert_eq!(
            rows,
            vec![
                (123_u32, "C:\\Apps\\Foo.exe".to_owned()),
                (456_u32, String::new()),
            ]
        );
        assert!(windows_rows_from_output("").is_empty());
    }

    #[test]
    fn windows_basename_handles_drive_and_slashes() {
        assert_eq!(windows_exe_basename("C:\\Apps\\Foo.exe"), "foo.exe");
        assert_eq!(windows_exe_basename("/Apps/Foo.exe"), "foo.exe");
        assert_eq!(windows_exe_basename(""), "");
    }

    #[test]
    fn time_budget_expires_after_zero() {
        assert!(TimeBudget::after(Duration::ZERO).expired());
        assert!(!TimeBudget::after(Duration::from_secs(60)).expired());
        let short_sleep = next_poll_sleep(&TimeBudget::after(Duration::from_millis(10)));
        assert!(short_sleep > Duration::ZERO && short_sleep <= Duration::from_millis(10));
        assert_eq!(
            next_poll_sleep(&TimeBudget::after(Duration::from_secs(60))),
            QUIT_POLL_INTERVAL
        );
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    struct MacosState {
        running: bool,
        launch_path: Option<String>,
        pids: Vec<u32>,
    }

    fn bundle_candidates(app_name: &str) -> Vec<String> {
        let mut bundles = Vec::new();
        let mut roots = vec![PathBuf::from("/Applications")];
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(home).join("Applications"));
        }
        for root in roots {
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) != Some("app")
                        || !path.is_dir()
                    {
                        continue;
                    }
                    if path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(|stem| stem.eq_ignore_ascii_case(app_name))
                    {
                        bundles.push(path.to_string_lossy().into_owned());
                    }
                }
            }
        }
        bundles
    }

    fn detect(app_name: &str, app_identifier: Option<&str>) -> Result<MacosState, String> {
        let bundles = match app_identifier {
            Some(id) => vec![exact_native_launch_path(id)?],
            None => bundle_candidates(app_name),
        };
        detect_bundles(app_name, &bundles, app_identifier.is_none())
    }

    fn detect_bundles(app_name:&str,bundles:&[String],allow_name_fallback:bool)->Result<MacosState,String>{
        let mut running = false;
        let mut launch_path = None;
        let mut pids = Vec::new();
        let raw=crate::package_managers::query::run(Path::new("/bin/ps"),&["axww".into(),"-o".into(),"pid=,command=".into()],Instant::now()+Duration::from_secs(10),false,None)?;
        let rows=parse_ps_rows(&raw);
        for (pid, command) in rows {
            let mut matched = bundles
                .iter()
                .find(|bundle| if allow_name_fallback{bundle_matches_command(&command,bundle)}else{command.starts_with(&format!("{}/Contents/",bundle.trim_end_matches('/')))})
                .cloned();
            if matched.is_none() && allow_name_fallback {
                matched = bundle_from_command(&command).filter(|bundle| {
                    bundle
                        .rsplit('/')
                        .next()
                        .and_then(|name| name.strip_suffix(".app"))
                        .is_some_and(|name| name.eq_ignore_ascii_case(app_name))
                });
            }
            if let Some(bundle) = matched {
                running = true;
                pids.push(pid);
                if launch_path.is_none() {
                    launch_path = Some(bundle);
                }
            }
        }
        Ok(MacosState {
            running,
            launch_path,
            pids,
        })
    }

    pub(super) fn running(
        app_name: &str,
        app_identifier: Option<&str>,
    ) -> Result<RunningAppState, String> {
        let state = detect(app_name, app_identifier)?;
        Ok(RunningAppState {
            running: state.running,
            launch_path: state.launch_path,
            is_self: false,
        })
    }

    pub(super) fn quit(app_name: &str, app_identifier: Option<&str>) -> Result<bool, String> {
        let identifier=app_identifier.ok_or("Native identifier unavailable.")?;
        let paths=vec![exact_native_launch_path(identifier)?];
        let state = detect_bundles(app_name,&paths,false)?;
        if !state.running {
            return Ok(true);
        }
        let script=format!("tell application id \"{identifier}\" to quit");
        crate::package_managers::query::run(Path::new("/usr/bin/osascript"),&["-e".into(),script],Instant::now()+QUIT_TIMEOUT,false,None)?;
        let budget = TimeBudget::start();
        loop {
            if !detect_bundles(app_name,&paths,false)?.running {
                return Ok(true);
            }
            if budget.expired() {
                return Ok(false);
            }
            std::thread::sleep(next_poll_sleep(&budget));
        }
    }

    pub(super) fn open(
        _app_identifier: Option<&str>,
        launch_path: Option<&str>,
        arguments: &[String],
        environment: &[(String, String)],
    ) -> Result<bool, String> {
        let bundle = launch_path
            .filter(|path| Path::new(path).join("Contents").is_dir())
            .map(str::to_owned)

            .ok_or_else(|| {
                "The app bundle could not be found, so it could not be opened.".to_owned()
            })?;
        let mut command = Command::new("/usr/bin/open");
        command.arg(&bundle);
        if !arguments.is_empty() {
            command.arg("--args").args(arguments);
        }
        command.envs(
            environment
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        // Bound only the launch helper; do not kill the application it may
        // already have handed off to LaunchServices.
        use std::process::Stdio;
        let deadline=Instant::now()+Duration::from_secs(15);
        let mut child=command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|error|error.to_string())?;
        loop{
            match child.try_wait(){
                Ok(Some(status))=>return if status.success(){Ok(true)}else{Err(format!("Opening the app failed with status {}.",status.code().unwrap_or(-1)))},
                Ok(None) if Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(50).min(deadline.saturating_duration_since(Instant::now()))),
                Ok(None)=>{let _=child.kill();let _=child.wait();return Err("Launch helper timed out; the application may already have opened. Check its state before retrying.".into());},
                Err(error)=>{let _=child.kill();let _=child.wait();return Err(format!("Launch helper state could not be determined: {error}"));}
            }
        }
    }
}

#[cfg(target_os = "macos")]
use platform::{open as open_macos, quit as quit_macos, running as running_macos};

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::process::{Command, Stdio};

    fn process_names(app_name: &str) -> Vec<String> {
        let mut names = vec![app_name.to_owned()];
        let alternate = if let Some(stem) = app_name.strip_suffix(".exe") {
            stem.to_owned()
        } else {
            format!("{app_name}.exe")
        };
        if !names.contains(&alternate) {
            names.push(alternate);
        }
        names
    }

    fn run_powershell(script: &str) -> Result<String, String> {
        let system=std::env::var_os("SystemRoot").map(std::path::PathBuf::from).ok_or("Windows directory unavailable.")?;
        let exe=system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let script=format!("[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false);{script}");
        crate::package_managers::query::run(&exe,&["-NoLogo".into(),"-NoProfile".into(),"-NonInteractive".into(),"-Command".into(),script],Instant::now()+Duration::from_secs(10),false,None)
    }

    fn running_rows(process_name: &str) -> Result<Vec<PsProcess>, String> {
        let names = process_names(process_name)
            .into_iter()
            .map(|name| powershell_single_quoted(&name))
            .collect::<Vec<_>>()
            .join(",");
        let script = format!(
            concat!(
                "$ErrorActionPreference = 'SilentlyContinue'\n",
                "Get-Process -Name @({NAMES}) | Sort-Object Id | ForEach-Object {{\n",
                "  \"$($_.Id)|$($_.Path)\"\n",
                "}}\n",
            ),
            NAMES = names
        );
        run_powershell(&script).map(|stdout| windows_rows_from_output(&stdout))
    }

    fn exact_processes(path:&str,close:bool,deadline:Instant)->Result<Vec<PsProcess>,String>{
        let expected=powershell_single_quoted(path);
        let action=if close{"foreach($row in $exactRows){ if(-not $row.Process.HasExited){[void]$row.Process.CloseMainWindow()} }"}else{""};
        let script=format!(r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false)
$expected={expected}
$name=[IO.Path]::GetFileNameWithoutExtension($expected)
$exactRows=@()
Get-Process | ForEach-Object {{
  $p=$_
  $actual=$null
  try {{ $actual=$p.Path }} catch {{}}
  if($actual) {{
    if([string]::Equals($actual,$expected,[StringComparison]::OrdinalIgnoreCase)) {{
      $exactRows+=@([PSCustomObject]@{{Process=$p;Path=$actual}})
    }}
  }} else {{
    $candidate=$p.ProcessName
    $plausible=[string]::Equals($candidate,$name,[StringComparison]::OrdinalIgnoreCase) -or ($candidate.Length -eq 15 -and $name.StartsWith($candidate,[StringComparison]::OrdinalIgnoreCase))
    if($plausible) {{
      $exited=$false
      try {{ $exited=$p.HasExited }} catch {{}}
      if(-not $exited) {{ throw 'A matching process cannot be inspected; close the application manually.' }}
    }}
  }}
}}
{action}
foreach($row in $exactRows) {{ "$($row.Process.Id)|$($row.Path)" }}
"#);
        let system=std::env::var_os("SystemRoot").map(std::path::PathBuf::from).ok_or("Windows directory unavailable.")?;
        let exe=system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let output=crate::package_managers::query::run(&exe,&["-NoLogo".into(),"-NoProfile".into(),"-NonInteractive".into(),"-Command".into(),script],deadline.min(Instant::now()+Duration::from_secs(10)),false,None)?;
        strict_windows_rows(&output,path)
    }

    pub(super) fn running(process_name: &str,identifier:Option<&str>) -> Result<RunningAppState, String> {
        let rows = match identifier{
            Some(id)=>{let deadline=Instant::now()+Duration::from_secs(10);exact_processes(&exact_native_launch_path(id)?,false,deadline)?},
            None=>running_rows(process_name)?,
        };
        let launch_path = rows
            .iter()
            .find_map(|(_, path)| (!path.is_empty()).then(|| path.clone()));
        Ok(RunningAppState {
            running: !rows.is_empty(),
            launch_path,
            is_self: false,
        })
    }

    pub(super) fn quit(identifier: &str) -> Result<bool, String> {
        let budget=TimeBudget::start();
        let path=exact_native_launch_path(identifier)?;
        if exact_processes(&path,false,budget.deadline)?.is_empty(){return Ok(true);}
        if budget.expired(){return Ok(false);}
        exact_processes(&path,true,budget.deadline)?;
        while !budget.expired(){
            if exact_processes(&path,false,budget.deadline)?.is_empty(){return Ok(true);}
            std::thread::sleep(next_poll_sleep(&budget));
        }
        Ok(false)
    }

    pub(super) fn open(
        _app_identifier: Option<&str>,
        launch_path: Option<&str>,
        arguments: &[String],
        environment: &[(String, String)],
    ) -> Result<bool, String> {
        let executable = launch_path
            .filter(|path| Path::new(path).is_file())
            .map(str::to_owned)

            .ok_or_else(|| {
                "The app executable could not be found, so it could not be opened.".to_owned()
            })?;
        // Spawn the exact executable directly. Shell metacharacters in saved
        // user arguments must remain arguments, not cmd.exe syntax.
        let mut command = Command::new(&executable);
        if let Some(parent)=Path::new(&executable).parent(){command.current_dir(parent);}
        command.args(arguments);
        command.envs(
            environment
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        let mut child=command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn().map_err(|error|error.to_string())?;
        std::thread::spawn(move||{let _=child.wait();});
        Ok(true)
    }
}

#[cfg(target_os = "windows")]
use platform::{open as open_windows, quit as quit_windows, running as running_windows};

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    struct LinuxState {
        running: bool,
        launch_path: Option<String>,
        pids: Vec<u32>,
    }

    fn strip_deleted(basename: &str) -> String {
        basename
            .strip_suffix(" (deleted)")
            .unwrap_or(basename)
            .to_owned()
    }

    fn detect(process_name: &str) -> Result<LinuxState, String> {
        let wanted = process_name.trim().to_ascii_lowercase();
        let own_pid = std::process::id();
        let mut running = false;
        let mut launch_path = None;
        let mut pids = Vec::new();
        let entries = std::fs::read_dir("/proc")
            .map_err(|error| format!("Could not read /proc to find running apps: {error}"))?;
        let deadline=Instant::now()+Duration::from_secs(5);
        for (index,entry) in entries.enumerate() {
            if index>=65536||Instant::now()>=deadline{return Err("Process inventory exceeded its budget.".into());}
            let entry=entry.map_err(|_|"Process inventory incomplete.")?;
            let file_name = entry.file_name();
            let Ok(pid) = file_name.to_string_lossy().parse::<u32>() else {
                continue;
            };
            if pid == own_pid || pid <= 1 {
                continue;
            }
            let argv0 = (||{
                use std::io::Read;
                let file=std::fs::File::open(format!("/proc/{pid}/cmdline")).ok()?;
                let mut raw=Vec::new();
                file.take(4097).read_to_end(&mut raw).ok()?;
                let end=raw.iter().position(|v|*v==0)?;
                String::from_utf8(raw[..end].to_vec()).ok()
            })();
            let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
            let mut candidates: Vec<String> = argv0
                .as_deref()
                .and_then(|command| command.rsplit('/').next().map(str::to_owned))
                .into_iter()
                .collect();
            if let Some(path) = exe.as_deref() {
                if let Some(basename) = path
                    .to_str()
                    .and_then(|path| path.rsplit('/').next().map(str::to_owned))
                {
                    candidates.push(basename);
                }
            }
            if candidates
                .into_iter()
                .any(|basename| strip_deleted(&basename).eq_ignore_ascii_case(&wanted))
            {
                running = true;
                pids.push(pid);
                if launch_path.is_none() {
                    launch_path = exe
                        .as_deref()
                        .and_then(|path| path.to_str())
                        .map(str::to_owned);
                }
            }
        }
        Ok(LinuxState {
            running,
            launch_path,
            pids,
        })
    }

    fn terminate(state: &LinuxState,identifier:&str)->Result<(),String>{
        use std::{fs,os::{fd::{FromRawFd,AsRawFd,OwnedFd},unix::fs::MetadataExt}};
        // Open pidfds before checking exact current executable ownership.
        // No basename-only signals or PID-reuse races on supported kernels.
        let mut handles=Vec::new();
        let deadline=Instant::now()+QUIT_TIMEOUT;
        let canonical=crate::direct_linux::canonical_installed_id(identifier,deadline)?;
        if state.pids.len()>128{return Err("Too many matching processes; close the application manually.".into());}
        for pid in &state.pids{
            if Instant::now()>=deadline{return Err("Process ownership review exceeded its budget; close the application manually.".into());}
            let fd=unsafe{libc::syscall(libc::SYS_pidfd_open,*pid as libc::pid_t,0)};
            if fd<0{return Err("Exact process signaling unavailable; close the application manually.".into());}
            let fd=unsafe{OwnedFd::from_raw_fd(fd as i32)};
            let root=format!("/proc/{pid}");
            if fs::metadata(&root).map_err(|_|"Process changed.")?.uid()!=unsafe{libc::geteuid()}{return Err("Matching process belongs to another user.".into());}
            let path=fs::read_link(format!("{root}/exe")).map_err(|_|"Process executable unavailable.")?;
            if !path.is_absolute()||crate::direct_linux::identify_path_until(&path,deadline)?!=canonical{return Err("Matching process ownership is not exact; close the application manually.".into());}
            handles.push(fd);
        }
        if Instant::now()>=deadline{return Err("Process ownership review exceeded its budget; close the application manually.".into());}
        for fd in handles{
            if unsafe{libc::syscall(libc::SYS_pidfd_send_signal,fd.as_raw_fd(),libc::SIGTERM,std::ptr::null::<libc::siginfo_t>(),0)}<0{return Err("Graceful signal request failed; review running state.".into());}
        }
        Ok(())
    }

    pub(super) fn running(process_name: &str,identifier:Option<&str>) -> Result<RunningAppState, String> {
        let state = detect(process_name)?;
        if let Some(id)=identifier.filter(|_|state.running){
            use std::{fs,os::unix::fs::MetadataExt};
            let deadline=Instant::now()+QUIT_TIMEOUT;
            let canonical=crate::direct_linux::canonical_installed_id(id,deadline)?;
            if state.pids.len()>128{return Err("Matching process inventory is ambiguous.".into());}
            for pid in &state.pids{
                if Instant::now()>=deadline{return Err("Process ownership review exceeded its budget.".into());}
                let root=format!("/proc/{pid}");
                if fs::metadata(&root).map_err(|_|"Process changed.")?.uid()!=unsafe{libc::geteuid()}{return Err("Matching process belongs to another user.".into());}
                let path=fs::read_link(format!("{root}/exe")).map_err(|_|"Process executable unavailable.")?;
                if crate::direct_linux::identify_path_until(&path,deadline)?!=canonical{return Err("Matching process does not belong to the tracked package.".into());}
            }
        }
        Ok(RunningAppState {
            running: state.running,
            launch_path: state.launch_path,
            is_self: false,
        })
    }

    pub(super) fn quit(process_name: &str,identifier:&str) -> Result<bool, String> {
        let state = detect(process_name)?;
        if !state.running {
            return Ok(true);
        }
        terminate(&state,identifier)?;
        let budget = TimeBudget::start();
        loop {
            if !detect(process_name)?.running {
                return Ok(true);
            }
            if budget.expired() {
                return Ok(false);
            }
            std::thread::sleep(next_poll_sleep(&budget));
        }
    }

    fn spawn_detached(
        path: &str,
        arguments: &[String],
        environment: &[(String, String)],
    ) -> Result<bool, String> {
        let mut command = Command::new(path);
        command
            .args(arguments)
            .envs(
                environment
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str())),
            )
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(true)
    }

    pub(super) fn open(
        _process_name: &str,
        launch_path: Option<&str>,
        arguments: &[String],
        environment: &[(String, String)],
    ) -> Result<bool, String> {
        let path = launch_path
            .filter(|path| Path::new(path).is_file())
            .map(str::to_owned)
            .ok_or_else(|| {
                "The app executable could not be found, so it could not be opened. If this is an AppImage, make sure it is on PATH.".to_owned()
            })?;
        spawn_detached(&path, arguments, environment)
    }
}

#[cfg(target_os = "linux")]
use platform::{open as open_linux, quit as quit_linux, running as running_linux};
