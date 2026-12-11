import { t } from "../i18n.ts";
import { giteaProvider } from "./gitea.ts";
import { githubProvider } from "./github.ts";
import { gitlabProvider } from "./gitlab.ts";
import type { Provider, SourceReference } from "./types.ts";
import type { PrivateProvider } from "../privateAccess.ts";

const builtInProviders: Provider[] = [githubProvider, gitlabProvider, giteaProvider];
type Registration={provider:Provider};
let registrations:Registration[][]=builtInProviders.map(provider=>[{provider}]);
function activeProviders():Provider[]{return registrations.map(stack=>stack[stack.length-1].provider);}
const privateWrappers=new WeakSet<Provider>();
export function isBuiltInProvider(provider:Provider,privateProvider?:PrivateProvider):boolean{
  return privateProvider
    ?provider.id===privateProvider&&(builtInProviders.includes(provider)||privateWrappers.has(provider))
    :builtInProviders.includes(provider);
}

export function resetProviders(): void {
  registrations=builtInProviders.map(provider=>[{provider}]);
}

export function registerProvider(provider: Provider): () => void {
  if (!isProvider(provider)) throw new TypeError("Invalid release provider contract.");
  const entry={provider};
  const existing=registrations.find(items=>items[0].provider.id===provider.id);
  const stack=existing??[];
  if(!existing)registrations.unshift(stack);
  stack.push(entry);
  return ()=>{
    if(!registrations.includes(stack))return;
    const index=stack.indexOf(entry);
    if(index>=0)stack.splice(index,1);
    if(!stack.length)registrations=registrations.filter(items=>items!==stack);
  };
}

export function isProvider(value: unknown): value is Provider {
  if (!value || typeof value !== "object") return false;
  const candidate = value as Partial<Provider>;
  return (
    (candidate.contractVersion === undefined || candidate.contractVersion === 1) &&
    (candidate.releasePageApiUrls === undefined || typeof candidate.releasePageApiUrls === "function") &&
    (candidate.releaseByTagApiUrls === undefined || typeof candidate.releaseByTagApiUrls === "function") &&
    (candidate.releasePageUrl === undefined || typeof candidate.releasePageUrl === "function") &&
    (candidate.assetScore === undefined || typeof candidate.assetScore === "function") &&
    typeof candidate.id === "string" &&
    /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(candidate.id) &&
    typeof candidate.match === "function" &&
    typeof candidate.reference === "function" &&
    typeof candidate.repoApiUrl === "function" &&
    typeof candidate.releaseApiUrls === "function" &&
    typeof candidate.normalize === "function"
  );
}

export function resolveProvider(input: string | URL, privateProvider?:PrivateProvider): {
  provider: Provider;
  reference: SourceReference;
} {
  let url: URL;
  try {
    url = typeof input === "string" ? new URL(input) : input;
  } catch {
    throw new Error(t("validation.enterValidUrl"));
  }
  if (url.protocol !== "https:" || url.username || url.password) {
    throw new Error(t("validation.httpsUrl"));
  }
  if(privateProvider&&(url.search||url.hash))throw new Error("Private repository URLs cannot contain query parameters or fragments.");
  if(privateProvider==="github"&&url.origin!=="https://github.com")throw new Error("GitHub private access currently supports github.com only.");
  const selected = privateProvider ? builtInProviders.find(candidate=>candidate.id===privateProvider) : activeProviders().find(candidate=>candidate.match(url));
  if(!selected&&!privateProvider)throw new Error("No release provider matches this repository.");
  if(!selected)throw new Error("Unsupported private provider.");
  const provider=privateProvider==="gitea"?{...selected,
    releaseApiUrls:(reference:SourceReference)=>selected.releaseApiUrls(reference).slice(0,1),
    releasePageApiUrls:selected.releasePageApiUrls?(reference:SourceReference,page:number,size:number)=>selected.releasePageApiUrls!(reference,page,size).slice(0,1):undefined,
    releaseByTagApiUrls:selected.releaseByTagApiUrls?(reference:SourceReference,tag:string)=>selected.releaseByTagApiUrls!(reference,tag).slice(0,1):undefined}:selected;
  if(privateProvider==="gitea")privateWrappers.add(provider);
  const reference = provider.reference(url);
  if (reference.repositoryPath.split("/").length < 2) {
    throw new Error(t("validation.publicRepository"));
  }
  return { provider, reference };
}
