import {execFileSync} from "node:child_process";
import {mkdtempSync,readFileSync,rmSync} from "node:fs";
import {tmpdir} from "node:os";
import {join,resolve} from "node:path";
import assert from "node:assert/strict";
const exe=resolve("src-tauri/target/release",process.platform==="win32"?"updainium-cli.exe":"updainium-cli");
const dir=mkdtempSync(join(tmpdir(),"updainium-cli-smoke-"));
try {
  const env={...process.env,UPDAINIUM_CONFIG_DIR:dir};
  const run=(...args)=>execFileSync(exe,args,{env,encoding:"utf8",timeout:10000}).trim();
  assert.equal(run("--version"),JSON.parse(readFileSync("package.json","utf8")).version);
  const capabilities=JSON.parse(run("capabilities","--json"));assert.equal(capabilities.apiVersion,1);
  assert.ok(capabilities.readOnly.includes("managers"));
  const catalog=JSON.parse(run("list","--json"));assert.equal(catalog.state,"missing");assert.deepEqual(catalog.apps,[]);
  const managers=JSON.parse(run("managers","--json"));assert.equal(managers.managerContractVersion,1);assert.ok(Array.isArray(managers.managers));assert.ok(managers.managers.every(row=>row.enabled===false));
}finally{rmSync(dir,{recursive:true,force:true});}
