import type { Provider } from "./types.ts";
import { createReference, normalizeRelease } from "./shared.ts";
import { taggedReleasePage } from "./releaseLinks.ts";

export const gitlabProvider: Provider = {
  id: "gitlab",
  match(url) {
    if (url.hostname.toLowerCase() === "gitlab.com") return true;
    return url.pathname.split("/").filter(Boolean).indexOf("-") >= 2;
  },
  reference(url) {
    const parts = url.pathname.split("/").filter(Boolean);
    const marker = parts.indexOf("-");
    const repositoryParts = marker >= 2 ? parts.slice(0, marker) : parts;
    return createReference(url.hostname.toLowerCase(), url.origin, repositoryParts, "gitlab");
  },
  repoApiUrl(reference) {
    const origin = new URL(reference.url).origin;
    return `${origin}/api/v4/projects/${encodeURIComponent(reference.repositoryPath)}`;
  },
  releaseApiUrls(reference) {
    const origin = new URL(reference.url).origin;
    return [
      `${origin}/api/v4/projects/${encodeURIComponent(reference.repositoryPath)}/releases/permalink/latest`,
    ];
  },
  contractVersion: 1,
  releasePageApiUrls(reference, page, pageSize) {
    const origin = new URL(reference.url).origin;
    return [`${origin}/api/v4/projects/${encodeURIComponent(reference.repositoryPath)}/releases?per_page=${pageSize}&page=${page}`];
  },
  releaseByTagApiUrls(reference, tag) {
    const origin = new URL(reference.url).origin;
    return [
      `${origin}/api/v4/projects/${encodeURIComponent(reference.repositoryPath)}/releases/${encodeURIComponent(tag)}`,
    ];
  },
  releasePageUrl(reference, release) {
    return release.tag_name ? taggedReleasePage(reference, release.tag_name, "gitlab") : undefined;
  },
  normalize: normalizeRelease,
};