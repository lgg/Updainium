# Providers and plugins

Updainium reads release data through providers. A provider turns a repository
URL into API URLs and converts the API response into the release shape the app
uses. GitHub, GitLab, and Gitea/Forgejo are built in. A local plugin can add
another forge or new commands to the command palette without changing the
application code.

## Built-in providers

The built-in providers cover the most common Git forges:

| Provider | Supported hosts | Notes |
| --- | --- | --- |
| GitHub | `github.com` | Uses the GitHub REST API (`api.github.com`). Public release tracking is anonymous; explicitly private tracking and projected public search support bearer token authentication. |
| GitLab | `gitlab.com`, self-hosted GitLab | Uses the GitLab Releases API (`/api/v4/projects/:id/releases`). Supports public projects. |
| Gitea / Forgejo | `codeberg.org`, self-hosted Gitea and Forgejo | Uses the Gitea Releases API (`/api/v1/repos/:owner/:repo/releases`). Supports public instances. |

Provider normalization and endpoint planning run in the frontend; built-in release checks and history use the Rust HTTPS transport with bounded responses, credential-scoped caching and rate-limit handling. The Rust backend also downloads release assets into the local cache.

## Provider interface

Every provider implements the `Provider` interface defined in
`src/lib/providers/types.ts`:

```ts
export type Provider = {
  id: string;
  match(url: URL): boolean;
  reference(url: URL): SourceReference;
  repoApiUrl(reference: SourceReference): string;
  releaseApiUrls(reference: SourceReference): string[];
  normalize(payload: unknown, reference: SourceReference): NormalizedRelease;
};
```

### Methods

- `match(url: URL): boolean`
  Returns `true` if this provider handles the given repository URL. The URL is
  guaranteed to be HTTPS and to contain at least an owner and a repository name.
  Called in order; the first provider that returns `true` is used.

- `reference(url: URL): SourceReference`
  Extracts the repository identity from the URL. The returned `SourceReference`
  contains the normalized `repo` string (for example, `github.com/owner/repo`),
  the canonical repository URL, the `repositoryPath`, and the provider `id`.

- `repoApiUrl(reference: SourceReference): string`
  Returns the API endpoint used to verify that the repository exists and is
  accessible. Called before releases are fetched.

- `releaseApiUrls(reference: SourceReference): string[]`
  Returns an array of API endpoints to try in order when fetching releases.
  The first endpoint that returns an HTTP 200 with parseable data is used. GitHub requests a bounded release list, then applies the selected channel and compatible-asset rules. Alternative endpoints are used only where the provider defines them and the earlier endpoint is not found.

- `normalize(payload: unknown, reference: SourceReference): NormalizedRelease`
  Converts the forge's API response into Updainium's standard `NormalizedRelease`
  shape. The method must handle unexpected payloads defensively and return
  `null` or empty fields when data is missing.

### Normalized release shape

```ts
export type NormalizedRelease = {
  tag_name?: string;
  name?: string;
  published_at?: string | null;
  body?: string | null;
  assets: NormalizedAsset[];
};

export type NormalizedAsset = {
  name: string;
  browser_download_url: string;
  sha256?: string;
};
```

If the forge provides asset checksums (for example, Gitea provides a `digest`
field), `normalize` should populate `sha256` so the download manager can verify
the file integrity automatically.

## Adding a built-in provider

To add a provider to the Updainium source tree:

1. Create `src/lib/providers/<forge>.ts`.
2. Implement the `Provider` interface and export the provider object.
3. Register the provider in `src/lib/providers/registry.ts`.
4. Add unit tests for `match`, `reference`, `normalize` and any optional capabilities in `tests/`.
5. Run the validation commands below.

Built-in providers are part of the application and must keep the project's
privacy and security rules: no telemetry, no third-party service integrations,
HTTPS only, and no automatic installation or updates.

## User plugins

A user plugin can be a directory with an `updainium.json` manifest or a
self-contained `.js` file. Plugins can contribute providers, commands for the
command palette, and keybindings.

### Plugin directory locations

In production, the application loads plugins from the `plugins` folder inside
the configuration directory:

| System | Plugins directory |
| --- | --- |
| macOS | `~/Library/Application Support/com.livrasand.updainium/plugins` |
| Linux | `~/.config/com.livrasand.updainium/plugins` |
| Windows | `%APPDATA%\com.livrasand.updainium\plugins` |

### Development mode

When developing plugins with `npm run tauri dev`, Updainium can read plugins
directly from a local directory in the project root (`plugins/`) or from a path
set in `VITE_DEV_PLUGINS_DIR`. This allows testing changes immediately without
reinstalling the plugin into the configuration directory.

### Manifest format: `updainium.json`

A manifest-based plugin resides in its own folder inside `plugins/` (for example,
`plugins/sourcehut/` or `plugins/my-plugin/`) and includes an `updainium.json` file:

```json
{
  "id": "sourcehut-provider",
  "version": "0.1.0",
  "engines": {
    "updainium": "^1.4"
  },
  "main": "index.js",
  "contributes": {
    "providers": ["provider.js"],
    "commands": ["commands.js"],
    "keybindings": [
      {
        "command": "sourcehut.sync",
        "key": "mod+shift+s"
      }
    ]
  }
}
```

### Manifest fields

- `id` (required, string): Unique identifier for the plugin.
- `version` (optional, string): Plugin version.
- `engines.updainium` (optional, string): a single SemVer comparator
  (`=`, `<`, `<=`, `>`, `>=`, `^`, `~` or `*`), such as `^1.4` or `>=1.4`.
  Partial numeric versions follow the corresponding prefix/range semantics.
  Compound expressions, malformed versions and incompatible versions are
  rejected rather than approximated. Prerelease applications require an
  explicit prerelease requirement with the same numeric core.
- `main` (optional, string): Entry JavaScript file relative to the plugin folder
  (defaults to `index.js`).
- `contributes.providers` (optional, array): Array of relative JavaScript file
  paths or provider objects.
- `contributes.commands` (optional, array): Array of relative JavaScript file
  paths or command definitions.
- `contributes.keybindings` (optional, array or object): Keybinding definitions
  mapping commands to shortcut combinations.

### Keybinding contributions

Keybindings can be defined as an array of objects or as a mapping:

```json
"keybindings": [
  {
    "command": "sourcehut.sync",
    "key": "ctrl+shift+s",
    "mac": "cmd+shift+s"
  }
]
```

Or:

```json
"keybindings": {
  "sourcehut.sync": "mod+shift+s"
}
```

The `mod` modifier maps to `Cmd` on macOS and `Ctrl` on Windows and Linux.

### Command contributions

A command definition in `updainium.json` or in contributed files has this shape:

```ts
type Command = {
  id: string;
  title: string;
  category?: string;
  keywords?: string[];
  when?: () => boolean;
  run: () => void | Promise<void>;
};
```

If defined in `updainium.json`, the command's execution function can be exported
from `main` (matching the command id). If defined in a contributed JavaScript
file, the full command object with `run` can be exported directly.

### Single-file plugins

For simple cases, a plugin can also be a standalone `.js` file placed directly in
`plugins/`. The file can default-export:

- A provider object.
- A command object.
- An object with `providers` and `commands` arrays.

### Rules

- Use `.js` for JavaScript sources and `.json` for manifests.
- In manifest plugins, file paths in `main` and `contributes` are resolved
  relative to the plugin directory.
- A provider with an existing id replaces the built-in provider with that id.
  New providers are tried before the built-in providers.
- A command with an existing id replaces any previous command with the same id.
- Commands run in the WebView with the application's Tauri capabilities.
- Invalid or incompatible plugins are skipped safely without stopping other
  plugins.

### Example: manifest plugin with provider and command

Folder structure:

```text
plugins/
  sourcehut/
    updainium.json
    index.js
    provider.js
```

`plugins/sourcehut/updainium.json`:

```json
{
  "id": "sourcehut-provider",
  "version": "0.1.0",
  "engines": {
    "updainium": "^1.4"
  },
  "main": "index.js",
  "contributes": {
    "providers": ["provider.js"],
    "keybindings": {
      "sourcehut.open": "mod+alt+s"
    }
  }
}
```

`plugins/sourcehut/provider.js`:

```js
export default {
  id: "sourcehut",
  match(url) {
    return url.hostname === "git.sr.ht";
  },
  reference(url) {
    const parts = url.pathname.split("/").filter(Boolean);
    const repositoryPath = parts.slice(0, 2).join("/");
    return {
      repo: `git.sr.ht/${repositoryPath}`,
      url: `https://git.sr.ht/${repositoryPath}`,
      repositoryPath,
      provider: "sourcehut",
    };
  },
  repoApiUrl(reference) {
    return `https://git.sr.ht/api/${reference.repositoryPath}`;
  },
  releaseApiUrls(reference) {
    return [`https://git.sr.ht/api/${reference.repositoryPath}/releases`];
  },
  normalize(payload) {
    const release = Array.isArray(payload) ? payload[0] : payload;
    return {
      tag_name: release?.tag_name,
      name: release?.name,
      published_at: release?.published_at,
      body: release?.body,
      assets: [],
    };
  },
};
```

`plugins/sourcehut/index.js`:

```js
export default {
  commands: [
    {
      id: "sourcehut.open",
      title: "Open SourceHut",
      category: "SourceHut",
      run() {
        window.open("https://sr.ht", "_blank");
      },
    },
  ],
};
```

## Security

Plugins are trusted code, not sandboxed extensions. They run in the WebView and
have access to the same resources as the application UI: network access through
`fetch`, local storage, clipboard, and the Tauri IPC commands permitted by the
application's capability files.

The application still enforces these boundaries for release checks:

- Network requests during release checks only connect to the URLs returned by
  `repoApiUrl` and `releaseApiUrls`.
- Release downloads are validated by sha256 checksums if the provider returned
  one.
- Tokens are stored in the operating system credential store, not in plugin
  storage or `localStorage`.
- Plugins cannot change the Rust backend, the Tauri capability set, or the
  installed application files through the provider or command interface.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| The plugin does not appear | Confirm `updainium.json` has a valid `id`, that `engines.updainium` matches the app version, and that files are in the plugins folder. |
| The plugin appears but never matches | Check `match`. It receives a `URL` object. Return `true` only for your host. |
| The plugin command does not appear | Confirm the command has `id`, `title`, and `run`. Open the palette with `Cmd/Ctrl+Shift+P`. |
| The repository is rejected | The URL must be HTTPS, must not contain credentials, and must include at least an owner and repository. |
| No release is found | Confirm the repository is public, has a published release, and the API URLs in `releaseApiUrls` are correct. |
| A built-in provider stopped working | A plugin is using the same `id`. Remove the plugin or change its id. |
| A built-in command stopped working | A plugin command is using the same `id`. Remove the plugin or change the command id. |
| The plugin throws on load | Check that files are valid JavaScript and paths in `updainium.json` exist. |

## Validation

```sh
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

For a manual plugin check, run `npm run tauri dev`, place the plugin in the
local `plugins/` directory, open the command palette with `Cmd/Ctrl+Shift+P`,
and confirm the plugin command appears.

## Related files

- `src/lib/providers/types.ts`
- `src/lib/providers/shared.ts`
- `src/lib/providers/github.ts`
- `src/lib/providers/gitlab.ts`
- `src/lib/providers/gitea.ts`
- `src/lib/registry.ts`
- `src/lib/commands.ts`
- `src/lib/keymap.ts`
- `src/lib/CommandPalette.svelte`
- `src/lib/assets.ts`
- `src-tauri/src/lib.rs`


The runtime and release-check flow share one provider registry. Registering a plugin provider affects both paths; resetting the registry restores the built-in providers. Installed-version release notes require an exact tag match and are not substituted with the latest release's notes.


### Provider contract v1

Existing providers without an explicit contract version remain valid. A provider may expose `contractVersion: 1`, `releasePageApiUrls(reference, page, pageSize)` and `releasePageUrl(reference, release)`. The UI discovers release-history capability from the optional pagination method. Each history request fetches a single requested page and uses Link/X-Next-Page response metadata when available; a full page on a provider without pagination metadata permits a user-requested next page. Normalized releases include tag, publication date, draft/prerelease flags, assets and validated release-page URLs. Native transport keeps tokens in the system keychain, attaches GitHub credentials only to supported official API endpoints and private forge credentials to their verified origin/repository scope, scopes in-memory caches to credentials and endpoint, and respects rate limits. Requests time out; dismissed views discard late responses. No background history fetching or external plugin access to credential values is introduced.

## Authenticated private repositories

Choose the private provider explicitly in Add/Edit App. GitHub.com uses the existing API token with repository Contents read permission. GitLab and Gitea/Forgejo use a separate credential per exact HTTPS origin and verified account; configure/revoke it in Settings. Prefer least-privilege read-only tokens. Credentials never enter source settings, backups or URLs. The backend accepts only the tracked repository's metadata endpoints and provider-supported binary paths. GitHub uses its numeric release asset API; GitLab uses same-origin direct release downloads; Gitea/Forgejo uses the repository release download path when the instance accepts token authentication. Login pages, metadata responses, missing credentials and unsupported asset endpoints fail explicitly. Tokens are not forwarded to cross-origin storage redirects. No private repository enumeration is performed. Direct URL tracking and public search remain independent.

Public GitHub search is projected to confirmed public repository names, URLs and bounded descriptions before caching or returning data to the WebView. Ambiguous visibility or mismatched identities are omitted and mark the page incomplete. Both public and authenticated asset URLs must be valid HTTPS endpoints without embedded credentials or fragments; unsupported assets are excluded before selection.

Private release notes are rendered as local plain text (including translations); private repository avatars and embedded remote media are not loaded automatically. Explicit repository/release navigation remains available. Relative images in public GitHub notes use the actual release tag and validated repository path, never a private source or another forge's path.


If a manifest activation or contribution import throws, the loader disposes its registered provider, command and keybinding contributions; another plugin with the same ID can still be considered. User keybindings take precedence over plugin defaults, and removing an overriding registration restores the previous one. This is not a sandbox or rollback of arbitrary side effects of trusted JavaScript. Only install plugins you trust.

Public GitHub release requests deliberately do not carry the account token: a broad credential could otherwise return private releases for a source configured as public. Public tracking therefore uses GitHub's anonymous core rate budget; token-backed public search and explicit private tracking retain their separate authenticated budgets. Private history pages are conditionally revalidated on every request, never served by the local TTL alone; 401/403/404 invalidate cached private pages for that credential. A failed authorization or offline request does not return cached private content. Private endpoint pagination is bounded to 100 items and 1,000 pages, with duplicate query keys rejected.

Release-history responses are capped to the requested 20 rows and report malformed, ambiguous or oversized pages as incomplete instead of presenting a misleading empty or complete page. A private history refresh discards the previous rendered results before network authorization; an access failure cannot leave those results visible in that view.

Plugin discovery treats an existing root manifest as authoritative: an invalid or incompatible manifest cannot fall back to loose JavaScript entry points. Directory entries are bounded, ordered deterministically, and symbolic-link entries are excluded from discovery. Concurrent reload requests share one activation pass. Malformed or modifier-only keybindings are rejected; use `space` for the space key.

Version policy identifiers are limited to 1,024 UTF-8 bytes and must be well-formed Unicode without control characters. The GUI, native package policy and Rust comparison share that boundary. Exact tags remain distinct from numeric display equivalence. Malformed release-channel or extraction settings and invalid filename pattern modes reject the request before provider network access; they do not silently select the default channel or disable a filter. The existing bounded RE2JS engine and restricted native extraction subset remain unchanged.

Local single-file import uses the command palette and a native file picker after an explicit trust warning. It accepts a bounded UTF-8 `.js` file with a safe filename and does not overwrite existing plugins (including case-insensitive collisions). Remove an old plugin explicitly before importing its replacement. The legacy `init.js` editor is not a plugin installation path and does not grant filesystem copy or direct webview write authority.
