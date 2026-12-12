import {test} from "node:test";import assert from "node:assert/strict";import {normalizeAppearance,safeCss} from "../src/lib/appearanceModel.ts";
test("portable appearance allows local CSS and rejects external resources, scripts and paths",()=>{const safe={theme:"local.css",themes:{"local.css":":root{--color:#fff}"},locale:"en",keymap:{"source.check":"ctrl+shift+u"}};assert.equal(normalizeAppearance(safe).theme,"local.css");for(const css of ["@import 'https://x';","a{background:u/**/rl(x)}","a{background:u\\72l(x)}"])assert.equal(safeCss(css),false);assert.throws(()=>normalizeAppearance({...safe,themes:{"../local.css":"body{}"}}));assert.throws(()=>normalizeAppearance({...safe,keymap:{"source.check":"ctrl+foo+u"}}));});

test("portable appearance rejects Windows reserved names and case-insensitive collisions",()=>{
 for(const name of ["CON.css","CON .css","COM0.css","LPT0.css","COM1 .css","LPT9 extra.css"]){assert.throws(()=>normalizeAppearance({themes:{[name]:"body{}"}}),name);}
 assert.throws(()=>normalizeAppearance({themes:{"Local.css":"body{}","local.CSS":"body{}"}}));
 assert.equal(normalizeAppearance({themes:{"Local.css":"body{}"}}).themes["Local.css"],"body{}");
});

test("portable locale has the same bounded shape as native restore",()=>{
 for(const locale of ["en","pt-BR","zh_Hans_CN"])assert.equal(normalizeAppearance({themes:{},locale}).locale,locale);
 for(const locale of ["EN","en-x","en-123456789","en-US-extra-more","../en","en\n"])assert.throws(()=>normalizeAppearance({themes:{},locale}));
});
