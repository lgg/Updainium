import {test} from "node:test";
import assert from "node:assert/strict";
import {githubReleaseImageBase,privateReleaseNotesHtml} from "../src/lib/releaseNotesPresentation.ts";

test("only public GitHub tags can supply a relative image base",()=>{
  const source={url:"https://github.com/owner/project",releaseTag:"release/v1"};
  assert.equal(githubReleaseImageBase(source),"https://raw.githubusercontent.com/owner/project/release%2Fv1/");
  assert.equal(githubReleaseImageBase({...source,privateProvider:"github"}),null);
  assert.equal(githubReleaseImageBase({...source,url:"https://gitlab.com/owner/project"}),null);
  assert.equal(githubReleaseImageBase({...source,url:"https://github.com/owner/project/issues"}),null);
  assert.equal(githubReleaseImageBase({...source,releaseTag:"../secret"}),null);
  assert.equal(githubReleaseImageBase({...source,releaseTag:undefined}),null);
});
test("private notes cannot create active HTML or image elements",()=>{
  assert.equal(privateReleaseNotesHtml('<img src="https://example.com/a">&'),'<pre class="private-release-notes">&lt;img src=&quot;https://example.com/a&quot;&gt;&amp;</pre>');
});
