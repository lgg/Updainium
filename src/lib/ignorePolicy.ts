type IgnorePolicy={ignoreIndefinitely?:unknown;ignoredUntil?:unknown};
const months=["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"];
function validDay(year:number,month:number,day:number):boolean{
  if(year<1970||year>9999||month<1||month>12||day<1||day>31)return false;
  const date=new Date(Date.UTC(year,month-1,day));
  return date.getUTCFullYear()===year&&date.getUTCMonth()===month-1&&date.getUTCDate()===day;
}
/** Native timestamps accept RFC3339, ISO date-only, and HTTP-date. Reject
 * locale-dependent or silently normalized dates rather than resuming updates. */
export function ignoreTimestamp(value:unknown):number|undefined{
  if(typeof value!=="string"||value.length>64||value.trim()!==value)return;
  const iso=value.match(/^(\d{4})-(\d{2})-(\d{2})(?:[Tt ](\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,9}))?([Zz]|[+-]\d{2}:\d{2}))?$/);
  let normalized=value;
  if(iso){
    if(!validDay(Number(iso[1]),Number(iso[2]),Number(iso[3])))return;
    if(iso[4]!==undefined&&(Number(iso[4])>23||Number(iso[5])>59||Number(iso[6])>59))return;
    if(iso[8]&&iso[8].length>1&&(Number(iso[8].slice(1,3))>23||Number(iso[8].slice(4))>59))return;
    normalized=value.replace(" ","T");
  }else{
    const imf=value.match(/^(Mon|Tue|Wed|Thu|Fri|Sat|Sun), (\d{2}) (Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) (\d{4}) (\d{2}):(\d{2}):(\d{2}) GMT$/);
    const old=value.match(/^(Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday), (\d{2})-(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)-(\d{2}) (\d{2}):(\d{2}):(\d{2}) GMT$/);
    const asc=value.match(/^(Mon|Tue|Wed|Thu|Fri|Sat|Sun) (Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) ( [1-9]|[12]\d|3[01]) (\d{2}):(\d{2}):(\d{2}) (\d{4})$/);
    if(!imf&&!old&&!asc)return;
    const weekday=(imf??old??asc)![1].slice(0,3);
    const month=months.indexOf(asc?asc[2]:(imf??old)![3])+1;
    const day=Number(asc?asc[3]:(imf??old)![2]);
    const short=old?Number(old[4]):undefined;
    const year=short===undefined?Number(asc?asc[7]:imf![4]):short>=70?1900+short:2000+short;
    const h=Number(asc?asc[4]:(imf??old)![5]),m=Number(asc?asc[5]:(imf??old)![6]),s=Number(asc?asc[6]:(imf??old)![7]);
    if(!validDay(year,month,day)||h>23||m>59||s>59)return;
    const date=new Date(Date.UTC(year,month-1,day,h,m,s));
    if(date.toUTCString().slice(0,3)!==weekday)return;
    normalized=date.toISOString();
  }
  const timestamp=Date.parse(normalized);
  return Number.isSafeInteger(timestamp)&&timestamp>=0?timestamp:undefined;
}
export function isIgnored(source:IgnorePolicy|null|undefined,now:Date=new Date()):boolean{
  if(!source)return false;
  if(source.ignoreIndefinitely!=null&&source.ignoreIndefinitely!==false)return true;
  if(source.ignoredUntil==null)return false;
  const until=ignoreTimestamp(source.ignoredUntil);
  return until===undefined||!Number.isFinite(now.getTime())||now.getTime()<until;
}
export function isIgnoreExpired(source:IgnorePolicy|null|undefined,now:Date=new Date()):boolean{
  if(!source||source.ignoreIndefinitely!=null&&source.ignoreIndefinitely!==false)return false;
  const until=ignoreTimestamp(source.ignoredUntil);
  return until!==undefined&&Number.isFinite(now.getTime())&&now.getTime()>=until;
}

export function getIgnoredApps<T extends IgnorePolicy>(sources:T[],now:Date=new Date()):T[]{
  return (sources??[]).filter(source=>isIgnored(source,now));
}
export function getActiveApps<T extends IgnorePolicy>(sources:T[],now:Date=new Date()):T[]{
  return (sources??[]).filter(source=>!isIgnored(source,now));
}
