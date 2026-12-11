export type Organization = { categories: string[]; assignments: Record<string,string[]>; tags: Record<string,string[]> };
const MAX_NAMES = 100;
const MAX_APP_CATEGORIES = 30;
const MAX_TAGS = 30;
const labelKey=(value:string)=>value.toLowerCase();
function validLabel(value:string):boolean{
  return value.length>0&&value.length<=64&&!/[\u0000-\u001f\u007f-\u009f]/.test(value);
}
export function normalizePreferenceIds(value:unknown,ids:readonly string[]):string[]{
  const known=new Set(ids);
  return Array.isArray(value)?[...new Set(value.filter((id):id is string=>typeof id==="string"&&known.has(id)))]:[];
}
type FavoriteSource={id:string;favorite?:boolean;favorited?:boolean;favourite?:boolean;isFavorite?:boolean;isFavorited?:boolean;isFavourite?:boolean};
export function libraryPreferences(plugins:Record<string,unknown>,sources:readonly FavoriteSource[]):Record<string,unknown>{
  const ids=sources.map(source=>source.id);
  const next={...plugins};
  const legacy=sources.filter(source=>[source.favorite,source.favorited,source.favourite,source.isFavorite,source.isFavorited,source.isFavourite].some(value=>value===true)).map(source=>source.id);
  if(Object.hasOwn(plugins,"favorites")||legacy.length)next.favorites=normalizePreferenceIds(Object.hasOwn(plugins,"favorites")?plugins.favorites:legacy,ids);
  if(Object.hasOwn(plugins,"pinned"))next.pinned=normalizePreferenceIds(plugins.pinned,ids);
  if(Object.hasOwn(plugins,"libraryOrganization"))next.libraryOrganization=normalizeOrganization(plugins.libraryOrganization,ids);
  return next;
}
export function matchesLabel(labels:readonly string[],label:string):boolean{
  return labels.some(value=>labelKey(value)===labelKey(label));
}
export function tagOptions(value:Organization):string[]{
  const names=new Map<string,string>();
  for(const label of Object.values(value.tags).flat()){
    if(!names.has(labelKey(label)))names.set(labelKey(label),label);
  }
  return [...names.values()].sort((a,b)=>a.localeCompare(b));
}
export function parseTagDraft(input:string):string[]{
  const labels=input.split(",").map(label=>label.trim()).filter(Boolean);
  if(labels.some(label=>!validLabel(label)))throw Error("Each tag must contain 1–64 characters without control characters.");
  const distinct=[...new Map(labels.map(label=>[labelKey(label),label])).values()];
  if(distinct.length>MAX_TAGS)throw Error("An application can have at most 30 tags.");
  return distinct;
}
export function normalizeLabels(value: unknown, limit = 30): string[] {
  if (!Array.isArray(value)) return [];
  const output: string[] = [];
  for (const raw of value) {
    if (typeof raw !== "string") continue;
    const label = raw.trim();
    if (!validLabel(label) || matchesLabel(output,label)) continue;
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
    const matched = categories.filter(category => matchesLabel(assigned,category));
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
  const categories = value.categories.filter(name => matchesLabel(categoryNames,name));
  if (categories.length > MAX_APP_CATEGORIES) throw new Error("An application can belong to at most 30 categories.");
  return {...value,assignments:{...value.assignments,[id]:categories},tags:{...value.tags,[id]:normalizeLabels(tagNames)}};
}
