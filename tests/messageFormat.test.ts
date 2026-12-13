import test from "node:test";
import assert from "node:assert/strict";
import {formatMessage} from "../src/lib/messageFormat.ts";
import en from "../src/locales/en.json" with {type:"json"};
test("English application and checking counts render complete singular/plural text",()=>{
 for(const n of [0,1,2,100]){
  const expected=n===1?"app":"apps";
  assert.equal(formatMessage(en.library.appCount,{count:n},"en"),n+" "+expected);
  const checking=formatMessage(en.status.checkingApps,{count:n},"en");
  assert.ok(checking.includes(String(n)));assert.ok(checking.includes(expected));assert.ok(!checking.includes("{"));
 }
});
test("simple plural categories and ordinary substitutions remain localized",()=>{
 assert.equal(formatMessage("{count, plural, =0 {none} one {# item} other {# items}}",{count:0},"en"),"none");
 assert.equal(formatMessage("{count, plural, one {# item} other {# items}}",{count:2},"en"),"2 items");
 assert.equal(formatMessage("Hello {name}",{name:"A"},"en"),"Hello A");
});
