import test from "node:test";
import assert from "node:assert/strict";
import {builtinPalettes,bundledThemes,themePreview,compareThemeVersions,paletteScheme,contrastForeground} from "../src/lib/themePreview.ts";
import {safeCss,themeName,normalizeAppearance} from "../src/lib/appearanceModel.ts";
test("bundled palettes are portable and expose all nine preview colors",()=>{
 for(const theme of bundledThemes){assert.equal(themeName(theme.name),true);assert.equal(safeCss(theme.css),true);assert.equal(Object.keys(themePreview(theme.css)).length,9);assert.equal(normalizeAppearance({theme:theme.name,themes:{[theme.name]:theme.css}}).theme,theme.name);}
});
test("preview accepts only literal supported colors and not resource values",()=>{
 assert.deepEqual(themePreview(":root{--up-bg:url(https://x);--up-text:#fff;--up-accent:#12345678;--up-border:#12345;--other:#fff}"),{text:"#fff",accent:"#12345678"});
 assert.equal(safeCss("body{background:src('https://x')}"),false);
 assert.equal(safeCss("body{background:-webkit-image-set('https://x' 1x)}"),false);
 assert.equal(themeName("../escape.css"),false);
});
test("stable release comparison is numeric and refuses malformed identities",()=>{
 assert.equal(compareThemeVersions("1.10.0","1.2.0"),1);assert.equal(compareThemeVersions("1.2.0","1.10.0"),-1);assert.equal(compareThemeVersions("1.0.0","1.0.0"),0);
 for(const version of ["v1.0.0","1.0","1.0.0-beta","01.0.0","9999999999.0.0"])assert.equal(compareThemeVersions(version,"1.0.0"),undefined);
});

test("preview does not take colors from comments or other selectors",()=>{
 assert.deepEqual(themePreview(":root{--up-bg:#000000;} /* --up-bg:#ffffff; */ .card{--up-bg:#ffffff;}"),{bg:"#000000"});
 assert.deepEqual(themePreview(":root{--up-bg:#000!important;}:root{--up-bg:#fff;}"),{bg:"#000"});
 assert.deepEqual(themePreview(":root{--up-bg:#000;--up-bg:var(--other);}"),{});
});
test("built-in palettes are portable and black uses a true black root",()=>{
 for(const theme of builtinPalettes){assert.equal(safeCss(theme.css),true);assert.equal(themeName(theme.name),true);assert.equal(Object.keys(themePreview(theme.css)).length,9);}
 assert.equal(themePreview(builtinPalettes[1].css).bg,"#000000");
 assert.equal(paletteScheme(themePreview(builtinPalettes[1].css)),"dark");
 assert.equal(paletteScheme(themePreview(builtinPalettes[0].css)),"light");
 assert.equal(contrastForeground("#d2b7ff"),"#000000");
 assert.equal(contrastForeground("#705394"),"#ffffff");
 assert.equal(contrastForeground("#fff8"),undefined);
});
