import test from "node:test";
import assert from "node:assert/strict";
import {portableCombo,resolveCombo,uniqueShortcut,shortcutConflicts,reviewShortcutBindings,reviewKeymap} from "../src/lib/shortcutModel.ts";
import {normalizeAppearance} from "../src/lib/appearanceModel.ts";
test("logical modifiers survive portable backup across platforms and explicit unbind remains",()=>{
  const keys={"command.palette":portableCombo("mod+shift+p"),"source.check":"","legacy.ctrl":"ctrl+u","legacy.meta":"meta+u"};
  const restored=normalizeAppearance(JSON.parse(JSON.stringify({themes:{},keymap:keys}))).keymap;
  assert.deepEqual({...restored},keys);
  assert.equal(resolveCombo(restored["command.palette"],false),"ctrl+shift+p");
  assert.equal(resolveCombo(restored["command.palette"],true),"meta+shift+p");
  assert.equal(resolveCombo(restored["legacy.ctrl"],true),"ctrl+u");
  assert.equal(resolveCombo(restored["legacy.meta"],false),"meta+u");
  assert.equal(resolveCombo(restored["source.check"],true),"");
  assert.equal(portableCombo("ctrl+ctrl+k"),undefined);
  assert.equal(portableCombo("cmd+meta+k"),undefined);
});
test("conflicting physical shortcuts never dispatch based on registration order",()=>{
  const keys={plugin:resolveCombo("ctrl+k",false),builtin:resolveCombo("mod+k",false),disabled:""};
  assert.deepEqual(shortcutConflicts(keys),{"ctrl+k":["builtin","plugin"]});
  assert.equal(uniqueShortcut(keys,"ctrl+k"),undefined);
  assert.equal(uniqueShortcut({builtin:keys.builtin,plugin:keys.plugin},"ctrl+k"),undefined);
  assert.equal(uniqueShortcut(keys,""),undefined);
  assert.equal(uniqueShortcut({builtin:keys.builtin},"ctrl+k"),"builtin");
});

test("shortcut review shows conflicts, explicit unbind and unavailable route commands",()=>{
  const keys={plugin:resolveCombo("ctrl+k",false),builtin:resolveCombo("mod+k",false),disabled:"",route:"ctrl+r",available:"ctrl+q"};
  const expected=[
    {id:"available",binding:"ctrl+q",state:"active"},
    {id:"builtin",binding:"ctrl+k",state:"conflict"},
    {id:"disabled",binding:"",state:"unbound"},
    {id:"plugin",binding:"ctrl+k",state:"conflict"},
    {id:"route",binding:"ctrl+r",state:"unavailable"},
  ];
  assert.deepEqual(reviewShortcutBindings(keys,new Set(["builtin","available"])),expected);
  assert.deepEqual(reviewShortcutBindings(Object.fromEntries(Object.entries(keys).reverse()),new Set(["builtin","available"])),expected);
  assert.equal(uniqueShortcut(keys,"ctrl+k"),undefined);
  assert.equal(reviewShortcutBindings({...keys,plugin:""},new Set(["builtin"])).find(row=>row.id==="builtin").state,"active");
});

test("invalid explicit binding never silently enables a default",()=>{
  const defaults={"command.palette":"mod+shift+p","source.check":"ctrl+shift+u"};
  const review=reviewKeymap({"command.palette":"ctrl+notakey","source.check":"","plugin.test":42},defaults);
  assert.deepEqual(review.bindings,{"command.palette":"","source.check":"","plugin.test":""});
  assert.deepEqual(review.rejected,["command.palette","plugin.test"]);
  assert.equal(reviewShortcutBindings(review.bindings,new Set(["command.palette"]),new Set(review.rejected))[0].state,"invalid");
  assert.deepEqual(reviewKeymap([],defaults),{bindings:{},rejected:[],invalid:true});
  assert.equal(portableCombo("ctrl+notakey"),undefined);
  assert.equal(portableCombo("ctrl+arrowleft"),"ctrl+arrowleft");
  assert.equal(portableCombo("mod+ж"),"mod+ж");
  assert.equal(portableCombo("ctrl+plus"),"ctrl+plus");
  assert.equal(portableCombo("ctrl+f24"),"ctrl+f24");
  assert.equal(portableCombo("ctrl+f25"),undefined);
  assert.throws(()=>normalizeAppearance({themes:{},keymap:{a:"ctrl+notakey"}}));
  assert.equal(normalizeAppearance({themes:{},keymap:{a:"mod+ж"}}).keymap.a,"mod+ж");
});
