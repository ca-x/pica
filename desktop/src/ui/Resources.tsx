import { computed, List, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { ChevronDown, ChevronRight, Plus, Minus } from "nsh-icon-lucide";
import { Mark } from "pica/native";
import { Action, Empty, Pane, Picker, SearchBox, type Option, type Screen } from "./Common";
import { IconAction } from "./Sidebar";
type Resource = { name: string; id: string; assigned: boolean; error?: string; body?: string };
export type Library = { agent: string; title: string; agents: Option[]; rows: Resource[] };
const key = (row: Resource) => JSON.stringify([row.name, row.id]);
export function Resources(p: Screen<Library> & { prompt: boolean }) {
  const query = signal("");
  const expanded = signal("");
  const rows = computed(() =>
    p.data.rows.filter((r) => `${r.name} ${r.id}`.toLowerCase().includes(query().trim().toLowerCase())),
  );
  return (
    <Pane>
      <View class="flex-row items-center flex-wrap gap-3">
        <SearchBox label={t("resource.filter")} value={query()} change={(s) => query.set(s)} />
        <Mark name={p.data.agent} agent />
        <View class="w-48">
          <Picker
            fixed
            label={t("skills.target")}
            options={p.data.agents}
            value={p.data.agent}
            change={(id) => p.ui.send({ type: "agent", id })}
          />
        </View>
      </View>
      <Text class="max-w-[34rem] text-pretty text-sm text-muted-foreground">{t("resource.trust")}</Text>
      <If when={!rows().length}>
        <Empty label={t("resource.none")} />
      </If>
      <List class="flex-1" each={rows()} keyExtractor={key} estimatedItemSize={84}>
        {(r) => (
          <View class="py-4 border-t border-border gap-3">
            <View class="flex-row flex-wrap items-center gap-2">
              <If when={p.prompt}>
                <IconAction
                  icon={expanded() === key(r()) ? ChevronDown : ChevronRight}
                  label={expanded() === key(r()) ? t("resource.collapsePrompt") : t("resource.expandPrompt")}
                  onPress={() => expanded.update((s) => (s === key(r()) ? "" : key(r())))}
                />
              </If>
              <View class="flex-1 min-w-36 gap-1">
                <Text class="font-semibold">{r().id}</Text>
                <Text class="text-sm text-muted-foreground">{r().name}</Text>
              </View>
              <If when={r().assigned}>
                <Text class="text-sm">{p.prompt ? t("resource.appended") : t("resource.assigned")}</Text>
              </If>
              <If when={!r().error && !(p.prompt && r().assigned)}>
                <Action
                  icon={r().assigned ? Minus : Plus}
                  label={r().assigned ? t("resource.detach") : t("resource.assign", { agent: p.data.title })}
                  run={() => p.ui.send({ type: "preview", name: r().name, id: r().id, detach: r().assigned })}
                />
              </If>
            </View>
            <If when={r().error}>
              <Text class="max-w-[34rem] text-pretty text-sm text-muted-foreground">{r().error}</Text>
            </If>
            <If when={p.prompt && expanded() === key(r())}>
              <View class="bg-muted rounded-(--radius) p-4">
                <Text class="max-w-[34rem] text-pretty">{r().body}</Text>
              </View>
            </If>
          </View>
        )}
      </List>
    </Pane>
  );
}
