export const bundledThemes=[
 {name:"Catppuccin Latte.css",css:":root{--up-bg:#eff1f5;--up-surface:#e6e9ef;--up-surface-raised:#dce0e8;--up-surface-muted:#ccd0da;--up-text:#4c4f69;--up-muted:#5c5f77;--up-subtle:#6c6f85;--up-border:#bcc0cc;--up-accent:#8839ef;}"},
 {name:"Catppuccin Mocha.css",css:":root{--up-bg:#1e1e2e;--up-surface:#181825;--up-surface-raised:#313244;--up-surface-muted:#45475a;--up-text:#cdd6f4;--up-muted:#bac2de;--up-subtle:#a6adc8;--up-border:#585b70;--up-accent:#cba6f7;}"}
] as const;
export function themePreview(css:string):Record<string,string>{
  // A deliberately inert palette sample: no arbitrary selectors or CSS resource functions.
  const values:Record<string,string>={};
  for(const match of css.matchAll(/--up-(bg|surface|surface-raised|surface-muted|text|muted|subtle|border|accent)\s*:\s*(#[0-9a-f]{3,8})\s*(?:!important\s*)?(?=[;}])/gi)){
    if([4,5,7,9].includes(match[2].length))values[match[1].toLowerCase()]=match[2];
  }
  return values;
}

export function compareThemeVersions(a:string,b:string):number|undefined{
  const parse=(v:string)=>/^(?:0|[1-9]\d{0,8})\.(?:0|[1-9]\d{0,8})\.(?:0|[1-9]\d{0,8})$/.test(v)?v.split(".").map(Number):undefined;
  const left=parse(a),right=parse(b);
  if(!left||!right)return;
  for(let i=0;i<3;i++){if(left[i]!==right[i])return left[i]>right[i]?1:-1;}
  return 0;
}
