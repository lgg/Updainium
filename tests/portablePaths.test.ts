import test from "node:test";
import assert from "node:assert/strict";
import {portablePathKey,sameOrNestedPortablePath} from "../src/lib/portablePaths.ts";
test("portable path overlap uses platform separators and case policy",()=>{
 assert.equal(portablePathKey("C:/Apps/Test/","windows"),"c:\\apps\\test");
 assert.equal(sameOrNestedPortablePath("C:/Apps/Test/Data","c:\\apps\\test","windows"),true);
 assert.equal(sameOrNestedPortablePath("C:/Apps/Test2","C:/Apps/Test","windows"),false);
 assert.equal(sameOrNestedPortablePath("/home/user/Apps/a","/home/user/apps","linux"),false);
 assert.equal(sameOrNestedPortablePath("/home/user/apps/a","/home/user/apps/","linux"),true);
 assert.equal(sameOrNestedPortablePath("/Users/name/Apps/a","/Users/name/apps","macos"),true);
 assert.equal(sameOrNestedPortablePath("/home/user/apps2","/home/user/apps","linux"),false);
});
