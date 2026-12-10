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
    if crate::direct_linux::identify_path(&path)?!=identifier{return Err("Native executable ownership does not match the tracked identifier.".into());}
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
    launch_arguments: Option<String>,
    launch_environment: Option<String>,
) -> Result<bool, String> {
    let own_identifier = app.config().identifier.clone();
    let own_name = app.package_info().name.clone();
    tauri::async_runtime::spawn_blocking(move || {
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
        let row=current_direct_source(&app,&source_id,&name,app_identifier.as_deref())?;
        if row["launchArguments"].as_str()!=launch_arguments.as_deref()||row["launchEnvironment"].as_str()!=launch_environment.as_deref(){return Err("Saved launch options changed.".into());}
        let identifier=app_identifier.as_deref().ok_or("Native identity unavailable.")?;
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

fn running_state(app_name: &str, #[cfg_attr(not(target_os = "macos"), allow(unused_variables))] app_identifier: Option<&str>) -> Result<RunningAppState, String> {
    #[cfg(target_os = "macos")]
    {
        return running_macos(app_name, app_identifier);
    }
    #[cfg(target_os = "windows")]
    {
        return running_windows(app_name);
    }
    #[cfg(target_os = "linux")]
    {
        return running_linux(app_name);
    }
    #[allow(unreachable_code)]
    Err("App state detection is not supported on this operating system.".into())
}

fn quit_app(app_name: &str, #[cfg_attr(not(target_os = "macos"), allow(unused_variables))] app_identifier: Option<&str>) -> Result<bool, String> {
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
        .to_lowercase()
        .contains(&format!("{}/Contents/", bundle_path.trim_end_matches('/')).to_lowercase())
}

#[cfg(any(target_os = "macos", test))]
fn bundle_from_command(command: &str) -> Option<String> {
    let haystack = command.to_lowercase();
    let index = haystack.find(".app/contents")? + ".app".len();
    let start = haystack[..index].find('/')?;
    Some(command[start..index].to_owned())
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

    fn bundle_candidates(app_name: &str, app_identifier: Option<&str>) -> Vec<String> {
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
        if let Some(identifier) = app_identifier {
            bundles.extend(bundle_candidates_from_identifier(identifier));
        }
        bundles
    }

    fn bundle_candidates_from_identifier(identifier: &str) -> Vec<String> {
        let Ok(output) = Command::new("mdfind")
            .arg(format!("kMDItemCFBundleIdentifier == '{identifier}'"))
            .output()
        else {
            return Vec::new();
        };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|path| path.ends_with(".app") && Path::new(path).is_dir())
            .map(str::to_owned)
            .collect()
    }

    fn detect(app_name: &str, app_identifier: Option<&str>) -> Result<MacosState, String> {
        let bundles = bundle_candidates(app_name, app_identifier);
        let mut running = false;
        let mut launch_path = None;
        let mut pids = Vec::new();
        let Ok(rows) = Command::new("ps")
            .args(["axww", "-o", "pid=,command="])
            .output()
            .map(|output| parse_ps_rows(&String::from_utf8_lossy(&output.stdout)))
        else {
            return Err("Could not list running processes with ps.".into());
        };
        for (pid, command) in rows {
            let mut matched = bundles
                .iter()
                .find(|bundle| bundle_matches_command(&command, bundle))
                .cloned();
            if matched.is_none() {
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
        let _path=exact_native_launch_path(identifier)?;
        let state = detect(app_name, app_identifier)?;
        if !state.running {
            return Ok(true);
        }
        let script=format!("tell application id \"{identifier}\" to quit");
        crate::package_managers::query::run(Path::new("/usr/bin/osascript"),&["-e".into(),script],Instant::now()+QUIT_TIMEOUT,false,None)?;
        let budget = TimeBudget::start();
        loop {
            if !detect(app_name, app_identifier)?.running {
                return Ok(true);
            }
            if budget.expired() {
                return Ok(false);
            }
            std::thread::sleep(next_poll_sleep(&budget));
        }
    }

    pub(super) fn open(
        app_identifier: Option<&str>,
        launch_path: Option<&str>,
        arguments: &[String],
        environment: &[(String, String)],
    ) -> Result<bool, String> {
        let bundle = launch_path
            .filter(|path| Path::new(path).join("Contents").is_dir())
            .map(str::to_owned)
            .or_else(|| {
                app_identifier.and_then(|identifier| {
                    bundle_candidates_from_identifier(identifier)
                        .into_iter()
                        .next()
                })
            })
            .ok_or_else(|| {
                "The app bundle could not be found, so it could not be opened.".to_owned()
            })?;
        let mut command = Command::new("open");
        command.arg(&bundle);
        if !arguments.is_empty() {
            command.arg("--args").args(arguments);
        }
        command.envs(
            environment
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        let output = command.output().map_err(|error| error.to_string())?;
        if output.status.success() {
            Ok(true)
        } else {
            Err(format!(
                "Opening the app failed with status {}.",
                output.status.code().unwrap_or(-1)
            ))
        }
    }
}

#[cfg(target_os = "macos")]
use platform::{open as open_macos, quit as quit_macos, running as running_macos};

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const REGISTRY_UNINSTALL_ROOTS: [&str; 3] = [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ];

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", "-"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| error.to_string())?;
        {
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| "PowerShell stdin is unavailable.".to_owned())?;
            stdin
                .write_all(script.as_bytes())
                .map_err(|error| error.to_string())?;
        }
        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "PowerShell exited with status {}; {}",
                output.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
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

    fn exact_processes(path:&str,close:bool)->Result<Vec<PsProcess>,String>{
        let path=powershell_single_quoted(path);
        let action=if close{"[void]$p.CloseMainWindow();"}else{""};
        let script=format!("$ErrorActionPreference='Stop';[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false);$expected={path}; Get-Process | ForEach-Object {{ $p=$_; try {{ if($p.Path -and [string]::Equals($p.Path,$expected,[StringComparison]::OrdinalIgnoreCase)){{ {action} \"$($p.Id)|$($p.Path)\" }} }} catch {{}} }}");
        let system=std::env::var_os("SystemRoot").map(std::path::PathBuf::from).ok_or("Windows directory unavailable.")?;
        let exe=system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let output=crate::package_managers::query::run(&exe,&["-NoLogo".into(),"-NoProfile".into(),"-NonInteractive".into(),"-Command".into(),script],Instant::now()+Duration::from_secs(10),false,None)?;
        Ok(windows_rows_from_output(&output))
    }

    pub(super) fn running(process_name: &str) -> Result<RunningAppState, String> {
        let rows = running_rows(process_name)?;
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
        let path=exact_native_launch_path(identifier)?;
        if exact_processes(&path,false)?.is_empty(){return Ok(true);}
        exact_processes(&path,true)?;
        let budget = TimeBudget::start();
        loop {
            if exact_processes(&path,false)?.is_empty() {
                return Ok(true);
            }
            if budget.expired() {
                return Ok(false);
            }
            std::thread::sleep(next_poll_sleep(&budget));
        }
    }

    fn registry_launch_path(app_identifier: Option<&str>) -> Option<String> {
        let identifier = app_identifier?;
        for root in REGISTRY_UNINSTALL_ROOTS {
            let output = Command::new("reg")
                .args([
                    "query",
                    &format!(r"{root}\{identifier}"),
                    "/v",
                    "DisplayIcon",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .ok()?;
            if !output.status.success() {
                continue;
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            let Some(line) = stdout.lines().find(|line| line.contains("DisplayIcon")) else {
                continue;
            };
            let Some(value) = line.splitn(2, "REG_SZ").nth(1) else {
                continue;
            };
            let value = value.trim();
            let candidate = match value.rsplit_once(',') {
                Some((path, parameter)) if !parameter.trim().is_empty() => path,
                _ => value,
            };
            if Path::new(candidate.trim()).is_file() {
                return Some(candidate.trim().to_owned());
            }
        }
        None
    }

    pub(super) fn open(
        app_identifier: Option<&str>,
        launch_path: Option<&str>,
        arguments: &[String],
        environment: &[(String, String)],
    ) -> Result<bool, String> {
        let executable = launch_path
            .filter(|path| Path::new(path).is_file())
            .map(str::to_owned)
            .or_else(|| registry_launch_path(app_identifier))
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
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Ok(pid) = file_name.to_string_lossy().parse::<u32>() else {
                continue;
            };
            if pid == own_pid || pid <= 1 {
                continue;
            }
            let argv0 = std::fs::read_to_string(format!("/proc/{pid}/cmdline"))
                .ok()
                .and_then(|cmdline| cmdline.split('\0').next().map(|command| command.to_owned()));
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
        if state.pids.len()>128{return Err("Too many matching processes; close the application manually.".into());}
        for pid in &state.pids{
            let fd=unsafe{libc::syscall(libc::SYS_pidfd_open,*pid as libc::pid_t,0)};
            if fd<0{return Err("Exact process signaling unavailable; close the application manually.".into());}
            let fd=unsafe{OwnedFd::from_raw_fd(fd as i32)};
            let root=format!("/proc/{pid}");
            if fs::metadata(&root).map_err(|_|"Process changed.")?.uid()!=unsafe{libc::geteuid()}{return Err("Matching process belongs to another user.".into());}
            let path=fs::read_link(format!("{root}/exe")).map_err(|_|"Process executable unavailable.")?;
            if !path.is_absolute()||crate::direct_linux::identify_path(&path)?!=identifier{return Err("Matching process ownership is not exact; close the application manually.".into());}
            handles.push(fd);
        }
        for fd in handles{
            if unsafe{libc::syscall(libc::SYS_pidfd_send_signal,fd.as_raw_fd(),libc::SIGTERM,std::ptr::null::<libc::siginfo_t>(),0)}<0{return Err("Graceful signal request failed; review running state.".into());}
        }
        Ok(())
    }

    pub(super) fn running(process_name: &str) -> Result<RunningAppState, String> {
        let state = detect(process_name)?;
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

    fn which_launch_path(process_name: &str) -> Option<String> {
        let output = Command::new("which").arg(process_name).output().ok()?;
        if !output.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!path.is_empty()).then_some(path)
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
        process_name: &str,
        launch_path: Option<&str>,
        arguments: &[String],
        environment: &[(String, String)],
    ) -> Result<bool, String> {
        let path = launch_path
            .filter(|path| Path::new(path).exists())
            .map(str::to_owned)
            .or_else(|| which_launch_path(process_name))
            .ok_or_else(|| {
                "The app executable could not be found, so it could not be opened. If this is an AppImage, make sure it is on PATH.".to_owned()
            })?;
        spawn_detached(&path, arguments, environment)
    }
}

#[cfg(target_os = "linux")]
use platform::{open as open_linux, quit as quit_linux, running as running_linux};
