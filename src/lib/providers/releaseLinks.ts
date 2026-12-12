import type { Provider, Release, SourceReference } from "./types.ts";
import { validReviewTag } from "../releaseReview.ts";

function httpsUrl(value: string | undefined): URL | undefined {
  if (!value) return undefined;
  try {
    const url = new URL(value);
    return url.protocol === "https:" && !url.username && !url.password && !url.search && !url.hash ? url : undefined;
  } catch {
    return undefined;
  }
}

export function repositoryPageUrl(value: string): string | undefined {
  const url = httpsUrl(value);
  if (!url || url.pathname.split("/").filter(Boolean).length < 2) return undefined;
  return url.href.replace(/\/$/, "");
}

export function repositoryChildUrl(repository: string, value: string | undefined): string | undefined {
  const root = httpsUrl(repositoryPageUrl(repository));
  const child = httpsUrl(value);
  if (!root || !child || child.origin !== root.origin ||
      !child.pathname.startsWith(root.pathname.replace(/\/$/, "") + "/")) return undefined;
  return child.href;
}

export function taggedReleasePage(reference: SourceReference, tag: string, route: "github" | "gitlab"): string | undefined {
  const root = repositoryPageUrl(reference.url);
  if (!root || !validReviewTag(tag)) return undefined;
  try {
    const suffix = route === "gitlab" ? "/-/releases/" : "/releases/tag/";
    return repositoryChildUrl(root, root + suffix + encodeURIComponent(tag));
  } catch {
    return undefined;
  }
}

export function resolveReleasePageUrl(provider: Provider, reference: SourceReference, release: Release): string | undefined {
  if (!validReviewTag(release.tag_name) || !provider.releasePageUrl) return undefined;
  return repositoryChildUrl(reference.url, provider.releasePageUrl(reference, release));
}

/** A persisted link must still identify the exact observed tag under the active provider. */
export function storedReleasePageUrl(provider: Provider, reference: SourceReference, tag: string | undefined, stored: string | undefined): string | undefined {
  if (!validReviewTag(tag)) return undefined;
  const candidate = repositoryChildUrl(reference.url, stored);
  if (!candidate) return undefined;
  const expected = resolveReleasePageUrl(provider, reference, { tag_name: tag, webUrl: candidate, assets: [] });
  return candidate === expected ? candidate : undefined;
}
