import type { StartupFilters, StartupInventory } from "./startupContract.ts";
import { startupRows } from "./startupContract.ts";

export type StartupSection = "all" | "application" | "service";
export type StartupView = {
  result: StartupInventory | null;
  query: string;
  section: StartupSection;
  filters: StartupFilters;
  page: number;
  scrollTop: number;
  includeDiagnostics: boolean;
};

export function createStartupViewCache() {
  let snapshot: StartupView | null = null;
  return {
    read(): StartupView | null {
      return snapshot ? structuredClone(snapshot) : null;
    },
    save(view: StartupView): void {
      snapshot = structuredClone(view);
    },
  };
}

export const startupViewCache = createStartupViewCache();

// A retained observation is useful for browsing but not as mutation authority.
export function startupRowsForView(
  inventory: StartupInventory | null,
  section: StartupSection,
  query: string,
  filters: StartupFilters,
  stale: boolean,
) {
  const rows = startupRows(inventory, section, query, filters);
  return stale ? rows.map(row => ({ ...row, canToggle: false, canReview: false, runtimeActions: [] })) : rows;
}
