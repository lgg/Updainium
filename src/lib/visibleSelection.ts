export function retainVisibleSelection(selected:ReadonlySet<string>,visible:Iterable<string>):Set<string>{
  const allowed=new Set(visible);
  return new Set([...selected].filter(id=>allowed.has(id)));
}
