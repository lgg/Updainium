import { RE2JS } from "re2js";

const MAX_PATTERN = 256;
const MAX_INPUT = 1024;
const MAX_PROGRAM = 4096;
const MAX_CACHE = 32;
const encoder=new TextEncoder();
export function boundedPatternText(value:unknown,limit:number):value is string{
  if(typeof value!=="string"||value.length>limit||encoder.encode(value).length>limit||/[\x00-\x1f\x7f-\x9f]/.test(value))return false;
  try{encodeURIComponent(value);return true;}catch{return false;}
}
const cache = new Map<string, RE2JS>();

export function compileSafePattern(value: string): RE2JS {
  if(!boundedPatternText(value,MAX_PATTERN))throw Error("Invalid pattern.");
  const pattern = value.trim();
  if (!pattern || pattern.length > MAX_PATTERN) throw new Error("Pattern must contain 1–256 characters.");
  const found = cache.get(pattern);
  if (found) return found;
  // Bound counted-repeat expansion before compilation, including nested groups.
  // RE2JS itself rejects unsupported constructs and excessive repetition counts.
  let expansion = 1;
  for (const match of pattern.matchAll(/\{(\d+)(?:,(\d*))?\}/g)) {
    const n = Math.max(Number(match[1]), Number(match[2] || match[1]), 1);
    expansion *= n;
    if (expansion > MAX_PROGRAM) throw new Error("Pattern repetition is too large.");
  }
  const expression = RE2JS.compile(RE2JS.translateRegExp(pattern),RE2JS.CASE_INSENSITIVE);
  if (expression.programSize() > MAX_PROGRAM || expression.groupCount() > 32) throw new Error("Pattern is too complex.");
  if (cache.size >= MAX_CACHE) cache.delete(cache.keys().next().value!);
  cache.set(pattern,expression);
  return expression;
}
export function validSafePattern(value: unknown): boolean {
  if(!boundedPatternText(value,MAX_PATTERN))return false;
  if (!value.trim()) return true;
  try { compileSafePattern(value); return true; } catch { return false; }
}
export function safePatternMatches(pattern: string, value: string): boolean {
  return boundedPatternText(value,MAX_INPUT) && compileSafePattern(pattern).test(value);
}
export function capturedVersion(pattern: string, value: string): string | undefined {
  if (!boundedPatternText(value,MAX_INPUT)) return undefined;
  const expression = compileSafePattern(pattern);
  if (expression.groupCount() !== 1 && !Object.hasOwn(expression.namedGroups(),"version")) {
    throw new Error("Version extraction requires one capture group or a named version group.");
  }
  const match = expression.exec(value);
  const index = expression.namedGroups().version ?? 1;
  return match?.[index] ?? undefined;
}
export function validVersionPattern(pattern: unknown): boolean {
  if(!boundedPatternText(pattern,MAX_PATTERN))return false;
  if (!pattern.trim()) return true;
  try {
    const expression = compileSafePattern(pattern);
    return expression.groupCount() === 1 || Object.hasOwn(expression.namedGroups(),"version");
  } catch { return false; }
}
