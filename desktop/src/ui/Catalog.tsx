import { computed, List, Scroll, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Activity,
  ArrowLeft,
  Check,
  ChevronDown,
  ChevronRight,
  Database,
  SquarePen,
  Folder,
  Plus,
  Puzzle,
  Settings,
  Sliders,
  Star,
  X,
} from "nsh-icon-kubai";
import { Icon } from "nsh-icon";
import { Button, Popover, ToggleGroup, ToggleGroupItem, Tooltip } from "nsh-ui";
import { Mark } from "pica/native";
import { Action, Empty, options, Pane, Picker, SearchBox, Toggle, type Screen, type Session } from "./Common";
import { IconAction } from "./Sidebar";
import { Profile } from "./Editor";
import {
  catalogState,
  clearFilters,
  type Agent,
  type CatalogState,
  type Folder as PathRow,
  type Model,
  type Models,
} from "../state/models";
export type { Models };
function AgentBar(p: { ui: Session; agent: Agent; state: CatalogState }) {
  const tabs = () =>
    p.agent.choices.filter((o) => p.agent.choices.length <= 5 ||
      ["codex", "claude", "gemini", "opencode", p.agent.id].includes(o.value));
  const open = (index: number, form = false) => p.state.send("open", { index, form });
  return (
    <View class="gap-3">
      <If when={p.agent.choices.length > 1}>
        <View class="flex-row flex-wrap gap-2 items-center">
          <ToggleGroup
            variant="outline"
            role="radiogroup"
            value={[p.agent.id]}
            onChange={({ value }) => p.state.switchAgent(value[0])}
          >
            <Each of={tabs()} key={(o) => o.value}>
              {(o) => (
                <ToggleGroupItem value={o().value} accessibilityLabel={o().label}>
                  <Mark name={o().value} agent />
                  <If when={!p.ui.narrow}>
                    <Text>{o().label}</Text>
                  </If>
                </ToggleGroupItem>
              )}
            </Each>
          </ToggleGroup>
          <If when={p.agent.choices.length > tabs().length}>
            <View class="w-38">
              <Picker
                fixed
                label={t("form.more")}
                value=""
                options={p.agent.choices}
                change={p.state.switchAgent}
              />
            </View>
          </If>
        </View>
      </If>
      <View class="bg-muted/60 rounded-(--radius) gap-2 p-3">
        <View class="flex-row items-center gap-2 flex-wrap">
          <View class="flex-1 min-w-32 gap-1">
            <Text class="font-semibold">{p.agent.name}</Text>
            <Text class="text-sm truncate text-muted-foreground">
              {p.agent.active ? t("form.current", { name: p.agent.current }) : p.agent.current}
            </Text>
          </View>
          <If when={p.agent.minimal}>
            <Action icon={Database} label={t("scope.manage")} run={() => p.ui.navigate("sources")} />
          </If>
          <If when={p.agent.installed !== null}>
            <Action
              icon={Puzzle}
              label={t("skills.installed", { count: p.agent.installed! })}
              run={() => p.ui.navigate("agent-skills")}
            />
          </If>
          <If when={p.agent.settings}>
            <Action icon={Sliders} label={t("form.settings")} run={() => open(0, true)} />
          </If>
          <If when={p.agent.files.length}>
            <IconAction icon={SquarePen} label={t("form.editConfig")} onPress={() => open(0)} />
          </If>
          <If when={p.agent.advanced}>
            <Popover
              trigger={
                <Button variant="ghost" iconOnly accessibilityLabel={t("form.advanced")}>
                  <Icon icon={Settings} />
                </Button>
              }
            >
              <View class="gap-2 p-2">
                <If when={p.agent.active?.[0] && !p.agent.profile.manual}>
                  <Button variant="ghost" onPress={() => p.state.edit(p.agent.active![0]!, p.agent.active![1])}>
                    {t("profile.current")}
                  </Button>
                </If>
                <Each of={p.agent.files}>
                  {(name, index) => (
                    <Button variant="ghost" onPress={() => open(index())}>
                      {t("editor.open", { name: name() })}
                    </Button>
                  )}
                </Each>
                <Button variant="ghost" onPress={() => p.ui.navigate("providers")}>
                  {t("profile.addSource")}
                </Button>
              </View>
            </Popover>
          </If>
        </View>
        <If when={p.agent.codexStale}>
          <View class="flex-row flex-wrap items-center gap-2">
            <Text class="flex-1 min-w-40 text-sm">{t("codex.stale")}</Text>
            <Button variant="outline" disabled={p.ui.busy} onPress={() => p.state.send("restartCodex")}>
              {t("codex.restart")}
            </Button>
          </View>
        </If>
      </View>
    </View>
  );
}
function ModelRow(p: { row: Model; favicon: string; agent?: Agent; ui: Session; state: CatalogState }) {
  const selected = () => p.state.model(p.row);
  const command = (op: string) =>
    p.state.send(op, { name: p.row.name, id: selected().id, star: !p.row.star });
  const edit = () => p.state.edit(p.row.name, selected().id);
  const testing = () => p.row.test?.status === "running";
  return (
    <View class="py-3 px-2 gap-2 border-b border-border">
      <View class="flex-row items-center gap-3 flex-wrap">
        <View class="w-9 h-9 items-center justify-center bg-muted/60 rounded-(--radius)">
          <Mark name={p.row.icon} favicon={p.favicon} />
        </View>
        <View class="flex-1 gap-1 min-w-42">
          <If
            when={p.row.ids}
            else={
              <>
                <If
                  when={p.agent && !p.agent.advanced && !p.agent.profile.manual}
                  else={
                    <Button
                      variant="ghost"
                      class="min-w-0 px-0 min-h-6 justify-start"
                      labelClass="flex-1 min-w-0 text-wrap text-base font-semibold"
                      accessibilityLabel={p.row.id}
                      onPress={() => (p.agent ? edit() : command("configure"))}
                    >
                      {p.row.id}
                    </Button>
                  }
                >
                  <Text class="text-base font-semibold text-wrap">{p.row.id}</Text>
                </If>
                <Text class="text-sm text-muted-foreground truncate">
                  {[p.row.name, p.row.vendor, p.row.label]
                    .filter((s, i, all) => s && s !== p.row.id && all.indexOf(s) === i)
                    .join("  ·  ")}
                </Text>
              </>
            }
          >
            <View class="flex-row gap-2 items-center">
              <Text class="flex-1 min-w-0 font-semibold truncate">{p.row.name}</Text>
              <Text class="shrink-0 text-muted-foreground text-sm tabular-nums">
                {t("profile.count", { count: p.row.ids!.length })}
              </Text>
            </View>
            <Picker
              fixed
              label={t("models.sourceModel")}
              options={options(p.row.ids!)}
              value={selected().id}
              change={(id) => p.state.pick(p.row.name, id)}
            />
          </If>
        </View>
        <View class="flex-row items-center gap-1">
          <If when={!p.row.ids}>
            <IconAction
              icon={Star}
              selected={p.row.star}
              label={p.row.star ? t("models.unstar") : t("models.star")}
              onPress={() => command("favorite")}
            />
          </If>
          <If
            when={p.agent}
            else={
              <>
                <Button
                  variant="ghost"
                  iconOnly
                  class="hover:text-primary"
                  loading={testing()}
                  accessibilityLabel={testing() ? t("models.testing") : t("models.test")}
                  tooltip={<Tooltip>{testing() ? t("models.testing") : t("models.test")}</Tooltip>}
                  onPress={() => command("test")}
                >
                  <If when={!testing()}>
                    <Icon icon={Activity} size={18} />
                  </If>
                </Button>
                <Action icon={Settings} label={t("models.configure")} run={() => command("configure")} />
              </>
            }
          >
            {(agent) => (
              <>
                <If when={agent().advanced && !agent().profile.manual}>
                  <Button variant="ghost" onPress={edit}>
                    {t("profile.edit")}
                  </Button>
                  <IconAction label={t("models.preview")} icon={SquarePen} onPress={() => command("preview")} />
                </If>
                <If
                  when={selected().active && !agent().profile.manual}
                  else={
                    <Button onPress={() => (agent().profile.manual ? edit() : command("apply"))}>
                      {agent().profile.operation}
                    </Button>
                  }
                >
                  <Icon icon={Check} />
                  <Text class="font-medium text-sm">{t("form.active")}</Text>
                </If>
              </>
            )}
          </If>
        </View>
      </View>
      <If when={p.row.test?.status === "complete" ? p.row.test : undefined}>
        {(result) => (
          <Text
            class={result().passed ? "max-w-[34rem] text-pretty text-sm" : "max-w-[34rem] text-pretty text-sm text-destructive"}
            accessibilityLiveRegion="polite"
          >
            {result().text}
          </Text>
        )}
      </If>
    </View>
  );
}
export function Catalog(p: Screen<Models>) {
  const state = catalogState(p.ui, () => p.data);
  const paths = computed(() => p.data.rows.filter((r): r is PathRow => "path" in r));
  const expand = () => paths().some((r) => r.folded);
  const profile = () => p.data.agent?.profile;
  return (
    <Pane>
      <If
        when={!state.profile()}
        else={
          <Scroll class="flex-1">
            <View class="gap-4 items-start">
              <Action icon={ArrowLeft} label={t("profile.back")} run={() => state.profile.set(undefined)} />
              <View class="w-full">
                <Profile data={profile()!} target={state.profile()!} change={(v) => state.profile.set(v)} />
              </View>
              <If when={!profile()?.manual}>
                <Action
                  primary
                  icon={Check}
                  label={profile()!.operation}
                  run={() => {
                    const [name, id] = state.profile()!;
                    state.send("apply", { name, id });
                    state.profile.set(undefined);
                  }}
                />
              </If>
            </View>
          </Scroll>
        }
      >
        <If when={p.data.agent}>{(agent) => <AgentBar agent={agent()} state={state} ui={p.ui} />}</If>
        <If when={!p.data.agent?.minimal}>
          <View class="flex-row gap-2 items-center flex-wrap">
            <SearchBox
              label={t("models.search")}
              value={p.data.query}
              change={(query) => state.filter({ query })}
            />
            <View class="w-32">
              <Picker
                label={t("models.source")}
                value={p.data.provider}
                options={options(p.data.sources)}
                change={(provider) => state.filter({ provider, vendor: "" })}
              />
            </View>
            <View class="w-30">
              <Picker
                label={t("models.vendor")}
                value={p.data.vendor}
                options={options(p.data.vendors)}
                change={(vendor) => state.filter({ vendor })}
              />
            </View>
            <If when={p.data.agent?.effort}>
              {(effort) => (
                <View class="w-30">
                  <Picker
                    label={t("option.effort")}
                    value={effort().value}
                    options={effort().choices}
                    change={(value) => state.send("effort", { value })}
                  />
                </View>
              )}
            </If>
          </View>
          <View class="flex-row items-center flex-wrap gap-3 min-h-9">
            <Text class="flex-1 min-w-32 text-sm text-muted-foreground tabular-nums">
              {t("models.count", { hits: p.data.hits, total: p.data.total })}
            </Text>
            <If when={p.data.agent}>
              <Toggle label={t("profile.group")} value={p.data.grouped} change={() => state.send("group")} />
            </If>
            <Toggle
              label={t("models.onlyStars")}
              value={p.data.stars}
              change={(stars) => state.filter({ stars })}
            />
            <If when={paths().length}>
              <IconAction
                icon={expand() ? ChevronDown : Folder}
                label={expand() ? t("models.expandPaths") : t("models.foldPaths")}
                onPress={() => state.send("fold", { paths: paths().map((r) => r.path), close: !expand() })}
              />
            </If>
            <If when={p.data.query || p.data.provider || p.data.vendor || p.data.stars}>
              <IconAction icon={X} label={t("models.clear")} onPress={() => state.filter(clearFilters)} />
            </If>
          </View>
        </If>
        <If when={!p.data.rows.length}>
          <Empty label={p.data.agent?.minimal ? t("scope.noModels") : p.data.agent ? t("profile.empty") : t("models.empty")} />
          <View class="items-center">
            <Action
              primary
              icon={Plus}
              label={t("profile.addSource")}
              run={() => p.ui.navigate("providers")}
            />
          </View>
        </If>
        <List
          class="flex-1 border-t border-border"
          each={p.data.rows}
          estimatedItemSize={74}
          keyExtractor={(r) => JSON.stringify("path" in r ? ["path", ...r.path] : [r.name, r.id])}
        >
          {(row) => (
            <If
              when={"path" in row() ? (row() as PathRow) : undefined}
              else={
                <ModelRow
                  favicon={p.data.favicons[(row() as Model).name] ?? ""}
                  row={row() as Model}
                  state={state}
                  ui={p.ui}
                  agent={p.data.agent}
                />
              }
            >
              {(r) => (
                <View class="bg-muted/60 flex-row py-1">
                  <Button
                    variant="ghost"
                    onPress={() => state.send("fold", { paths: [r().path], close: !r().folded })}
                  >
                    <Icon icon={r().folded ? ChevronRight : ChevronDown} />
                    <Text>{`${r().path[1]}   ${r().count}`}</Text>
                  </Button>
                </View>
              )}
            </If>
          )}
        </List>
      </If>
    </Pane>
  );
}
