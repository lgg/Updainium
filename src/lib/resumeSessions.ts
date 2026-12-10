export type ResumeSession = {
  wasRunning:boolean;
  targetVersion:string;
  launchPath?:string;
  savedAt:number;
};
const maxAge = 24 * 60 * 60 * 1000;

export function parseResumeSessions(saved: string | null, now=Date.now()): Record<string, ResumeSession | undefined> {
  const result: Record<string, ResumeSession | undefined> = Object.create(null);
  if (!saved || saved.length > 1024 * 1024) return result;
  let parsed: unknown;
  try { parsed = JSON.parse(saved); } catch { return result; }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return result;
  for (const [id, value] of Object.entries(parsed)) {
    if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(id) || ["constructor","prototype","__proto__"].includes(id)) continue;
    if (!value || typeof value !== "object" || Array.isArray(value)) continue;
    const session = value as Partial<ResumeSession>;
    if (session.wasRunning !== true || typeof session.targetVersion !== "string" ||
        !session.targetVersion.trim() || session.targetVersion.length > 256 ||
        typeof session.savedAt !== "number" || !Number.isFinite(session.savedAt) ||
        session.savedAt < now - maxAge || session.savedAt > now ||
        (session.launchPath !== undefined && (typeof session.launchPath !== "string" || session.launchPath.length > 4096 || /[\u0000-\u001f]/.test(session.launchPath)))) continue;
    result[id] = { wasRunning: true, targetVersion: session.targetVersion, launchPath: session.launchPath, savedAt: session.savedAt };
  }
  return result;
}
