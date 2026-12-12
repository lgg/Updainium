import test from "node:test";
import assert from "node:assert/strict";
import { collectReleaseObservation, checkSourceFlow, pickRelease, selectReleaseAsset, sameReleaseAsset, fetchReleaseNotesForVersion } from "../src/lib/releaseCheck.ts";

const source = {
  id: "source-1",
  repo: "github.com/owner/repo",
  url: "https://github.com/owner/repo",
  version: "",
  assetName: "",
  assetUrl: "",
  checkedAt: "",
  error: "",
};

const platform = { os: "linux", arch: "x86_64" };

test("checkSourceFlow updates a tracked source when a matching release exists", async () => {
  const releasePayload = {
    tag_name: "v1.2.3",
    published_at: "2026-11-16T00:00:00.000Z",
    body: "Release notes",
    assets: [
      { name: "app-1.2.3-x86_64.AppImage", browser_download_url: "https://host/app.AppImage", digest: "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" },
    ],
  };

  const result = await checkSourceFlow(source, platform, {
    fetchReleaseMetadata: async () => releasePayload,
    fetchRepositoryIcon: async () => "https://icon",
    now: () => "2026-11-17T00:00:00.000Z",
  });

  assert.equal(result.ok, true);
  assert.equal(result.source.version, "v1.2.3");
  assert.equal(result.source.assetName, "app-1.2.3-x86_64.AppImage");
  assert.equal(result.source.assetUrl, "https://host/app.AppImage");
  assert.equal(result.source.releaseNotes, "Release notes");
  assert.equal(result.source.iconUrl, "https://icon");
  assert.equal(result.source.error, "");
  assert.equal(result.source.checkedAt, "2026-11-17T00:00:00.000Z");
});

test("checkSourceFlow records a useful error when no compatible asset exists", async () => {
  const releasePayload = {
    tag_name: "v1.2.3",
    assets: [{ name: "app-1.2.3.dmg", browser_download_url: "https://host/app.dmg" }],
  };

  const result = await checkSourceFlow(source, platform, {
    fetchReleaseMetadata: async () => releasePayload,
    now: () => "2026-11-17T00:00:00.000Z",
  });

  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /No release asset matched/);
  assert.equal(result.source.checkedAt, "2026-11-17T00:00:00.000Z");
  assert.match(result.source.error, /No release asset matched/);
});

test("checkSourceFlow keeps going when icon lookup fails", async () => {
  const releasePayload = {
    tag_name: "v1.0.0",
    assets: [{ name: "tool-linux-x86_64", browser_download_url: "https://host/tool" }],
  };

  const result = await checkSourceFlow(source, platform, {
    fetchReleaseMetadata: async () => releasePayload,
    fetchRepositoryIcon: async () => {
      throw new Error("icon failed");
    },
    now: () => "2026-11-17T00:00:00.000Z",
  });

  assert.equal(result.ok, true);
  assert.equal(result.source.version, "v1.0.0");
  assert.equal(result.source.iconUrl, undefined);
});

test("checkSourceFlow records metadata fetch failures", async () => {
  const result = await checkSourceFlow(source, platform, {
    fetchReleaseMetadata: async () => {
      throw new Error("network down");
    },
    now: () => "2026-11-17T00:00:00.000Z",
  });

  assert.equal(result.ok, false);
  assert.equal(result.error, "network down");
  assert.equal(result.source.error, "network down");
});

test("pickRelease passes a single payload through unchanged", () => {
  const single = { tag_name: "v1.0.0", prerelease: false };
  assert.equal(pickRelease(single, "stable"), single);
  assert.equal(pickRelease(single, "pre-release"), single);
});

test("pickRelease stable channel skips prereleases and picks latest", () => {
  const payload = [
    { tag_name: "v2.0.0-rc.1", prerelease: true, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v1.2.3", prerelease: false, published_at: "2026-11-15T00:00:00.000Z" },
    { tag_name: "v1.2.2", prerelease: false, published_at: "2026-11-10T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "stable");
  assert.equal(picked.tag_name, "v1.2.3");
});

test("pickRelease pre-release channel picks latest prerelease", () => {
  const payload = [
    { tag_name: "v2.0.0", prerelease: false, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v2.0.0-beta.1", prerelease: true, published_at: "2026-11-18T00:00:00.000Z" },
    { tag_name: "v1.2.3-alpha", prerelease: true, published_at: "2026-11-10T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "pre-release");
  assert.equal(picked.tag_name, "v2.0.0-beta.1");
});

test("pickRelease pre-release channel falls back to latest release when no prerelease", () => {
  const payload = [
    { tag_name: "v2.0.0", prerelease: false, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v1.2.3", prerelease: false, published_at: "2026-11-15T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "pre-release");
  assert.equal(picked.tag_name, "v2.0.0");
});

test("checkSourceFlow follows a custom regular expression pattern", async () => {
  const releasePayload = {
    tag_name: "v1.6.3",
    assets: [
      { name: "termix_linux_arm64_deb.deb", browser_download_url: "https://host/arm.deb" },
      { name: "termix_linux_x64_deb.deb", browser_download_url: "https://host/x64.deb" },
      { name: "termix_linux_x64_full_deb.deb", browser_download_url: "https://host/full.deb" },
    ],
  };
  const result = await checkSourceFlow(
    {
      ...source,
      assetExtension: ".deb",
      assetArchitecture: "x86_64",
      assetPattern: "^termix_linux_x64_deb\\.deb$",
      assetPatternMode: "regex",
    },
    platform,
    { fetchReleaseMetadata: async () => releasePayload },
  );
  assert.equal(result.ok, true);
  assert.equal(result.source.assetName, "termix_linux_x64_deb.deb");
});

test("checkSourceFlow follows an exact filename pattern", async () => {
  const assets = [
    { name: "termix_linux_x64_full_deb.deb", browser_download_url: "https://host/full.deb" },
    { name: "termix_linux_x64_deb.deb", browser_download_url: "https://host/x64.deb" },
  ];
  const result = await checkSourceFlow(
    {
      ...source,
      assetPattern: "Termix_Linux_X64_Deb.deb",
      assetPatternMode: "exact",
    },
    platform,
    { fetchReleaseMetadata: async () => ({ tag_name: "v1.6.3", assets }) },
  );
  assert.equal(result.ok, true);
  assert.equal(result.source.assetName, "termix_linux_x64_deb.deb");
});

test("a custom pattern never overrides the selected architecture", () => {
  const assets = [
    { name: "termix_linux_arm64_deb.deb", browser_download_url: "https://host/arm.deb" },
    { name: "termix_linux_x64_deb.deb", browser_download_url: "https://host/x64.deb" },
  ];
  assert.equal(
    selectReleaseAsset(
      { ...source, assetPattern: ".*_linux_arm64_deb\\.deb$", assetPatternMode: "regex", assetArchitecture: "x86_64" },
      assets,
      platform,
    ),
    undefined,
  );
  assert.equal(
    selectReleaseAsset(
      { ...source, assetPattern: "termix_linux_x64_deb.deb", assetPatternMode: "exact", assetArchitecture: "aarch64" },
      assets,
      platform,
    ),
    undefined,
  );
});

test("an invalid custom pattern fails instead of falling back", async () => {
  const result = await checkSourceFlow(
    { ...source, assetPattern: "termix(", assetPatternMode: "regex" },
    platform,
    {
      fetchReleaseMetadata: async () => ({
        tag_name: "v1.6.3",
        assets: [{ name: "termix_linux_x64_deb.deb", browser_download_url: "https://host/x64.deb" }],
      }),
    },
  );
  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /valid regular expression/);
});

test("pickRelease ignores drafts", () => {
  const payload = [
    { tag_name: "v2.0.0", prerelease: true, draft: true, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v1.2.3", prerelease: true, published_at: "2026-11-10T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "pre-release");
  assert.equal(picked.tag_name, "v1.2.3");
});

test("draft-only and empty release lists never become downloadable releases", () => {
  for (const channel of ["stable", "pre-release"]) {
    assert.throws(() => pickRelease([], channel));
    assert.throws(() => pickRelease([{tag_name:"v2", draft:true}], channel));
  }
});

test("selects the most recent matching Windows release from a split-platform feed", async () => {
  const source = {id:"leaf",repo:"lgg/leaf",url:"https://github.com/lgg/leaf",version:"",assetName:"",assetUrl:"",checkedAt:"",error:"",portableDirectory:"D:\\Apps\\Leaf",updateChannel:"pre-release",assetPattern:"Leaf-Windows-10-11-x64-Portable.zip",assetPatternMode:"exact"};
  const releases = [
    {tag_name:"v1.13.3-lgg.1-linux-rc.1",prerelease:true,published_at:"2026-12-09",assets:[{name:"Leaf-linux-x64.AppImage",browser_download_url:"https://example.com/linux"}]},
    {tag_name:"v1.13.3-lgg.1-windows-rc.1",prerelease:true,published_at:"2026-12-08",assets:[{name:"Leaf-Windows-10-11-x64-Portable.zip",browser_download_url:"https://example.com/windows.zip"}]},
  ];
  const deps = {fetchReleaseMetadata: async urls => {assert.match(urls[0], /\/releases\?per_page=100$/);return releases;}};
  const result = await checkSourceFlow(source,{os:"windows",arch:"x86_64"},deps);
  assert.equal(result.ok,true);
  assert.equal(result.source.version,releases[1].tag_name);
  assert.equal(result.source.assetName,"Leaf-Windows-10-11-x64-Portable.zip");
  const stable = await checkSourceFlow({...source,updateChannel:"stable"},{os:"windows",arch:"x86_64"},deps);
  assert.equal(stable.ok,false);
  assert.match(stable.error,/Pre-release/);
});

test("stable release discovery falls back only to a compatible non-draft stable release", async () => {
  const releases = [
    {tag_name:"v3",draft:true,assets:[{name:"app-win-x64.exe",browser_download_url:"https://example.com/draft.exe"}]},
    {tag_name:"v2",published_at:"2026-12-09",assets:[{name:"app-linux-x64.zip",browser_download_url:"https://example.com/linux.zip"}]},
    {tag_name:"v1",published_at:"2026-12-08",assets:[{name:"app-win-x64.exe",browser_download_url:"https://example.com/win.exe"}]}
  ];
  const result = await checkSourceFlow(source,{os:"windows",arch:"x86_64"},{fetchReleaseMetadata:async()=>releases});
  assert.equal(result.ok,true);
  assert.equal(result.source.version,"v1");
});

test("release flow uses the same registered provider as the application", async () => {
  const { registerProvider, resolveProvider, resetProviders } = await import("../src/lib/providers/registry.ts");
  const provider = {
    id: "fixture",
    match: url => url.hostname === "fixture.example",
    reference: url => ({ repo: "fixture.example/a/b", url: "https://fixture.example/a/b", repositoryPath: "a/b", provider: "fixture" }),
    repoApiUrl: () => "https://fixture.example/api/repo",
    releaseApiUrls: () => ["https://fixture.example/api/releases"],
    normalize: payload => payload,
  };
  registerProvider(provider);
  try {
    const customSource = {...source,url:"https://fixture.example/a/b"};
    assert.equal(resolveProvider(customSource.url).provider,provider);
    const result = await checkSourceFlow(customSource,platform,{
      fetchReleaseMetadata: async urls => {
        assert.deepEqual(urls,["https://fixture.example/api/releases"]);
        return {tag_name:"v1", assets:[{name:"app-linux-x64.AppImage",browser_download_url:"https://fixture.example/app"}]};
      },
    });
    assert.equal(result.ok,true);
    assert.equal(result.source.version,"v1");
  } finally { resetProviders(); }
});

test("installed notes only come from the requested non-draft release tag", async () => {
  const { fetchReleaseNotesForVersion } = await import("../src/lib/releaseCheck.ts");
  const load = payload => ({ fetchReleaseMetadata: async urls => {
    assert.match(urls[0], /releases\/tags\/v1$/);
    return payload;
  }});
  assert.equal(await fetchReleaseNotesForVersion(source,"v1",load({tag_name:"v2",body:"Wrong"})),undefined);
  assert.equal(await fetchReleaseNotesForVersion(source,"v1",load({tag_name:"v1",body:"Draft",draft:true})),undefined);
  assert.equal(await fetchReleaseNotesForVersion(source,"v1",load([{tag_name:"v2",body:"Wrong"},{tag_name:"v1",body:"Correct"}])),"Correct");
});


test("release verification is retained only for the same release and asset identity", async () => {
  const name = "app-linux-x86_64.AppImage";
  const url = "https://host/app.AppImage";
  const cached = {...source, version:"v1", releaseTag:"v1", assetName:name, assetUrl:url,
    sha256:"a".repeat(64), downloadPath:"/cache/app", downloadedSha256:"a".repeat(64), hashVerified:true,
    verificationStatus:"verified", signatureStatus:"valid", signatureIdentity:"previous"};
  for (const [tag, assetName, retain] of [["v1",name,true],["v2",name,false],["v1","other-linux-x86_64.AppImage",false]]) {
    const result = await checkSourceFlow(cached, platform, {fetchReleaseMetadata:async()=>({
      tag_name:tag, assets:[{name:assetName,browser_download_url:url,digest:"sha256:"+"a".repeat(64)}]
    })});
    assert.equal(result.ok,true);
    assert.equal(result.source.downloadPath,retain?cached.downloadPath:undefined);
    assert.equal(result.source.downloadedSha256,retain?cached.downloadedSha256:undefined);
    assert.equal(result.source.hashVerified,retain?true:undefined);
    assert.equal(result.source.signatureStatus,retain?"valid":"unavailable");
    assert.equal(result.source.signatureIdentity,retain?"previous":undefined);
  }
});

test("optional release notes fail closed if the provider cannot be resolved",async()=>{
  let called=false;
  const result=await fetchReleaseNotesForVersion({url:"not-a-url"},"v1",{fetchReleaseMetadata:async()=>{called=true;return {};}});
  assert.equal(result,undefined);assert.equal(called,false);
});

test("release identity includes source, authentication, tag, asset name, URL and hash",()=>{
  const base={...source,version:"v1",releaseTag:"v1",assetName:"a.exe",assetUrl:"https://example.com/a.exe",sha256:"a".repeat(64)};
  assert.equal(sameReleaseAsset(base,{...base,error:"changed"}),true);
  for(const patch of [{id:"other"},{url:"https://github.com/x/y"},{privateProvider:"github"},{releaseTag:"v2"},{assetName:"b.exe"},{assetUrl:"https://example.com/b.exe"},{sha256:"b".repeat(64)}])assert.equal(sameReleaseAsset(base,{...base,...patch}),false);
});

test("Linux managed AppImage selection never selects a ZIP, package installer or foreign architecture",()=>{const assets=[{name:"app-linux-x64.zip",browser_download_url:"https://example.com/a.zip"},{name:"app-linux-x64.deb",browser_download_url:"https://example.com/a.deb"},{name:"app-linux-arm64.AppImage",browser_download_url:"https://example.com/arm.AppImage"},{name:"app-linux-x64.AppImage",browser_download_url:"https://example.com/x64.AppImage"}];const managed={...source,portableDirectory:"/home/user/app"};assert.equal(selectReleaseAsset(managed,assets,{os:"linux",arch:"x86_64"})?.name,"app-linux-x64.AppImage");assert.equal(selectReleaseAsset(managed,assets.slice(0,3),{os:"linux",arch:"x86_64"}),undefined);});

test("managed Linux archives and macOS bundles respect the explicit format",()=>{
  const make=name=>({name,browser_download_url:"https://example.com/"+name});
  const candidates=["app-linux-x64.zip","app-linux-x64.tar.gz","app-linux-arm64.zip","app-linux-x64.AppImage","app-macos-x64.zip","app-macos-x64.dmg","app-macos-arm64.dmg","app-windows-x64.zip","source-linux-x64.zip"].map(make);
  const managed={...source,portableDirectory:"/home/user/app"};
  const mac={os:"macos",arch:"x86_64"};
  assert.equal(selectReleaseAsset({...managed,assetExtension:".zip"},candidates,platform)?.name,"app-linux-x64.zip");
  assert.equal(selectReleaseAsset({...managed,assetExtension:".tar.gz"},candidates,platform)?.name,"app-linux-x64.tar.gz");
  assert.equal(selectReleaseAsset({...managed,assetExtension:".zip"},candidates,mac)?.name,"app-macos-x64.zip");
  assert.equal(selectReleaseAsset({...managed,assetExtension:".dmg"},candidates,mac)?.name,"app-macos-x64.dmg");
  assert.equal(selectReleaseAsset({...managed,assetExtension:".deb"},candidates,platform),undefined);
  assert.equal(selectReleaseAsset({...managed,assetExtension:".dmg",assetPattern:"app-linux-x64.zip",assetPatternMode:"exact"},candidates,mac),undefined);
  assert.equal(selectReleaseAsset({...managed,assetExtension:".zip",assetPattern:"app-windows-x64.zip",assetPatternMode:"exact"},candidates,platform),undefined);
  assert.equal(selectReleaseAsset({...managed,assetExtension:".zip"},[make("app-linux-x64.zip"),make("other-linux-x64.zip")],platform),undefined);
});
test("duplicate resolved download endpoints are never selected",()=>{
  const a={name:"app-linux-x64.AppImage",browser_download_url:"https://example.com/app"};
  assert.equal(selectReleaseAsset(source,[a,{...a,name:"other-linux-x64.AppImage"}],platform),undefined);
  const b={...a,browser_download_url:"https://github.com/owner/repo/releases/download/v1/app",apiUrl:"https://api.github.com/repos/owner/repo/releases/assets/1"};
  assert.equal(selectReleaseAsset({...source,privateProvider:"github"},[b,{...b,browser_download_url:"https://github.com/owner/repo/releases/download/v1/other"}],platform),undefined);
});

test("automatic release selection honors the explicit architecture without an extension",()=>{
  const assets=["app-linux-x64.AppImage","app-linux-arm64.AppImage"].map(name=>({name,browser_download_url:"https://example.com/"+name}));
  assert.equal(selectReleaseAsset({...source,assetArchitecture:"aarch64"},assets,platform)?.name,"app-linux-arm64.AppImage");
  assert.equal(selectReleaseAsset({...source,assetExtension:".appimage"},[assets[0],{...assets[0],name:"other-linux-x64.AppImage",browser_download_url:"https://example.com/other"}],platform),undefined);
});

test("a superseded release check does not fetch optional images or apply a late result",async()=>{
  let active=true;
  const result=await collectReleaseObservation(source,platform,{
    active:()=>active,
    fetchReleaseMetadata:async()=>{active=false;return {tag_name:"v2",assets:[{name:"app-linux-x64.AppImage",browser_download_url:"https://host/app.AppImage"}]};},
    fetchRepositoryIcon:async()=>assert.fail("stale icon request"),
  });
  assert.equal(result,undefined);
});
test("private release checks never request icons and pass scoped authentication",async()=>{
  const privateSource={...source,privateProvider:"github",iconUrl:"https://example.com/private"};
  const result=await checkSourceFlow(privateSource,platform,{
    fetchReleaseMetadata:async(urls,access)=>{
      assert.deepEqual(access,{provider:"github",repositoryUrl:source.url});
      return {tag_name:"v2",assets:[{name:"app-linux-x64.AppImage",url:"https://api.github.com/repos/owner/repo/releases/assets/42",browser_download_url:"https://github.com/owner/repo/releases/download/v2/app.AppImage"}]};
    },
    fetchRepositoryIcon:async()=>assert.fail("private icon request"),
  });
  assert.equal(result.ok,true);assert.equal(result.source.iconUrl,undefined);
});

test("ContextMenuManager standalone executable requires explicit managed selection",()=>{
 const source={id:"cmm",repo:"Jack251970/ContextMenuManager",url:"https://github.com/Jack251970/ContextMenuManager",version:"4.0.0.9",assetName:"",assetUrl:"",checkedAt:"",error:"",portableDirectory:"C:/Apps/ContextMenuManager"};
 const asset={name:"ContextMenuManager.exe",browser_download_url:"https://github.com/Jack251970/ContextMenuManager/releases/download/4.0.0.9/ContextMenuManager.exe"};
 const windows={os:"windows",arch:"x86_64"};
 assert.equal(selectReleaseAsset(source,[asset],windows),undefined);
 assert.equal(selectReleaseAsset({...source,assetExtension:".exe"},[asset],windows),undefined);
 assert.equal(selectReleaseAsset({...source,assetExtension:".exe",portableExecutable:"ContextMenuManager.exe"},[asset],windows)?.name,asset.name);
 const setup={...asset,name:"ContextMenuManager-setup.exe",browser_download_url:asset.browser_download_url.replace("ContextMenuManager.exe","ContextMenuManager-setup.exe")};
 assert.equal(selectReleaseAsset({...source,assetExtension:".exe",portableExecutable:"ContextMenuManager.exe"},[setup],windows),undefined);
});

test("shared built-in selection fixtures match GUI fallback",async()=>{
 const {readFileSync}=await import("node:fs");
 const {selectCompatibleRelease}=await import("../src/lib/releaseCheck.ts");
 const {normalizeRelease}=await import("../src/lib/providers/shared.ts");
 const fixtures=JSON.parse(readFileSync(new URL("./fixtures/builtin-release-selection.json",import.meta.url),"utf8"));
 for(const c of fixtures){const selected=selectCompatibleRelease(c.payload,c.source.updateChannel??"stable",normalizeRelease,c.source,c.platform);assert.equal(selected.release.tag_name,c.tag,c.name);assert.equal(selected.asset?.name??null,c.asset,c.name);}
});


test("malformed published digests are never offered as unsigned downloads",async()=>{
 const binary={name:"app-linux-x64.AppImage",browser_download_url:"https://example.com/app.AppImage"};
 for(const metadata of [{digest:""},{digest:"sha256:broken"},{sha256:123},{digest:"a".repeat(64),sha256:"b".repeat(64)}]){
  const result=await checkSourceFlow(source,platform,{fetchReleaseMetadata:async()=>({tag_name:"v2",assets:[{...binary,...metadata}]})});
  assert.equal(result.ok,false);assert.equal(result.source.releaseCheckSucceeded,false);
 }
 const valid=await checkSourceFlow(source,platform,{fetchReleaseMetadata:async()=>({tag_name:"v2",assets:[{...binary,digest:"sha256:"+"A".repeat(64),sha256:"a".repeat(64)}]})});
 assert.equal(valid.ok,true);assert.equal(valid.source.sha256,"a".repeat(64));
});


test("release metadata requires exact unique tag and typed publication flags",async()=>{
 const binary={name:"app-linux-x64.AppImage",browser_download_url:"https://example.com/app.AppImage"};
 const release={tag_name:"v2",assets:[binary]};
 for(const payload of [{name:"Display only",assets:[binary]},{...release,tag_name:".."}, {...release,draft:"true"}, {...release,prerelease:"true"},[release,{...release}]]){
  const result=await checkSourceFlow(source,platform,{fetchReleaseMetadata:async()=>payload});
  assert.equal(result.ok,false);
 }
 assert.equal(await fetchReleaseNotesForVersion(source,"v2",{fetchReleaseMetadata:async()=>[{...release,body:"first"},{...release,body:"second"}]}),undefined);
});

test("real installer archive metadata gives an actionable portable selection error",async()=>{
 const payload={"tag_name":"browserclaw/v0.51.2.4","published_at":"2026-10-24T01:28:36Z","assets":[{"name":"BrowserOS_neo_v0.51.2.4_x64_installer.exe","browser_download_url":"https://github.com/browseros-ai/BrowserOS/releases/download/browserclaw/v0.51.2.4/BrowserOS_neo_v0.51.2.4_x64_installer.exe","digest":"sha256:f457cd856ccdd0aeeb75f467a6e6985cd67f1378288d1fbfa8b2932a9d08d5d3"},{"name":"BrowserOS_neo_v0.51.2.4_x64_installer.zip","browser_download_url":"https://github.com/browseros-ai/BrowserOS/releases/download/browserclaw/v0.51.2.4/BrowserOS_neo_v0.51.2.4_x64_installer.zip","digest":"sha256:fd61f8da504bf9dc01e6138cef5616bffd1ac13ada127d7f9f2e43d3db78a619"}]};
 const result=await checkSourceFlow({...source,url:"https://github.com/browseros-ai/BrowserOS",portableDirectory:"C:/Apps/Browser",assetExtension:".zip"},{os:"windows",arch:"x86_64"},{fetchReleaseMetadata:async()=>payload});
 assert.equal(result.ok,false);
 assert.match(result.error,/ZIP named as an installer/);
 assert.equal(result.source.releaseCheckSucceeded,false);
});
