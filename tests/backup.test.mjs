import test from "node:test";
import assert from "node:assert/strict";
import { createBackup, parseBackup, parseGistId, restoreSources, restoreLibraryPreferences, maxBackupBytes, maxBackupSources } from "../src/lib/backup.ts";

function fixture() {
  return {
    format: "updainium-backup", version: 1, exportedAt: "2026-10-12T00:00:00.000Z",
    settings: { backgroundEnabled: true, startOnLogin: false },
    sources: [{ id: "app-1", repo: "owner/app", url: "https://github.com/owner/app", assetArchitecture: "auto" }],
  };
}

test("shared gist imports accept IDs and GitHub URLs but reject other hosts and paths", () => {
  assert.equal(parseGistId(" abc123 "), "abc123");
  assert.equal(parseGistId("https://gist.github.com/alice/abc123#file-updainium-settings-json"), "abc123");
  assert.equal(parseGistId("https://gist.github.com/abc123"), "abc123");
  for (const input of ["https://livrasand.com/alice/abc123", "https://token@gist.github.com/alice/abc123", "../abc", "not-an-id", "https://gist.github.com/"]) {
    assert.throws(() => parseGistId(input));
  }
});

test("exports portable app preferences and omits credentials and local caches", () => {
  const source = { ...fixture().sources[0], appIdentifier: "org.app", assetExtension: ".dmg",
    launchArguments: "--ozone-platform=wayland",
    launchEnvironment: "ELECTRON_OZONE_PLATFORM_HINT=auto",
    assetPattern: "^app_.*\\.dmg$", assetPatternMode: "regex",
    downloadPath: "/Users/alice/cache/app.dmg", version: "v1", assetUrl: "https://host/file",
    token: "DO-NOT-EXPORT", downloadedSha256: "cached-hash" };
  const values = { "updainium.sources.v1": JSON.stringify([source]), "updainium.background.v1": "true", "github-token": "DO-NOT-EXPORT" };
  const backup = createBackup({
    sources: JSON.parse(values["updainium.sources.v1"]),
    backgroundEnabled: values["updainium.background.v1"] === "true",
  }, true);
  const text = JSON.stringify(backup);
  assert.equal(backup.version, 2);
  assert.equal(backup.settings.startOnLogin, false);
  assert.equal(backup.settings.backgroundEnabled, false);
  assert.equal(backup.sources[0].appIdentifier, undefined);
  assert.equal(backup.sources[0].trackingOnly, true);
  assert.equal(backup.sources[0].launchArguments, undefined);
  assert.equal(backup.sources[0].launchEnvironment, undefined);
  assert.equal(backup.sources[0].assetExtension, ".dmg");
  assert.equal(backup.sources[0].assetPattern, "^app_.*\\.dmg$");
  assert.equal(backup.sources[0].assetPatternMode, "regex");
  for (const forbidden of ["DO-NOT-EXPORT", "downloadPath", "cached-hash", "assetUrl", '"version":"v1"']) {
    assert.ok(!text.includes(forbidden));
  }
  assert.deepEqual(parseBackup(text), backup);
});

test("rejects unsupported, malformed, duplicate, and oversized backups", () => {
  const invalid = [
    { ...fixture(), version: 3 },
    { ...fixture(), format: "other" },
    { ...fixture(), settings: { backgroundEnabled: "true", startOnLogin: false } },
    { ...fixture(), sources: [null] },
    { ...fixture(), sources: [{ ...fixture().sources[0], url: "http://github.com/owner/app" }] },
    { ...fixture(), sources: [{ ...fixture().sources[0], url: "https://token@github.com/owner/app" }] },
    { ...fixture(), sources: [{ ...fixture().sources[0], assetArchitecture: "bad" }] },
    { ...fixture(), sources: [{ ...fixture().sources[0], appIdentifier: 42 }] },
    { ...fixture(), sources: [...fixture().sources, ...fixture().sources] },
    { ...fixture(), sources: Array.from({ length: maxBackupSources + 1 }, (_, i) => ({
      id: `app-${i}`, repo: `owner/app-${i}`, url: `https://github.com/owner/app-${i}`,
    })) },
  ];
  for (const value of invalid) assert.throws(() => parseBackup(JSON.stringify(value)));
  assert.throws(() => parseBackup("{broken"));
  assert.throws(() => parseBackup("x".repeat(maxBackupBytes + 1)), /5 MB/);
  assert.throws(() => parseBackup(JSON.stringify({
    ...fixture(),
    sources: Array.from({ length: maxBackupSources + 1 }, (_, i) => ({
      id: `app-${i}`, repo: `owner/app-${i}`, url: `https://github.com/owner/app-${i}`,
    })),
  })), new RegExp(String(maxBackupSources)));
  assert.equal(parseBackup(JSON.stringify({
    ...fixture(),
    sources: Array.from({ length: maxBackupSources }, (_, i) => ({
      id: `app-${i}`, repo: `owner/app-${i}`, url: `https://github.com/owner/app-${i}`,
    })),
  })).sources.length, maxBackupSources);
});

test("imported unknown OAuth and token fields never reach restored settings", () => {
  const incoming = { ...fixture(), oauth: { access_token: "private", refresh_token: "private-refresh" },
    settings: { ...fixture().settings, githubToken: "private" },
    sources: [{ ...fixture().sources[0], device_code: "private-code", downloadPath: "/old/machine" }] };
  const parsed = parseBackup(JSON.stringify(incoming));
  const restored = restoreSources(parsed, [], "replace");
  const output = JSON.stringify({ parsed, restored });
  assert.ok(!output.includes("private"));
  assert.ok(!output.includes("downloadPath"));
  assert.deepEqual(parsed.settings, { backgroundEnabled: false, startOnLogin: false });
});

test("merge keeps existing app details, skips matching URLs, and resolves ID collisions", () => {
  const backup = parseBackup(JSON.stringify(fixture()));
  const existing = [{ id: "different-id", url: backup.sources[0].url, version: "v2", downloadPath: "/local/file" }];
  assert.deepEqual(restoreSources(backup, existing, "merge"), existing);
  const collision = [{ id: "app-1", url: "https://github.com/other/app", version: "v3" }];
  const merged = restoreSources(backup, collision, "merge");
  assert.equal(merged.length, 2);
  assert.deepEqual(merged[0], collision[0]);
  assert.notEqual(merged[1].id, "app-1");
  assert.equal(merged[1].url, backup.sources[0].url);
  assert.equal(backup.sources[0].id, "app-1");
});

test("replace discards old apps and restores fields accepted by the app catalog", () => {
  const backup = parseBackup(JSON.stringify(fixture()));
  const restored = restoreSources(backup, [{ id: "old", url: "https://host/other/app" }], "replace");
  assert.equal(restored.length, 1);
  assert.equal(restored[0].id, "app-1");
  for (const key of ["version", "assetName", "assetUrl", "checkedAt", "error"]) assert.equal(restored[0][key], "");
  assert.deepEqual(restoreSources({ ...backup, sources: [] }, restored, "replace"), []);
  assert.throws(() => restoreSources(backup, [null], "merge"), /local app catalog/);
});

test("backup preserves release preferences and rejects credential-bearing URL parameters", () => {
  const source = {...fixture().sources[0],updateChannel:"pre-release",skippedVersion:"v2",ignoredUntil:"2027-01-01",ignoreIndefinitely:false};
  const backup = parseBackup(JSON.stringify({...fixture(),sources:[source]}));
  const [restored] = restoreSources(backup, [], "replace");
  assert.equal(restored.updateChannel,"pre-release");
  assert.equal(restored.skippedVersion,"v2");
  assert.equal(restored.ignoredUntil,"2027-01-01");
  assert.equal(restored.ignoreIndefinitely,false);
  assert.throws(() => parseBackup(JSON.stringify({...fixture(),sources:[{...source,url:source.url+"?token=private"}]})));
});

test("legacy backups cannot import machine paths, credentials, or execution preferences", () => {
  const input = fixture();
  input.settings.plugins = { custom: { token: "secret-value" }, updateChecks: { prefetch: true }, favorites: ["app-1", "unknown"] };
  input.settings.mainBackups = { alice: "private-gist" };
  Object.assign(input.sources[0], { portableDirectory: "C:/private", portableExecutable: "evil.exe", launchEnvironment: "TOKEN=secret-value", launchArguments: "--secret=secret-value" });
  const parsed = parseBackup(JSON.stringify(input));
  assert.deepEqual(parsed.settings.plugins, { favorites: ["app-1"] });
  assert.equal(parsed.settings.backgroundEnabled, false);
  for (const text of ["secret-value","private-gist","C:/private","evil.exe"]) assert.ok(!JSON.stringify(parsed).includes(text));
});

test("portable preferences remap IDs on merge, without replacing local automation", () => {
  const backup = createBackup({ sources: fixture().sources, backgroundEnabled: true,
    portableRollbackRetention: 3, plugins: { favorites: ["app-1"], libraryOrganization: { categories: ["Tools"], assignments: {"app-1":["Tools"]}, tags: {"app-1":["work"]} }, updateChecks: { prefetch: true } } });
  const local = [{id:"local-id",url:"https://github.com/OWNER/APP/"}];
  assert.deepEqual(restoreSources(backup,local,"merge"),local);
  const prefs = restoreLibraryPreferences(backup,local,{updateChecks:{prefetch:false}},"merge");
  assert.deepEqual(prefs.favorites,["local-id"]);
  assert.deepEqual(prefs.libraryOrganization,{categories:["Tools"],assignments:{"local-id":["Tools"]},tags:{"local-id":["work"]}});
  assert.deepEqual(prefs.updateChecks,{prefetch:false});
  assert.equal(backup.settings.portableRollbackRetention,3);
  assert.throws(()=>parseBackup(JSON.stringify({...backup,settings:{...backup.settings,portableRollbackRetention:6}})));
});

test("replacement preserves matching local ownership and never reuses unrelated IDs", () => {
  const backup = parseBackup(JSON.stringify(fixture()));
  const local = [{id:"local-1",url:"https://github.com/OWNER/APP/",portableDirectory:"D:/Apps/Example",launchEnvironment:"TOKEN=local"},
    {id:"app-1",url:"https://github.com/owner/other",portableDirectory:"D:/Apps/Other"}];
  const [matching] = restoreSources(backup,local,"replace");
  assert.equal(matching.id,"local-1");
  assert.equal(matching.portableDirectory,"D:/Apps/Example");
  assert.equal(matching.launchEnvironment,"TOKEN=local");
  const [unrelated] = restoreSources(backup,[local[1]],"replace");
  assert.notEqual(unrelated.id,"app-1");
  assert.equal(unrelated.portableDirectory,undefined);
});

test("rejects prototype and control-character identities in imported backups", () => {
  for (const id of ["__proto__","constructor","prototype","a\u0000b","toString","hasOwnProperty","a/b","a".repeat(129)]) {
    assert.throws(()=>parseBackup(JSON.stringify({...fixture(),sources:[{...fixture().sources[0],id}]})));
  }
});

test("backup projects portable schedule choices but activation is separately opt-in",()=>{
const input=createBackup({sources:fixture().sources,backgroundEnabled:false,plugins:{nativeManagers:["apt"],updateChecks:{interval:"daily",prefetch:true,notifications:true,apps:{"app-1":{interval:"weekly",notify:true,prefetch:true}},attempts:{"app-1":1}}}});
assert.deepEqual(input.settings.plugins,{updateChecks:{interval:"daily",apps:{"app-1":{interval:"weekly"}}}});
const local=[{id:"local",url:input.sources[0].url}],preferences={updateChecks:{interval:"disabled",prefetch:false,apps:{local:{notify:false}}}};
assert.deepEqual(restoreLibraryPreferences(input,local,preferences,"replace"),preferences);
assert.deepEqual(restoreLibraryPreferences(input,local,preferences,"replace",true).updateChecks,{interval:"daily",prefetch:false,apps:{local:{notify:false,interval:"weekly"}}});});

test("backup rejects coerced architecture or pattern fields",()=>{const value=fixture();assert.throws(()=>parseBackup(JSON.stringify({...value,sources:[{...value.sources[0],assetArchitecture:["auto"]}]})));assert.throws(()=>parseBackup(JSON.stringify({...value,sources:[{...value.sources[0],assetPatternMode:["exact"]}]})));});

test("replacing a catalog cannot silently downgrade an existing private repository to public access",()=>{
  const backup=parseBackup(JSON.stringify(fixture()));
  const local={...backup.sources[0],id:"local-private",privateProvider:"github"};
  const [restored]=restoreSources(backup,[local],"replace");
  assert.equal(restored.id,"local-private");
  assert.equal(restored.privateProvider,"github");
});

test("backup rejects case-equivalent Windows native duplicates while preserving separate scopes",()=>{const native=(id,scope,entry)=>({id:entry,repo:"winget/"+id,url:"pkg://winget/"+id+"?source=winget&scope="+scope,packageIdentity:{manager:"winget",id,source:"winget",scope}});const a=native("Vendor.App","user","a"),b=native("vendor.app","user","b");assert.throws(()=>parseBackup(JSON.stringify({...fixture(),sources:[a,b]})));assert.equal(parseBackup(JSON.stringify({...fixture(),sources:[a,native("vendor.app","machine","b")]})).sources.length,2);});

test("replacement never overwrites an existing local app binding or transfers its execution options to another identity",()=>{
  const backup=parseBackup(JSON.stringify({...fixture(),sources:[{...fixture().sources[0],appIdentifier:"foreign.id"}]}));
  const local={...backup.sources[0],id:"local",appIdentifier:"local.id",launchEnvironment:"TOKEN=local",lastKnownInstalledVersion:"1"};
  const [restored]=restoreSources(backup,[local],"replace");
  assert.equal(restored.appIdentifier,"local.id");
  assert.equal(restored.launchEnvironment,"TOKEN=local");
  assert.equal(restored.lastKnownInstalledVersion,"1");
  const [unbound]=restoreSources(backup,[{...local,appIdentifier:undefined,portableDirectory:"C:/Apps/Test"}],"replace");
  assert.equal(unbound.appIdentifier,undefined);
});
test("restore rejects ambiguous local ownership and combined oversize catalogs",()=>{
  const backup=parseBackup(JSON.stringify(fixture()));
  const local=[{id:"one",url:backup.sources[0].url},{id:"two",url:backup.sources[0].url.toUpperCase()}];
  assert.throws(()=>restoreSources(backup,local,"replace"),/Multiple local entries/);
  assert.throws(()=>restoreSources(backup,local,"merge"),/Multiple local entries/);
  const full=Array.from({length:maxBackupSources},(_,i)=>({id:"local-"+i,url:"https://github.com/local/app-"+i}));
  assert.throws(()=>restoreSources(backup,full,"merge"));
  assert.equal(restoreSources(backup,[{id:"old",url:"bad legacy URL"}],"replace").length,1);
});
test("replace without portable labels removes orphaned local label references",()=>{
  const backup=parseBackup(JSON.stringify(fixture()));
  const result=restoreLibraryPreferences(backup,[{id:"app-1",url:backup.sources[0].url}],{favorites:["old","app-1"],pinned:["old"],libraryOrganization:{categories:["Tools"],assignments:{old:["Tools"],"app-1":["Tools"]},tags:{old:["work"]}}},"replace");
  assert.deepEqual(result.favorites,["app-1"]);
  assert.deepEqual(result.pinned,[]);
  assert.deepEqual(result.libraryOrganization,{categories:["Tools"],assignments:{"app-1":["Tools"]},tags:{}});
});

test("cross-device restore preserves the package selection of an existing managed installation",()=>{
  const backup=parseBackup(JSON.stringify({...fixture(),sources:[{...fixture().sources[0],assetExtension:".dmg",assetArchitecture:"aarch64",assetPattern:"app-macos-arm64.dmg",assetPatternMode:"exact",versionExtractionSource:"asset",versionExtractionPattern:"(mac-.*)",updateChannel:"beta"}]}));
  const local={id:"local",url:backup.sources[0].url,portableDirectory:"/home/user/app",portableExecutable:"bin/app",assetExtension:".tar.gz",assetArchitecture:"x86_64",assetPattern:"app-linux-x64.tar.gz",assetPatternMode:"exact",versionExtractionSource:"tag",versionExtractionPattern:"(v[0-9]+)"};
  const [restored]=restoreSources(backup,[local],"replace");
  for(const key of ["portableDirectory","portableExecutable","assetExtension","assetArchitecture","assetPattern","assetPatternMode","versionExtractionSource","versionExtractionPattern"])assert.equal(restored[key],local[key],key);
  assert.equal(restored.updateChannel,"beta");
  const [newSource]=restoreSources(backup,[],"replace");
  assert.equal(newSource.assetExtension,".dmg");
  assert.equal(newSource.portableDirectory,undefined);
  const [legacy]=restoreSources(backup,[{id:"legacy",url:local.url,portableDirectory:"/home/user/legacy"}],"replace");
  assert.equal(legacy.assetExtension,undefined);
  assert.equal(legacy.assetPattern,undefined);
});

test("portable backup classifications never recreate a device-local execution binding",()=>{
 const raw={...fixture().sources[0],portableDirectory:"C:/private/path",portableExecutable:"private.exe",installerDirectory:"C:/private/installer",appIdentifier:"private.native.id",installationOrigin:"manual",updateAuthority:"vendor",launchArguments:"--private"};
 const backup=createBackup({sources:[raw],backgroundEnabled:false,plugins:{localInventory:{entries:[{path:"private"}]},automaticUpdates:{enabled:true},automationJobs:[{id:"private"}]}});
 assert.equal(backup.sources[0].trackingOnly,true);
 assert.equal(backup.sources[0].installationOrigin,"manual");assert.equal(backup.sources[0].updateAuthority,"vendor");
 assert.ok(!JSON.stringify(backup).includes("private"));
 const [fresh]=restoreSources(backup,[],"replace");
 assert.equal(fresh.trackingOnly,true);assert.equal(fresh.appIdentifier,undefined);assert.equal(fresh.portableDirectory,undefined);assert.equal(fresh.version,"");
 const [local]=restoreSources(backup,[{...raw,installationOrigin:"updainium",updateAuthority:"updainium",trackingOnly:false}],"replace");
 assert.equal(local.portableDirectory,raw.portableDirectory);assert.equal(local.installationOrigin,"updainium");assert.equal(local.updateAuthority,"updainium");assert.equal(local.trackingOnly,undefined);
 const legacy=parseBackup(JSON.stringify({...fixture(),sources:[{...fixture().sources[0],appIdentifier:"foreign.id"}]}));
 assert.equal(legacy.sources[0].appIdentifier,undefined);assert.equal(legacy.sources[0].trackingOnly,true);
 const [restored]=restoreSources(legacy,[],"merge");assert.equal(restored.appIdentifier,undefined);assert.equal(restored.trackingOnly,true);
});


test("local detached signature policy never crosses backup or Gist restore boundaries",()=>{
 const raw=fixture();
 const rule={fingerprint:"a".repeat(40),signaturePath:"/home/alice/private.sig",keyringPath:"/home/alice/publisher.gpg"};
 raw.settings.plugins={detachedSignatures:{"app-1":rule}};
 const parsed=parseBackup(JSON.stringify(raw));
 assert.equal(parsed.settings.plugins?.detachedSignatures,undefined);
 const exported=createBackup({sources:raw.sources,plugins:raw.settings.plugins});
 assert.equal(exported.settings.plugins?.detachedSignatures,undefined);
 assert.equal(JSON.stringify(exported).includes("/home/alice"),false);
 assert.equal(restoreLibraryPreferences(parsed,raw.sources,{},"replace").detachedSignatures,undefined);
 assert.deepEqual(restoreLibraryPreferences(parsed,raw.sources,raw.settings.plugins,"merge").detachedSignatures,raw.settings.plugins.detachedSignatures);
});

test("rollback disk budget round trips without resetting older backups",()=>{
 const backup=createBackup({sources:fixture().sources,backgroundEnabled:false,portableRollbackRetention:3,portableRollbackBudgetGiB:48});
 assert.equal(backup.settings.portableRollbackBudgetGiB,48);
 assert.deepEqual(parseBackup(JSON.stringify(backup)),backup);
 assert.equal(parseBackup(JSON.stringify(fixture())).settings.portableRollbackBudgetGiB,undefined);
 for(const budget of [0,129,1.5,"16",null])assert.throws(()=>parseBackup(JSON.stringify({...backup,settings:{...backup.settings,portableRollbackBudgetGiB:budget}})));
});
test("replace preserves exact local URL spelling and both directions of credential scope",()=>{
 const original=fixture();
 const publicLocal={...original.sources[0],id:"local",url:"https://github.com/OWNER/APP/",repo:"github.com/OWNER/APP",portableDirectory:"D:/Apps/Example"};
 const privateBackup=parseBackup(JSON.stringify({...original,sources:[{...original.sources[0],privateProvider:"github"}]}));
 const [restored]=restoreSources(privateBackup,[publicLocal],"replace");
 assert.equal(restored.url,publicLocal.url);assert.equal(restored.repo,publicLocal.repo);
 assert.equal(restored.privateProvider,undefined);assert.equal(restored.portableDirectory,publicLocal.portableDirectory);
 const [privateLocal]=restoreSources(parseBackup(JSON.stringify(original)),[{...publicLocal,privateProvider:"github"}],"replace");
 assert.equal(privateLocal.privateProvider,"github");assert.equal(privateLocal.url,publicLocal.url);
});
test("legacy local-only paths never import a live execution route",()=>{
 const raw=fixture();raw.sources[0].portableDirectory="C:/App";
 const backup=parseBackup(JSON.stringify(raw));
 assert.equal(backup.sources[0].trackingOnly,true);
 assert.equal(restoreSources(backup,[],"replace")[0].trackingOnly,true);
});
test("replace revokes local unattended consent even without applying portable preferences",()=>{
 const backup=parseBackup(JSON.stringify({...fixture(),settings:{...fixture().settings,plugins:{favorites:["app-1"],updateChecks:{interval:"daily"}}}}));
 const local={...fixture().sources[0],id:"local"};
 const plugins={favorites:["removed","local"],automaticUpdates:{enabled:true},automationJobs:[{sourceId:"local"}],resumeSessions:{local:{}},detachedSignatures:{local:{fingerprint:"a"},removed:{fingerprint:"b"}},updateChecks:{interval:"disabled",apps:{local:{notify:false},removed:{notify:true}},attempts:{removed:1},notified:{removed:"v1"}}};
 const restored=restoreLibraryPreferences(backup,[local],plugins,"replace",false,false);
 for(const key of ["automaticUpdates","automationJobs","resumeSessions"])assert.equal(restored[key],undefined);
 assert.deepEqual(restored.favorites,["local"]);assert.deepEqual(restored.detachedSignatures,{local:{fingerprint:"a"}});
 assert.deepEqual(restored.updateChecks,{interval:"disabled",apps:{local:{notify:false}},attempts:{},notified:{}});
 assert.throws(()=>restoreSources(backup,[local,{...local,url:"https://github.com/a/b"}],"replace"),/Duplicate local application IDs/);
});

test("replace restore keeps matching interrupted review local while revoking all consent",()=>{
 const backup=fixture();
 const local={...backup.sources[0],id:"local"};
 const pendingAttempt={id:"attempt",from:"1",to:"2"};
 const plugins={automaticUpdates:{enabled:true,apps:{local:{binding:{},allowUnsigned:true,pendingAttempt},removed:{pendingAttempt},another:{binding:{}}}}};
 const restored=restoreLibraryPreferences(backup,[local],plugins,"replace",false,false);
 assert.deepEqual(restored.automaticUpdates,{enabled:false,apps:{local:{pendingAttempt}}});
 assert.equal(restoreLibraryPreferences(backup,[],plugins,"replace",false,false).automaticUpdates,undefined);
});


test("malformed restored release policies cannot silently disable filtering or ignore rules", () => {
  const raw = fixture();
  const backupWith = patch => JSON.stringify({...raw,sources:[{...raw.sources[0],...patch}]});
  for (const patch of [
    {assetPattern:"app(",assetPatternMode:"regex"},
    {assetPattern:"a".repeat(1025),assetPatternMode:"exact"},
    {releaseTagPattern:"("},
    {updateChannel:"custom"},
    {versionExtractionPattern:"no-capture"},
    {skippedVersion:"v1\u0000"},
    {skippedVersion:"x".repeat(1025)},
    {ignoredUntil:"not-a-date"},
    {ignoredUntil:42},
    {privateProvider:"github",url:"https://forge.example/owner/app"},
    {privateProvider:"github",url:"https://github.com:8443/owner/app"},
  ]) assert.throws(() => parseBackup(backupWith(patch)), JSON.stringify(patch));
  for (const version of [1,2]) {
    const valid=parseBackup(JSON.stringify({...raw,version,sources:[{...raw.sources[0],assetPattern:"app(",assetPatternMode:"exact",skippedVersion:"",ignoredUntil:""}]}));
    assert.equal(valid.sources[0].assetPattern,"app(");
    assert.equal(valid.sources[0].skippedVersion,undefined);
    assert.equal(valid.sources[0].ignoredUntil,undefined);
  }
  const valid=parseBackup(backupWith({updateChannel:"custom",releaseTagPattern:"^v",versionExtractionPattern:"(v[0-9]+)",skippedVersion:"v1",ignoredUntil:"2027-01-01",privateProvider:"github"}));
  assert.equal(valid.sources[0].skippedVersion,"v1");
  assert.equal(valid.sources[0].ignoredUntil,"2027-01-01");
  assert.equal(valid.sources[0].privateProvider,"github");
});

test("backup rejects private repository routes the native credential scope cannot represent",()=>{
 const raw=fixture();
 for(const patch of [{privateProvider:"github",url:"https://github.com/owner/app/releases"},{privateProvider:"gitea",url:"https://forge.example/group/sub/app"},{privateProvider:"gitlab",url:"https://forge.example/group//app"},{privateProvider:"gitlab",url:"https://forge.example/group/app%2Fother"}]){
  assert.throws(()=>parseBackup(JSON.stringify({...raw,sources:[{...raw.sources[0],...patch}]})));
 }
 const valid=parseBackup(JSON.stringify({...raw,sources:[{...raw.sources[0],privateProvider:"gitlab",url:"https://forge.example/group/sub/app"}]}));
 assert.equal(valid.sources[0].privateProvider,"gitlab");
 const bad={...raw.sources[0],privateProvider:"other"};
 assert.throws(()=>restoreSources(raw,[bad],"replace"));
});

test("replacement retains matching local installed normalization but never imports it or reuses stale evidence",()=>{
 const pattern="(\\d+\\.\\d+)";
 const source={...fixture().sources[0],versionExtractionSource:"asset",versionExtractionPattern:pattern};
 const backup=parseBackup(JSON.stringify({...fixture(),sources:[source]}));
 const known={tag:"build-old",version:"4.2",pattern,source:"asset"};
 const local={...source,id:"local",appIdentifier:"vendor.app",lastKnownInstalledVersion:"build-old",installedNormalization:known};
 assert.deepEqual(restoreSources(backup,[local],"replace")[0].installedNormalization,known);
 assert.deepEqual(restoreSources(backup,[local],"merge")[0].installedNormalization,known);
 assert.equal(restoreSources(backup,[],"replace")[0].installedNormalization,undefined);
 assert.equal(restoreSources(backup,[{...local,lastKnownInstalledVersion:"other"}],"replace")[0].installedNormalization,undefined);
 assert.equal(restoreSources(backup,[{...local,appIdentifier:undefined}],"replace")[0].installedNormalization,undefined);
 const changed=parseBackup(JSON.stringify({...fixture(),sources:[{...source,versionExtractionPattern:"(\\d+)"}]}));
 assert.equal(restoreSources(changed,[local],"replace")[0].installedNormalization,undefined);
});


test("portable repository input rejects control characters and native-incompatible byte lengths",()=>{
 const raw=fixture();
 for(const url of ["https://github.com/owner/a\tb"," https://github.com/owner/app","https://github.com/owner/app\u0085","https://github.com/owner/"+ "a".repeat(4096),"https://github.com/owner/"+ "é".repeat(2048),"https://github.com/owner/\ud800"]){
  assert.throws(()=>parseBackup(JSON.stringify({...raw,sources:[{...raw.sources[0],url}]})));
 }
 const url="https://forge.example:8443/group/subgroup/app";
 const backup=parseBackup(JSON.stringify({...raw,sources:[{...raw.sources[0],url}]}));
 assert.equal(backup.sources[0].url,url);
});
test("merge retains private catalog provenance without rebinding matching local entries",()=>{
 const raw=fixture();const source={...raw.sources[0],privateCatalogOrigin:true};
 const backup=parseBackup(JSON.stringify({...raw,sources:[source]}));
 const local={...raw.sources[0],id:"local",appIdentifier:"local.app",portableDirectory:"C:/Apps/Example",version:"local-version",assetPattern:"local"};
 const merged=restoreSources(backup,[local],"merge");
 assert.deepEqual(merged,[{...local,privateCatalogOrigin:true}]);assert.equal(local.privateCatalogOrigin,undefined);
 const exported=createBackup({sources:merged,backgroundEnabled:false});
 assert.equal(exported.sources[0].privateCatalogOrigin,true);assert.equal(exported.sources[0].portableDirectory,undefined);
 const plain=parseBackup(JSON.stringify(raw));
 assert.equal(restoreSources(plain,merged,"merge")[0].privateCatalogOrigin,true);
});

test("shared Gist import refuses historical revision links instead of silently importing latest",()=>{
 const rev="a".repeat(40);
 for(const input of ["https://gist.github.com/alice/abc123/"+rev,"https://gist.github.com/alice/abc123/anything","https://gist.github.com/alice//abc123","https://gist.github.com/alice/../abc123","https://gist.github.com/alice/abc123?revision="+rev])assert.throws(()=>parseGistId(input));
 assert.equal(parseGistId("https://gist.github.com/alice/abc123/#file-updainium-settings-json"),"abc123");
});


test("backup preserves release notes language without transferring model consent",()=>{
 const raw=fixture();
 const backup=createBackup({sources:raw.sources,backgroundEnabled:false,plugins:{releaseNotes:{language:"zh-CN",enabled:true,token:"synthetic"}}});
 assert.deepEqual(backup.settings.plugins.releaseNotes,{language:"zh-CN"});
 const old={releaseNotes:{language:"en",enabled:true,localOnly:"retain"}};
 const restored=restoreSources(backup,raw.sources,"merge");
 const next=restoreLibraryPreferences(backup,restored,old,"merge");
 assert.deepEqual(next.releaseNotes,{language:"zh-CN",enabled:false,localOnly:"retain"});
 assert.deepEqual(restoreLibraryPreferences(backup,restored,old,"merge",false,false).releaseNotes,old.releaseNotes);
 const same={releaseNotes:{language:"zh-CN",enabled:true}};
 assert.deepEqual(restoreLibraryPreferences(backup,restored,same,"merge").releaseNotes,same.releaseNotes);
 const parsed=parseBackup(JSON.stringify({...raw,settings:{...raw.settings,plugins:{releaseNotes:{language:"ru",enabled:false}}}}));
 assert.deepEqual(parsed.settings.plugins.releaseNotes,{language:"ru"});
 for(const language of ["unknown","https://example.com","ru\n",null]){
  const rejected=parseBackup(JSON.stringify({...raw,settings:{...raw.settings,plugins:{releaseNotes:{language,enabled:true}}}}));
  assert.equal(rejected.settings.plugins?.releaseNotes,undefined);
 }
});


test("portable library labels are bounded and normalized to the exact native export contract",()=>{
 const raw=fixture();
 const organization={categories:["Tools","tools",...Array.from({length:105},(_,i)=>"category"+i)],
  assignments:{"app-1":["TOOLS","Other"],missing:["Tools"]},
  tags:{"app-1":[" padded ","bad\nlabel","😀".repeat(33),"😀".repeat(32),"Инструменты",...Array.from({length:35},(_,i)=>"tag"+i)]}};
 const backup=createBackup({sources:raw.sources,backgroundEnabled:false,plugins:{libraryOrganization:organization}});
 const org=backup.settings.plugins.libraryOrganization;
 assert.equal(org.categories.length,100);
 assert.deepEqual(org.assignments,{"app-1":["Tools"]});
 assert.equal(org.tags["app-1"].length,30);
 assert.ok(org.tags["app-1"].includes("padded"));
 assert.ok(org.tags["app-1"].includes("😀".repeat(32)));
 assert.ok(org.tags["app-1"].includes("Инструменты"));
 assert.ok(!org.tags["app-1"].includes("😀".repeat(33)));
 assert.ok(!org.tags["app-1"].includes("bad\nlabel"));
 assert.deepEqual(parseBackup(JSON.stringify(backup)).settings.plugins.libraryOrganization,org);
});
