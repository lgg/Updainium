import {test} from "node:test";
import assert from "node:assert/strict";
import {validPrivateRepository} from "../src/lib/privateRepositories.ts";
test("private repository scope rejects credentials and mismatched hosts",()=>{
  assert.equal(validPrivateRepository("github","https://github.com/owner/project"),true);
  assert.equal(validPrivateRepository("gitlab","https://git.example/group/subgroup/project"),true);
  assert.equal(validPrivateRepository("gitea","https://git.example:8443/user/project"),true);
  for(const url of ["https://evil.example/owner/project","https://github.com/owner/project/releases","https://github.com/user/repo?token=secret","https://user:pass@github.com/user/repo","http://github.com/user/repo","https://github.com:8443/user/repo","https://github.com/user/repo#"])assert.equal(validPrivateRepository("github",url),false,url);
  assert.equal(validPrivateRepository("gitlab","https://github.com/user/repo"),false);
  assert.equal(validPrivateRepository("gitea","https://git.example/group/subgroup/project"),false);
});
