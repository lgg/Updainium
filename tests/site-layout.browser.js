// No browser dependencies: use a real browser on a local static build.
export async function checkSiteLayout(pages,{widths=[320,375,768,1280],themes=["light","dark"]}={}){
 const results=[];
 for(const page of pages)for(const width of widths)for(const theme of themes){
  const frame=document.createElement("iframe");
  frame.style.cssText="display:block;border:0;width:"+width+"px;height:850px";
  // Layout-only fixture: do not run the app's network or storage scripts.
  frame.setAttribute("sandbox","allow-same-origin");
  try{
   const loaded=new Promise((resolve,reject)=>{
    const timer=setTimeout(()=>reject(Error("Layout fixture load timed out")),5000);
    frame.onload=()=>{clearTimeout(timer);resolve();};
    frame.onerror=()=>{clearTimeout(timer);reject(Error("Layout fixture load failed"));};
   });
   if(typeof page.html==="string")frame.srcdoc=page.html;else frame.src=page.url;
   document.body.append(frame);await loaded;
   const d=frame.contentDocument,w=frame.contentWindow;
   if(!d||!w)throw Error("Layout fixtures must be same-origin");
   d.documentElement.dataset.theme=theme;
   const root=d.documentElement,skip=d.querySelector("a.skip"),main=d.querySelector("main#main");
   const overflow=root.scrollWidth-root.clientWidth;
   const current=d.querySelectorAll('nav a[aria-current="page"]').length;
   const missingLabels=[...d.querySelectorAll("input,select,button")].filter(e=>!e.getAttribute("aria-label")&&!e.getAttribute("aria-labelledby")&&!e.labels?.length&&!e.textContent.trim()).length;
   skip?.focus();
   const rect=skip?.getBoundingClientRect();
   const skipVisible=!!rect&&rect.left>=0&&rect.right<=root.clientWidth&&rect.top>=0&&rect.bottom<=root.clientHeight;
   const codeBlocks=[...d.querySelectorAll("pre")].every(e=>e.getBoundingClientRect().right<=root.clientWidth&&w.getComputedStyle(e).overflowX==="auto");
   const pass=overflow<=1&&current===1&&missingLabels===0&&main?.getAttribute("tabindex")==="-1"&&skip?.getAttribute("href")==="#main"&&skipVisible&&codeBlocks;
   results.push({route:page.route,width,theme,overflow,current,missingLabels,skipVisible,codeBlocks,pass});
  }finally{frame.remove();}
 }
 return results;
}
