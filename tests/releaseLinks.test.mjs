import test from "node:test";
import assert from "node:assert/strict";
import { repositoryPageUrl, repositoryChildUrl, resolveReleasePageUrl, storedReleasePageUrl } from "../src/lib/providers/releaseLinks.ts";
import { githubProvider } from "../src/lib/providers/github.ts";
import { gitlabProvider } from "../src/lib/providers/gitlab.ts";
import { giteaProvider } from "../src/lib/providers/gitea.ts";

test("exact tagged releases use the provider's repository route, not latest or display name", () => {
  for (const [provider, repository, suffix] of [
    [githubProvider, "https://github.com/owner/app", "/releases/tag/"],
    [gitlabProvider, "https://gitlab.com/group/sub/app", "/-/releases/"],
    [giteaProvider, "https://codeberg.org/owner/app", "/releases/tag/"],
  ]) {
    const ref = provider.reference(new URL(repository));
    const release = provider.normalize({ tag_name: "v2.0-beta/1", name: "Latest", html_url: "https://evil.example/x", assets: [] });
    assert.equal(resolveReleasePageUrl(provider, ref, release), repository + suffix + "v2.0-beta%2F1");
    assert.equal(resolveReleasePageUrl(provider, ref, { name: "Display only", assets: [] }), undefined);
    for (const tag of [".", "..", "", "\u0000"]) {
      assert.equal(resolveReleasePageUrl(provider, ref, { tag_name: tag, assets: [] }), undefined);
    }
  }
});

test("self-hosted GitLab metadata can identify the exact fallback release route", () => {
  const repo = "https://forge.example/owner/app";
  const ref = giteaProvider.reference(new URL(repo));
  const release = giteaProvider.normalize({ tag_name: "v1", _links: { self: repo + "/-/releases/v1" } });
  assert.equal(resolveReleasePageUrl(giteaProvider, ref, release), repo + "/-/releases/v1");
});

test("persisted links cannot escape the HTTPS repository or contain credentials", () => {
  const repo = "https://github.com/owner/app";
  assert.equal(repositoryPageUrl(repo + "/"), repo);
  for (const link of [
    "https://github.com/owner/application/releases/tag/v1",
    "https://evil.example/owner/app/releases/tag/v1",
    "https://user:password@github.com/owner/app/releases/tag/v1",
    "http://github.com/owner/app/releases/tag/v1",
    repo + "/../other/releases/tag/v1", repo + "/releases/tag/v1?token=secret",
    "javascript:alert(1)",
  ]) assert.equal(repositoryChildUrl(repo, link), undefined);
  assert.equal(repositoryPageUrl("https://user:password@github.com/owner/app"), undefined);
});


test("stored release links require the exact tag and provider route", () => {
  for (const [provider, repository, suffix] of [
    [githubProvider, "https://github.com/owner/app", "/releases/tag/"],
    [gitlabProvider, "https://gitlab.com/group/sub/app", "/-/releases/"],
    [giteaProvider, "https://codeberg.org/owner/app", "/releases/tag/"],
  ]) {
    const ref = provider.reference(new URL(repository));
    const tag = "v2/beta";
    const exact = repository + suffix + "v2%2Fbeta";
    assert.equal(storedReleasePageUrl(provider, ref, tag, exact), exact);
    for (const wrong of [repository + "/releases/latest", repository + "/issues/1", repository + suffix + "v1", exact + "?token=secret"]) {
      assert.equal(storedReleasePageUrl(provider, ref, tag, wrong), undefined);
    }
    assert.equal(storedReleasePageUrl(provider, ref, undefined, exact), undefined);
    assert.equal(storedReleasePageUrl(provider, ref, "v2\u0085", exact), undefined);
    assert.equal(storedReleasePageUrl(provider, ref, "a".repeat(1025), exact), undefined);
  }
  const repo = "https://forge.example/owner/app";
  const ref = giteaProvider.reference(new URL(repo));
  assert.equal(storedReleasePageUrl(giteaProvider, ref, "v1", repo + "/-/releases/v1"), repo + "/-/releases/v1");
});


test("repository and stored release URLs reject silently repaired raw syntax",()=>{
 const repo="https://github.com/owner/app";
 const ref=githubProvider.reference(new URL(repo));
 const exact=repo+"/releases/tag/v1";
 for(const value of [repo+"?",repo+"#",repo+"\t",repo.replace("/owner/app","/owner\\app"),"https:github.com/owner/app","https:///github.com/owner/app","https://@github.com/owner/app"]){
  assert.equal(repositoryPageUrl(value),undefined,value);
 }
 for(const value of [exact+"?",exact+"#",exact+"\t",exact.replace("releases/tag","releases\\tag")," "+exact]){
  assert.equal(repositoryChildUrl(repo,value),undefined,value);
  assert.equal(storedReleasePageUrl(githubProvider,ref,"v1",value),undefined,value);
 }
 const tag="v1?review#1";
 assert.equal(resolveReleasePageUrl(githubProvider,ref,{tag_name:tag,assets:[]}),repo+"/releases/tag/v1%3Freview%231");
});

test("encoded exact release tags retain their independent display URL budget",()=>{
 const repo="https://forge.example/group/"+"a".repeat(3000);
 const ref=gitlabProvider.reference(new URL(repo));
 const tag="é".repeat(512);
 const expected=repo+"/-/releases/"+encodeURIComponent(tag);
 assert.ok(expected.length>4096);
 assert.equal(resolveReleasePageUrl(gitlabProvider,ref,{tag_name:tag,assets:[]}),expected);
 assert.equal(storedReleasePageUrl(gitlabProvider,ref,tag,expected),expected);
 assert.equal(repositoryChildUrl(repo,repo+"/"+"a".repeat(16*1024)),undefined);
});
