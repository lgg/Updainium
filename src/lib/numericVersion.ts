// Bounded decimal strings avoid precision loss and retain the original release identity elsewhere.
export function numericCore(raw:string|null|undefined):string[]|null {
  const match=raw?.match(/^[vV]?(\d{1,32}(?:\.\d{1,32}){0,7})$/);
  return match?match[1].split(".").map(part=>part.replace(/^0+(?=\d)/,"")):null;
}
export function compareDecimal(a:string,b:string):number {
  return a.length!==b.length?Math.sign(a.length-b.length):a===b?0:a<b?-1:1;
}
export function compareNumericCore(a:readonly string[],b:readonly string[]):number {
  for(let i=0;i<Math.max(a.length,b.length);i++){
    const order=compareDecimal(a[i]??"0",b[i]??"0");if(order)return order;
  }
  return 0;
}
export function sameMajorUpgrade(from:string|null|undefined,to:string):boolean{
  // Leading zeros may identify an alternative scheme; allow manual comparison but not unattended changes.
  const unambiguous=(raw:string|null|undefined)=>!!raw&&raw===raw.trim()&&/^[vV]?(?:0|[1-9]\d{0,31})(?:\.(?:0|[1-9]\d{0,31})){0,7}$/.test(raw);
  if(!unambiguous(from)||!unambiguous(to))return false;
  const a=numericCore(from),b=numericCore(to);
  return !!a&&!!b&&a[0]===b[0]&&compareNumericCore(b,a)>0;
}
