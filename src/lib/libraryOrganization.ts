export type Organization = { categories: string[]; assignments: Record<string,string[]>; tags: Record<string,string[]> };
const MAX_NAMES = 100;
const MAX_APP_CATEGORIES = 30;
export function normalizeLabels(value: unknown, limit = 30): string[] {
  if (!Array.isArray(value)) return [];
  const output: string[] = [];
  for (const raw of value) {
    if (typeof raw !== "string") continue;
    const label = raw.trim();
    if (!label || label.length > 64 || /[\u0000-\u001f\u007f]/.test(label) || output.some(item => item.toLowerCase() === label.toLowerCase())) continue;
    output.push(label);
    if (output.length >= limit) break;
  }
  return output;
}
export function normalizeOrganization(input: unknown, ids: string[]): Organization {
  const raw = input && typeof input === "object" ? input as Partial<Organization> : {};
  const categories = normalizeLabels(raw.categories,MAX_NAMES);
  const assignments: [string,string[]][] = [], tags: [string,string[]][] = [];
  for (const id of ids) {
    const assigned = raw.assignments && Object.hasOwn(raw.assignments,id) ? normalizeLabels(raw.assignments[id]) : [];
    const matched = categories.filter(category => assigned.includes(category));
    if (matched.length) assignments.push([id,matched]);
    const labels = raw.tags && Object.hasOwn(raw.tags,id) ? normalizeLabels(raw.tags[id]) : [];
    if (labels.length) tags.push([id,labels]);
  }
  return { categories, assignments:Object.fromEntries(assignments),tags:Object.fromEntries(tags) };
}
export function changeCategory(value: Organization, oldName: string | null, nextName: string | null): Organization {
  if (oldName !== null && !value.categories.includes(oldName)) throw new Error("Category not found.");
  const next = nextName === null ? null : normalizeLabels([nextName])[0];
  if (nextName !== null && !next) throw new Error("Enter a category name of 1–64 characters.");
  if (next && value.categories.some(name => name !== oldName && name.toLowerCase() === next.toLowerCase())) throw new Error("Category already exists.");
  if (!oldName && value.categories.length >= MAX_NAMES) throw new Error("Category limit reached.");
  const categories = oldName ? value.categories.flatMap(name => name === oldName ? (next ? [next] : []) : [name]) : next ? [...value.categories,next] : value.categories;
  const assignments = Object.fromEntries(Object.entries(value.assignments).map(([id,names]) => [id,names.flatMap(name => name === oldName ? (next ? [next] : []) : [name])]));
  return {...value,categories,assignments};
}
export function setAppLabels(value: Organization,id: string,categoryNames: string[],tagNames: string[]): Organization {
  const categories = value.categories.filter(name => categoryNames.includes(name));
  if (categories.length > MAX_APP_CATEGORIES) throw new Error("An application can belong to at most 30 categories.");
  return {...value,assignments:{...value.assignments,[id]:categories},tags:{...value.tags,[id]:normalizeLabels(tagNames)}};
}
