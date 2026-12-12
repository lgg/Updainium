export const bundledThemes=[
 {name:"Catppuccin Latte.css",css:":root{--up-bg:#eff1f5;--up-surface:#e6e9ef;--up-surface-raised:#dce0e8;--up-surface-muted:#ccd0da;--up-text:#4c4f69;--up-muted:#5c5f77;--up-subtle:#6c6f85;--up-border:#bcc0cc;--up-accent:#8839ef;}"},
 {name:"Catppuccin Mocha.css",css:":root{--up-bg:#1e1e2e;--up-surface:#181825;--up-surface-raised:#313244;--up-surface-muted:#45475a;--up-text:#cdd6f4;--up-muted:#bac2de;--up-subtle:#a6adc8;--up-border:#585b70;--up-accent:#cba6f7;}"}
] as const;
export function themePreview(css:string):Record<string,string>{
 const values:Record<string,string>={};
 const cleaned=css.replace(/\/\*[\s\S]*?\*\//g,"");
 if(/["'@]/.test(cleaned))return values;
 const priority=new Set<string>();
 for(const rule of cleaned.matchAll(/([^{}]+)\{([^{}]*)\}/g)){
   if(rule[1].trim()!==":root")continue;
   for(const declaration of rule[2].split(";")){
     const match=declaration.match(/^\s*--up-(bg|surface|surface-raised|surface-muted|text|muted|subtle|border|accent)\s*:\s*(.*?)\s*$/i);
     if(!match)continue;
     const key=match[1].toLowerCase(),important=/\s*!important\s*$/i.test(match[2]);
     if(priority.has(key)&&!important)continue;
     const value=match[2].replace(/\s*!important\s*$/i,"").trim();
     if(/^#(?:[0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(value))values[key]=value;
     else delete values[key];
     if(important)priority.add(key);
   }
 }
 return values;
}
function luminance(raw:string|undefined):number|undefined{
 if(!raw||!/^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i.test(raw))return;
 const hex=raw.length===4?raw.slice(1).split("").map(c=>c+c).join(""):raw.slice(1);
 const channels=hex.match(/../g)!.map(x=>parseInt(x,16)/255).map(v=>v<=0.04045?v/12.92:((v+0.055)/1.055)**2.4);
 return channels[0]*0.2126+channels[1]*0.7152+channels[2]*0.0722;
}
export function paletteScheme(palette:Record<string,string>):"light"|"dark"|undefined{
 const light=luminance(palette.bg);return light===undefined?undefined:light>0.179?"light":"dark";
}
export function contrastForeground(color:string|undefined):"#000000"|"#ffffff"|undefined{
 const light=luminance(color);return light===undefined?undefined:light>0.179?"#000000":"#ffffff";
}
export const builtinPalettes=[
 {name:"Updainium Light.css",label:"Light",css:":root{--up-bg:#fff8ff;--up-surface:#f7f0f8;--up-surface-raised:#fffaff;--up-surface-muted:#eee7f0;--up-text:#24212a;--up-muted:#56515d;--up-subtle:#625b69;--up-border:#e9e0ec;--up-accent:#705394;}"},
 {name:"Updainium Black.css",label:"Black",css:":root{--up-bg:#000000;--up-surface:#101010;--up-surface-raised:#181818;--up-surface-muted:#242424;--up-text:#ffffff;--up-muted:#bfbfbf;--up-subtle:#aaaaaa;--up-border:#333333;--up-accent:#d2b7ff;}"}
] as const;

export function compareThemeVersions(a:string,b:string):number|undefined{
  const parse=(v:string)=>/^(?:0|[1-9]\d{0,8})\.(?:0|[1-9]\d{0,8})\.(?:0|[1-9]\d{0,8})$/.test(v)?v.split(".").map(Number):undefined;
  const left=parse(a),right=parse(b);
  if(!left||!right)return;
  for(let i=0;i<3;i++){if(left[i]!==right[i])return left[i]>right[i]?1:-1;}
  return 0;
}
