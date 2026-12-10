import type { Provider } from "./types.ts";
import { createReference, normalizeRelease } from "./shared.ts";
import { taggedReleasePage } from "./releaseLinks.ts";

export const giteaProvider: Provider = {
  id: "gitea",
  match() {
    return true;
  },
  reference(url) {
    const parts = url.pathname.split("/").filter(Boolean);
    const marker = parts.indexOf("releases");
    const repositoryParts = marker >= 2 ? parts.slice(0, marker) : parts;
    return createReference(url.hostname.toLowerCase(), url.origin, repositoryParts, "gitea");
  },
  repoApiUrl(reference) {
    const origin = new URL(reference.url).origin;
    const repositoryPath = reference.repositoryPath.split("/").map(encodeURIComponent).join("/");
    return `${origin}/api/v1/repos/${repositoryPath}`;
  },
  releaseApiUrls(reference) {
    const origin = new URL(reference.url).origin;
    const repositoryPath = reference.repositoryPath.split("/").map(encodeURIComponent).join("/");
    return [
      `${origin}/api/v1/repos/${repositoryPath}/releases?limit=100`,
      `${origin}/api/v3/repos/${reference.repositoryPath}/releases?per_page=100`,
      `${origin}/api/v4/projects/${encodeURIComponent(reference.repositoryPath)}/releases?per_page=100`,
    ];
  },
  contractVersion: 1,
  releasePageApiUrls(reference, page, pageSize) {
    const origin = new URL(reference.url).origin;
    const path = reference.repositoryPath.split("/").map(encodeURIComponent).join("/");
    return [
      `${origin}/api/v1/repos/${path}/releases?limit=${pageSize}&page=${page}`,
      `${origin}/api/v3/repos/${path}/releases?per_page=${pageSize}&page=${page}`,
      `${origin}/api/v4/projects/${encodeURIComponent(reference.repositoryPath)}/releases?per_page=${pageSize}&page=${page}`,
    ];
  },
  releaseByTagApiUrls(reference, tag) {
    const origin = new URL(reference.url).origin;
    const repositoryPath = reference.repositoryPath.split("/").map(encodeURIComponent).join("/");
    return [
      `${origin}/api/v1/repos/${repositoryPath}/releases/tags/${encodeURIComponent(tag)}`,
      `${origin}/api/v3/repos/${repositoryPath}/releases/tags/${encodeURIComponent(tag)}`,
      `${origin}/api/v4/projects/${encodeURIComponent(reference.repositoryPath)}/releases/${encodeURIComponent(tag)}`,
    ];
  },
  releasePageUrl(reference, release) {
    if (!release.tag_name) return undefined;
    const gitlab = taggedReleasePage(reference, release.tag_name, "gitlab");
    if (gitlab && release.webUrl === gitlab) return gitlab;
    return taggedReleasePage(reference, release.tag_name, "github");
  },
  normalize: normalizeRelease,
};