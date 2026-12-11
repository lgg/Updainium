import test from "node:test";
import assert from "node:assert/strict";
import {createLibraryScrollState,libraryScreen} from "../src/lib/libraryView.ts";

test("opening a detail starts at the top and back restores library scroll",()=>{
 const view=createLibraryScrollState();
 view.observe("library",728);
 assert.equal(view.change("details:editor"),0);
 view.observe("details:editor",400);
 assert.equal(view.change("library"),728);
 assert.equal(view.change("details:editor"),0);
});
test("editing an app retains detail position and discards edit position",()=>{
 const view=createLibraryScrollState();
 view.change("details:editor");view.observe("details:editor",250);
 assert.equal(view.change("edit:editor"),0);
 view.observe("edit:editor",125);
 assert.equal(view.change("details:editor"),250);
 assert.equal(view.change("edit:editor"),0);
});
test("stale scroll events and invalid offsets do not overwrite another screen",()=>{
 const view=createLibraryScrollState();
 view.observe("library",100);
 view.change("add");
 view.observe("library",0);view.observe("add",NaN);
 assert.equal(view.change("library"),100);
 assert.equal(view.change("library"),undefined);
 assert.equal(libraryScreen(true,"editor","editor"),"edit:editor");
 assert.equal(libraryScreen(false,null,"editor"),"details:editor");
 assert.equal(libraryScreen(false,null,null),"library");
});
