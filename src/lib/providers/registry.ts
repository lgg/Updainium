import { t } from "../i18n.ts";
import { giteaProvider } from "./gitea.ts";
import { githubProvider } from "./github.ts";
import { gitlabProvider } from "./gitlab.ts";
import type { Provider, SourceReference } from "./types.ts";

const builtInProviders: Provider[] = [githubProvider, gitlabProvider, giteaProvider];
let providers: Provider[] = [...builtInProviders];

export function resetProviders(): void {
  providers = [...builtInProviders];
}

export function registerProvider(provider: Provider): void {
  const index = providers.findIndex((item) => item.id === provider.id);
  if (index >= 0) providers[index] = provider;
  else providers.unshift(provider);
}

export function isProvider(value: unknown): value is Provider {
  if (!value || typeof value !== "object") return false;
  const candidate = value as Partial<Provider>;
  return (
    (candidate.contractVersion === undefined || candidate.contractVersion === 1) &&
    (candidate.releasePageApiUrls === undefined || typeof candidate.releasePageApiUrls === "function") &&
    typeof candidate.id === "string" &&
    candidate.id.length > 0 &&
    typeof candidate.match === "function" &&
    typeof candidate.reference === "function" &&
    typeof candidate.repoApiUrl === "function" &&
    typeof candidate.releaseApiUrls === "function" &&
    typeof candidate.normalize === "function"
  );
}

export function resolveProvider(input: string | URL, privateProvider?: "github"|"gitlab"|"gitea"): {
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
  const provider =
    privateProvider ? builtInProviders.find(candidate=>candidate.id===privateProvider)! :
      (providers.find((candidate) => candidate.match(url)) ?? providers[providers.length - 1]);
  if(privateProvider==="github"&&(url.hostname!=="github.com"||url.port))throw new Error("Private GitHub repositories must use github.com.");
  if(privateProvider&&privateProvider!=="github"&&["github.com","api.github.com"].includes(url.hostname))throw new Error("Select GitHub for github.com.");
  const reference = provider.reference(url);
  if (reference.repositoryPath.split("/").length < 2) {
    throw new Error(t("validation.publicRepository"));
  }
  return { provider, reference };
}
