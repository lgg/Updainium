import test from "node:test";
import assert from "node:assert/strict";
import {registerProvider,resolveProvider,resetProviders,isBuiltInProvider} from "../src/lib/providers/registry.ts";
import {getActiveKeymap,registerKeybinding,normalizeCombo,normalizeKeymap,initKeymap,getKeymapStatus} from "../src/lib/keymap.ts";

test("provider disposers restore only their own registration and preserve private built-in routing",()=>{
  const url="https://github.com/owner/repo";
  const original=resolveProvider(url).provider;
  const a={...original},b={...original};
  const disposeA=registerProvider(a),disposeB=registerProvider(b),disposeA2=registerProvider(a);
  try{
    assert.equal(resolveProvider(url).provider,a);
    assert.equal(resolveProvider(url,"github").provider,original);
    assert.equal(isBuiltInProvider(a,"github"),false);
    assert.equal(isBuiltInProvider(original,"github"),true);
    assert.equal(isBuiltInProvider(resolveProvider("https://codeberg.org/owner/repo","gitea").provider,"gitea"),true);
    disposeA();
    assert.equal(resolveProvider(url).provider,a);
    disposeA2();
    assert.equal(resolveProvider(url).provider,b);
    disposeB();
    assert.equal(resolveProvider(url).provider,original);
    const stale=registerProvider(a);
    resetProviders();
    const current=registerProvider(b);
    try{stale();assert.equal(resolveProvider(url).provider,b);}
    finally{current();}
  }finally{disposeA();disposeA2();disposeB();resetProviders();}
});
test("keybinding disposal restores previous values and never removes local defaults",async()=>{
  const name="audit.test";
  const a=registerKeybinding(name,"ctrl+a"),b=registerKeybinding(name,"ctrl+b"),a2=registerKeybinding(name,"ctrl+a");
  const previousWindow=Object.getOwnPropertyDescriptor(globalThis,"window");
  let unavailable=false;
  Object.defineProperty(globalThis,"window",{configurable:true,value:{__TAURI_INTERNALS__:{
    invoke:async(command)=>{
      if(command==="plugin:fs|exists"){if(unavailable)throw Error("fixture unavailable");return false;}
      if(command==="plugin:fs|write_text_file"||command==="plugin:fs|write_file")return;
      throw Error("Unexpected fixture IPC: "+command);
    }
  }}});
  try{
    assert.equal(getKeymapStatus().state,"loading");
    assert.equal(getActiveKeymap()[name],undefined);
    await initKeymap();
    assert.equal(getKeymapStatus().state,"ready");
    a();assert.equal(getActiveKeymap()[name],"ctrl+a");
    a2();assert.equal(getActiveKeymap()[name],"ctrl+b");
    b();assert.equal(getActiveKeymap()[name],undefined);
    const local=registerKeybinding("source.check","alt+z");
    try{assert.equal(getActiveKeymap()["source.check"],"ctrl+shift+u");}
    finally{local();}
    assert.equal(getActiveKeymap()["source.check"],"ctrl+shift+u");
    for(const invalid of ["ctrl+unknown+k","ctrl++k","+k","ctrl+k+","ctrl+ctrl+k","ctrl+shift","ctrl+k\n","x".repeat(129)])assert.equal(normalizeCombo(invalid),"",invalid);
    assert.equal(normalizeCombo("ctrl+shift+k"),"ctrl+shift+k");
    assert.throws(()=>registerKeybinding("audit.test\n","ctrl+c"));
    assert.deepEqual(normalizeKeymap(JSON.parse('{"__proto__":"ctrl+x","constructor":"ctrl+c"}')),{});
    assert.throws(()=>registerKeybinding("constructor","ctrl+c"));
    const active=registerKeybinding(name,"ctrl+d");
    try{
      assert.equal(getActiveKeymap()[name],"ctrl+d");
      unavailable=true;
      await initKeymap();
      assert.equal(getKeymapStatus().state,"unavailable");
      assert.deepEqual(getActiveKeymap(),{});
      unavailable=false;
      await initKeymap();
      assert.equal(getKeymapStatus().state,"ready");
      assert.equal(getActiveKeymap()[name],"ctrl+d");
    }finally{active();}
  }finally{
    a();b();a2();
    if(previousWindow)Object.defineProperty(globalThis,"window",previousWindow);
    else delete globalThis.window;
  }
});
