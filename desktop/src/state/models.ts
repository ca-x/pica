import { signal } from "nsh";
import type { Option, Session } from "../ui/Common";
export type Target = [string, string];
export type ProfileData = {
  manual: boolean;
  operation: string;
  hint: string;
  sources: { name: string; ids: string[]; urls: { label: string; url: string }[] }[];
};
export type Agent = {
  id: string;
  name: string;
  current: string;
  active: [string | null, string] | null;
  effort: { value: string; choices: Option[] } | null;
  files: string[];
  settings: boolean;
  codexStale: boolean;
  installed: number | null;
  advanced: boolean;
  minimal: boolean;
  profile: ProfileData;
  choices: Option[];
};
export type Model = {
  name: string;
  id: string;
  label: string;
  icon: string;
  vendor: string;
  star: boolean;
  test: { status: "running" } | { status: "complete"; passed: boolean; text: string } | null;
  ids: string[] | null;
};
export type Folder = { path: Target; count: number; folded: boolean };
type Filters = { query: string; vendor: string; provider: string; stars: boolean };
export type Models = Filters & {
  favicons: Record<string, string>;
  rows: (Model | Folder)[];
  total: number;
  hits: number;
  sources: string[];
  vendors: string[];
  grouped: boolean;
  agent?: Agent;
};
export const clearFilters: Filters = { query: "", vendor: "", provider: "", stars: false };
export function catalogState(ui: Session, data: () => Models) {
  const send = (op: string, args: Record<string, unknown> = {}) => ui.send({ type: "catalog", op, ...args });
  const profile = signal<Target>();
  const selected = signal<Record<string, string>>({});
  const pick = (name: string, id: string) => selected.update((old) => ({ ...old, [name]: id }));
  function model(row: Model) {
    const active = data().agent?.active;
    // A matching model ID alone cannot identify a provider or disable switching.
    const current = active?.[0] === row.name ? active[1] : undefined;
    const chosen = selected()[row.name] ?? current;
    const id = chosen && row.ids?.includes(chosen) ? chosen : row.id;
    return { id, active: id === current };
  }
  function filter(patch: Partial<Filters>) {
    const { query, vendor, provider, stars } = data();
    send("filter", { query, vendor, provider, stars, ...patch });
  }
  function switchAgent(id: string) {
    if (!id) return;
    selected.set({});
    profile.set(undefined);
    ui.send({ type: "agent", id });
  }
  function edit(name: string, id: string) {
    const agent = data().agent;
    if (agent?.settings && !agent.profile.manual) send("edit", { name, id });
    else profile.set([name, id]);
  }
  return { send, profile, pick, model, filter, switchAgent, edit };
}
export type CatalogState = ReturnType<typeof catalogState>;
