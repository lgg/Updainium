import {evidenceTimestamp} from "./timestampEvidence.ts";
export {evidenceTimestamp as releaseTimestamp} from "./timestampEvidence.ts";
export function formatReleaseDate(value: unknown, unavailable: string): string {
  const timestamp=evidenceTimestamp(value);
  if(timestamp===undefined)return unavailable;
  const dateOnly=typeof value==="string"&&/^\d{4}-\d{2}-\d{2}$/.test(value);
  return new Intl.DateTimeFormat("en",{dateStyle:"medium",...(dateOnly?{timeZone:"UTC"}:{})}).format(new Date(timestamp));
}
