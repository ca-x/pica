import { computed, signal } from "nsh";
import type { Session, Option } from "../ui/Common";
export type Status = "Local" | "Available" | "Assigned" | "UpdateAvailable";
export type Skill = {
  name: string;
  id: string;
  detail: string;
  status?: Status;
  library?: boolean;
  assignments?: Record<string, Status>;
};
export type SkillsData = {
  agent: string;
  targets: Option[];
  agents: Option[];
  origins: (Option & { ids: string[] })[];
  results: Skill[] | null;
  searching: boolean;
  rows: Skill[];
};
export const key = (r: Skill) => JSON.stringify([r.name, r.id]);
export const enabled = (s?: Status) => s === "Assigned" || s === "UpdateAvailable";
export const updateTargets = (row: Skill) =>
  Object.keys(row.assignments ?? {}).filter((id) => row.assignments?.[id] === "UpdateAvailable");
export const toggle = (values: string[], value: string) =>
  values.includes(value) ? values.filter((v) => v !== value) : [...values, value];
export function skillState(ui: Session, data: () => SkillsData, individual: boolean) {
  const query = signal(""),
    filter = signal(""),
    tab = signal("installed"),
    grouped = signal(true);
  const selecting = signal(false),
    marked = signal<string[]>([]),
    targets = signal<string[]>([]),
    folded = signal<string[]>([]);
  const send = (op: string, args: Record<string, unknown>) => ui.send({ type: "skill", op, ...args });
  const available = computed(() => data().rows.filter((r) => r.status === "Available"));
  const installed = computed(() => {
    const seen = new Set<string>();
    return data().rows.filter((r) => {
      if (r.status === "Available" || seen.has(r.id)) return false;
      seen.add(r.id);
      return true;
    });
  });
  const items = computed(() => {
    const text = query().trim().toLowerCase();
    const rows = individual ? (tab() === "installed" ? installed() : available()) : data().rows;
    const hits = rows.filter(
      (r) =>
        (!filter() || enabled(r.assignments?.[filter()])) &&
        `${r.id} ${r.detail} ${r.name}`.toLowerCase().includes(text),
    );
    if (individual || !grouped()) hits.sort((a, b) => a.id.localeCompare(b.id));
    return hits;
  });
  const groups = computed(() => {
    const entries: (Skill | { source: string; count: number })[] = [];
    if (individual || !grouped()) return items();
    const buckets = new Map<string, Skill[]>();
    for (const row of items()) {
      if (!buckets.has(row.name)) buckets.set(row.name, []);
      buckets.get(row.name)!.push(row);
    }
    for (const [source, rows] of buckets) {
      entries.push({ source, count: rows.length });
      if (!folded().includes(source) || query().trim()) entries.push(...rows);
    }
    return entries;
  });
  // Hidden selections survive filtering, but only visible matches enter a command.
  const selected = computed(() => {
    const keys = new Set(marked());
    return items().filter((r) => keys.has(key(r)));
  });
  function all() {
    const keys = new Set(marked());
    const clear = selected().length === items().length;
    for (const r of items()) {
      if (clear) keys.delete(key(r));
      else keys.add(key(r));
    }
    marked.set([...keys]);
  }
  function select(active: boolean) {
    selecting.set(active);
    marked.set([]);
    targets.set([]);
  }
  function batch(rows: Skill[], agents: string[], remove = false) {
    send("batch", { skills: rows.map((r) => [r.name, r.id]), targets: agents, remove });
  }
  function manage(r: Skill, agent: string, action: string) {
    send("manage", { name: r.name, id: r.id, agent, action });
  }
  const local = computed(() => selected().filter((r) => r.status === "Local"));
  const managed = computed(() => selected().filter((r) => enabled(r.status)));
  return {
    available,
    installed,
    query,
    tab,
    filter,
    grouped,
    items,
    groups,
    folded,
    selecting,
    select,
    marked,
    targets,
    selected,
    all,
    send,
    batch,
    manage,
    local,
    managed,
  };
}
export type SkillState = ReturnType<typeof skillState>;
