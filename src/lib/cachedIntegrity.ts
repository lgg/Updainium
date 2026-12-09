import type { TrackedSource } from "./catalog.ts";
export function assessCachedIntegrity(source:Pick<TrackedSource,"sha256"|"downloadedSha256">,actual:string) {
  const expected=source.sha256 ?? source.downloadedSha256;
  const matches=Boolean(expected && /^[a-f0-9]{64}$/i.test(expected) && expected.toLowerCase()===actual.toLowerCase());
  return {matches, downloadedSha256:source.downloadedSha256 ?? (source.sha256 && matches ? actual : undefined), hashVerified: source.sha256 ? matches : undefined, verificationStatus: matches ? (source.sha256 ? "verified" : "unavailable") : "failed"} as const;
}
