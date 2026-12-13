import test from "node:test";
import assert from "node:assert/strict";
import {sharedGistReference} from "../src/lib/gistReference.ts";
import {canonicalGitHubLabel} from "../src/lib/gistRepositoryLabel.ts";

test("shared Gist IDs and latest file anchors retain their identity",()=>{
 for(const value of [" abc123 ","https://gist.github.com/abc123","https://gist.github.com/alice/abc123","https://gist.github.com/alice/abc123/#file-updainium-settings-json"])assert.deepEqual(sharedGistReference(value),{id:"abc123"});
});
test("historical links and ambiguous path normalization cannot silently select latest",()=>{
 const revision="a".repeat(40);
 assert.deepEqual(sharedGistReference("https://gist.github.com/alice/abc123/"+revision),{error:"revision"});
 for(const value of ["https://gist.github.com/alice/abc123/anything","https://gist.github.com/alice//abc123","https://gist.github.com/alice/../abc123","https://gist.github.com/alice/abc123?revision="+revision,"https://token@gist.github.com/alice/abc123","https://gist.github.com.evil.test/alice/abc123","https://gist.github.com/alice/a\tbc123"]){assert.equal("id" in sharedGistReference(value),false);}
});
test("derived labels from catalog imports match manually added GitHub labels",()=>{
 const url="https://github.com/owner/app";
 for(const repo of ["Owner/App","github.com/Owner/App/","GITHUB.COM/OWNER/APP","owner/app/"])assert.equal(canonicalGitHubLabel(repo,url),"owner/app");
 for(const repo of ["My app","github.com/Owner/Other","owner/App (local)"])assert.equal(canonicalGitHubLabel(repo,url),repo);
 assert.equal(canonicalGitHubLabel("Owner/App","https://forge.example/owner/app"),"Owner/App");
 assert.equal(canonicalGitHubLabel("Owner/App","https://github.com:8443/owner/app"),"Owner/App");
});
