export function formatMessage(value:string,variables:Record<string,unknown>,locale:string):string{
 return value.replace(/\{(\w+),\s*plural,\s*((?:(?:=\d+|zero|one|two|few|many|other)\s*\{[^{}]*\}\s*)+)\}/g,(match,name,body)=>{
  const count=variables[name];
  if(typeof count!=="number"||!Number.isFinite(count))return match;
  const forms=new Map([...body.matchAll(/(=\d+|zero|one|two|few|many|other)\s*\{([^{}]*)\}/g)].map((m:string[])=>[m[1],m[2]]));
  let category:string;try{category=new Intl.PluralRules(locale.replace(/_/g,"-")).select(count);}catch{category=new Intl.PluralRules("en").select(count);}
  return (forms.get("="+count)??forms.get(category)??forms.get("other")??match).replace(/#/g,String(count));
 }).replace(/\{(\w+)\}/g,(match,name)=>variables[name]==null?match:String(variables[name]));
}
