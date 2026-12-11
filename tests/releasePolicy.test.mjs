import test from "node:test";
import assert from "node:assert/strict";
import { validSafePattern,safePatternMatches,capturedVersion } from "../src/lib/safePatterns.ts";
import { normalizedReleaseVersion,releaseMatchesPreferences,comparableVersion,validReleasePreferences } from "../src/lib/releasePolicy.ts";
import { checkSourceFlow } from "../src/lib/releaseCheck.ts";
import { hasTrackedVersionUpdate } from "../src/lib/versionComparison.ts";
test("RE2 matching rejects unsupported constructs and caps input",()=>{
  assert.equal(validSafePattern("(a)\\1"),false);
  assert.equal(validSafePattern("(?=a)a"),false);
  assert.equal(validSafePattern("(a+)+$"),true);
  assert.equal(safePatternMatches("(a+)+$","a".repeat(1024)+"!"),false);
  assert.equal(safePatternMatches("^app.*\\.zip$","App-win.zip"),true);
  assert.equal(capturedVersion("(?<version>\\d+(?:\\.\\d+)+)","app-1.2.3.zip"),"1.2.3");
});
test("channel metadata and explicit name filters never turn stable into previews",()=>{
  assert.equal(releaseMatchesPreferences({updateChannel:"stable"},"v2",true),false);
  assert.equal(releaseMatchesPreferences({updateChannel:"stable"},"v2-beta.1",false),false);
  assert.equal(releaseMatchesPreferences({updateChannel:"beta"},"v2-alpha.1",true),false);
  assert.equal(releaseMatchesPreferences({updateChannel:"nightly"},"v2-canary.2",true),true);
  assert.equal(releaseMatchesPreferences({updateChannel:"custom",releaseTagPattern:"^build-"},"build-123"),true);
  assert.equal(releaseMatchesPreferences({updateChannel:"custom"},"v2"),false);
});
test("version extraction preserves opaque release identity and requires comparable output",async()=>{
  const source={id:"a",repo:"github.com/a/b",url:"https://github.com/a/b",version:"",assetName:"",assetUrl:"",checkedAt:"",error:"",updateChannel:"custom",releaseTagPattern:"^build-",versionExtractionSource:"asset",versionExtractionPattern:"(\\d+\\.\\d+\\.\\d+)"};
  const result=await checkSourceFlow(source,{os:"windows",arch:"x86_64"},{fetchReleaseMetadata:async()=>[
    {tag_name:"build-abc",assets:[{name:"app-win-x64-2.3.4.exe",browser_download_url:"https://example.com/app.exe"}]},
  ]});
  assert.equal(result.ok,true);
  assert.equal(result.source.version,"build-abc");
  assert.equal(result.source.normalizedVersion,"2.3.4");
  assert.equal(hasTrackedVersionUpdate(result.source,"2.3.3"),true);
  assert.equal(hasTrackedVersionUpdate({...result.source,normalizedVersion:undefined},"2.3.3"),false);
  assert.equal(comparableVersion("build-123"),false);
  assert.equal(normalizedReleaseVersion(source,"build-abc","no-version.exe"),undefined);
});

test("built-in extraction templates match the shared native parity fixtures",async()=>{
 const {extractionTemplates}=await import("../src/lib/releasePolicy.ts");
 const {default:fixtures}=await import("./fixtures/extraction-template-parity.json",{with:{type:"json"}});
 for(const row of fixtures){
  const pattern=extractionTemplates.find(t=>t.id===row.template).pattern;
  assert.equal(normalizedReleaseVersion({versionExtractionPattern:pattern},row.input,"")??null,row.expected);
 }
});

test("malformed release preferences do not silently become the default channel or filter",async()=>{
 const source={id:"app",repo:"a/b",url:"https://github.com/a/b",version:"",assetName:"",assetUrl:"",checkedAt:"",error:""};
 for(const patch of [{updateChannel:"unexpected"},{releaseTagPattern:0},{versionExtractionPattern:false},{versionExtractionSource:"unexpected"},{releaseTagPattern:" ".repeat(257)}]){
   assert.equal(validReleasePreferences(patch),false);
   assert.equal(releaseMatchesPreferences(patch,"v2"),false);
   let fetched=false;const result=await checkSourceFlow({...source,...patch},{os:"windows",arch:"x86_64"},{fetchReleaseMetadata:async()=>{fetched=true;return [];}});
   assert.equal(result.ok,false);assert.equal(fetched,false);
 }
 for(const patch of [{assetPatternMode:"unexpected"},{assetPattern:42},{assetPattern:" ".repeat(1025),assetPatternMode:"exact"}]){
   let fetched=false;const result=await checkSourceFlow({...source,...patch},{os:"windows",arch:"x86_64"},{fetchReleaseMetadata:async()=>{fetched=true;return [];}});
   assert.equal(result.ok,false);assert.equal(fetched,false);
 }
 assert.equal(comparableVersion("1.2\n"),false);
 assert.equal(comparableVersion(" 1.2 "),true);
 assert.equal(releaseMatchesPreferences({},"v2","true"),false);
});

test("release patterns reject oversized UTF-8 and unpaired surrogates",async()=>{
 const {validSafePattern,validVersionPattern,safePatternMatches,capturedVersion}=await import("../src/lib/safePatterns.ts");
 for(const value of ["界".repeat(100),"\ud800","\u0085"]){assert.equal(validSafePattern(value),false);assert.equal(validVersionPattern(value),false);}
 assert.equal(safePatternMatches(".*","界".repeat(400)),false);
 assert.equal(capturedVersion("(.*)","\ud800"),undefined);
});
