import test from "node:test";
import assert from "node:assert/strict";
import {createStartupReadiness} from "../src/lib/startupReadiness.ts";
test("catalog alone cannot acknowledge replacement GUI readiness",()=>{
  const gate=createStartupReadiness();let calls=0;
  gate.onReady(()=>calls++);
  gate.mark("settings");gate.mark("settings");
  gate.mark("appearance");gate.mark("keymap");
  assert.equal(gate.ready(),false);assert.equal(calls,0);
  gate.mark("library");gate.mark("library");
  assert.equal(gate.ready(),true);assert.equal(calls,1);
});
test("registration after readiness receives it and disposed listener does not",()=>{
  const gate=createStartupReadiness();let calls=0;
  const off=gate.onReady(()=>assert.fail("disposed listener"));off();
  for(const stage of ["library","settings","keymap","appearance"])gate.mark(stage);
  gate.onReady(()=>calls++);
  assert.equal(calls,1);
});
