import type { Provider } from "./types.ts";
import { createReference, normalizeRelease } from "./shared.ts";
import { taggedReleasePage } from "./releaseLinks.ts";

export const githubProvider: Provider = {
  id: "github",
  match(url) {
    return url.hostname.toLowerCase() === "github.com";
  },
  reference(url) {
    const parts = url.pathname.split("/").filter(Boolean);
    return createReference(url.hostname.toLowerCase(), url.origin, parts.slice(0, 2), "github");
  },
  repoApiUrl(reference) {
    return `https://api.github.com/repos/${reference.repositoryPath}`;
  },
  releaseApiUrls(reference) {
    return [`https://api.github.com/repos/${reference.repositoryPath}/releases?per_page=100`];
  },
  contractVersion: 1,
  releasePageApiUrls(reference, page, pageSize) {
    return [`https://api.github.com/repos/${reference.repositoryPath}/releases?per_page=${pageSize}&page=${page}`];
  },
  releaseByTagApiUrls(reference, tag) {
    return [`https://api.github.com/repos/${reference.repositoryPath}/releases/tags/${encodeURIComponent(tag)}`];
  },
  releasePageUrl(reference, release) {
    return release.tag_name ? taggedReleasePage(reference, release.tag_name, "github") : undefined;
  },
  normalize: normalizeRelease,
};