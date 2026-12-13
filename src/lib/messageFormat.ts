export function formatMessage(value:string,variables:Record<string,unknown>,locale:string):string{
 return value.replace(/\{(\w+),\s*plural,\s*((?:(?:=\d+|zero|one|two|few|many|other)\s*\{[^{}]*\}\s*)+)\}/g,(match,name,body)=>{
  const count=variables[name];
  if(typeof count!=="number"||!Number.isFinite(count))return match;
  const forms=new Map<string,string>(Array.from((body as string).matchAll(/(=\d+|zero|one|two|few|many|other)\s*\{([^{}]*)\}/g),m=>[m[1],m[2]] as const));
  let category:string;try{category=new Intl.PluralRules(locale.replace(/_/g,"-")).select(count);}catch{category=new Intl.PluralRules("en").select(count);}
  return (forms.get("="+count)??forms.get(category)??forms.get("other")??match).replace(/#/g,String(count));
 }).replace(/\{(\w+)\}/g,(match,name)=>variables[name]==null?match:String(variables[name]));
}
