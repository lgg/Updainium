export type BackupRestoreChoices = Readonly<{
  mode: "merge" | "replace";
  preferences: boolean;
  schedule: boolean;
  appearance: boolean;
}>;

export function captureBackupRestoreChoices(mode: BackupRestoreChoices["mode"], preferences: boolean, schedule: boolean, appearance: boolean): BackupRestoreChoices {
  return Object.freeze({mode, preferences, schedule: preferences && schedule, appearance});
}

export function backupReviewMatches<T extends object, U extends object>(backup: T, reviewed: U, activeBackup: T | null, activeReview: U | null, current: U): boolean {
  return backup === activeBackup && reviewed === activeReview && reviewed === current;
}

export function backupReplacementRemovals<T extends {url: string}>(local: readonly T[], incoming: readonly {url: string}[], sourceKey: (url: string) => string): T[] {
  const retained = new Set(incoming.map(source => sourceKey(source.url)));
  return local.filter(source => {
    try { return !retained.has(sourceKey(source.url)); }
    catch { return true; }
  });
}
