import test from "node:test";
import assert from "node:assert/strict";
import { backupHash } from "../src/lib/gistSync.ts";
import { createBackup } from "../src/lib/backup.ts";

test("hash ignores timestamps and local permissions but changes with portable catalog",async()=>{
  const backup=createBackup({sources:[{id:"a",repo:"a/b",url:"https://github.com/a/b"}],backgroundEnabled:true,plugins:{gistSync:{token:"secret"},favorites:["a"]}});
  const a=JSON.stringify(backup);
  const b=JSON.stringify({...backup,exportedAt:"2026-01-01",settings:{...backup.settings,startOnLogin:true}});
  assert.equal(await backupHash(a),await backupHash(b));
  assert.notEqual(await backupHash(a),await backupHash(JSON.stringify({...backup,sources:[]})));
  assert.ok(!a.includes("secret"));
});

test("portable hash is independent of device-local app IDs and ordering",async()=>{
const sources=[{id:"a",repo:"a/b",url:"https://github.com/a/b"},{id:"b",repo:"a/c",url:"https://github.com/a/c"}];
const first=createBackup({sources,backgroundEnabled:false,plugins:{favorites:["a"],libraryOrganization:{categories:["Tools"],assignments:{a:["Tools"]},tags:{b:["work"]}},updateChecks:{apps:{a:{interval:"daily"}}}}});
const second=createBackup({sources:[{...sources[1],id:"local-b"},{...sources[0],id:"local-a"}],backgroundEnabled:false,plugins:{favorites:["local-a"],libraryOrganization:{categories:["Tools"],assignments:{"local-a":["Tools"]},tags:{"local-b":["work"]}},updateChecks:{apps:{"local-a":{interval:"daily"}}}}});
assert.equal(await backupHash(JSON.stringify(first)),await backupHash(JSON.stringify(second)));});



test("equivalent GitHub repository spelling does not cause a sync conflict but custom labels and access scope do",async()=>{
  const make=(repo,url,privateProvider)=>JSON.stringify(createBackup({
    sources:[{id:"a",repo,url,...(privateProvider?{privateProvider}:{})}],backgroundEnabled:false,plugins:{}
  }));
  const base=await backupHash(make("owner/app","https://github.com/owner/app"));
  assert.equal(base,await backupHash(make("Owner/App","https://github.com/Owner/App/")));
  assert.notEqual(base,await backupHash(make("My app","https://github.com/owner/app")));
  assert.notEqual(base,await backupHash(make("owner/app","https://github.com/owner/app","github")));
});

test("derived hostname-prefixed GitHub labels do not change the portable hash",async()=>{
 const make=repo=>JSON.stringify(createBackup({sources:[{id:"a",repo,url:"https://github.com/Owner/App/"}],backgroundEnabled:false}));
 assert.equal(await backupHash(make("Owner/App")),await backupHash(make("github.com/Owner/App/")));
 assert.notEqual(await backupHash(make("Owner/App")),await backupHash(make("github.com/Owner/Other")));
});
