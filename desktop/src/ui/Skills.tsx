import { List, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  ArrowLeft,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  Lock,
  Plus,
  RotateCw,
  Search,
  Trash,
  Users,
  X,
} from "nsh-icon-kubai";
import { Icon } from "nsh-icon";
import { Button, Checkbox, Popover, Tooltip } from "nsh-ui";
import { Mark } from "pica/native";
import {
  Action,
  Choices,
  Empty,
  options,
  Pane,
  Picker,
  SearchBox,
  Toggle,
  type Option,
  type Screen,
} from "./Common";
import { IconAction } from "./Sidebar";
import {
  skillState,
  enabled,
  key,
  toggle,
  updateTargets,
  type Skill,
  type SkillsData,
  type SkillState,
} from "../state/skills";
export type { SkillsData };
type Page = Screen<SkillsData> & { individual: boolean };
type Context = { page: Page; state: SkillState };
type Row = Context & { row: Skill };
function AgentMark(p: { id: string; badge?: string }) {
  return (
    <View class="relative w-6 h-6 items-center justify-center">
      <Mark name={p.id} agent size={16} />
      <If when={p.badge}>
        {(badge) => (
          <View
            class={
              badge() === Check
                ? "absolute bottom-0 right-0 rounded-full bg-primary text-primary-foreground"
                : "absolute bottom-0 right-0 rounded-full bg-background text-foreground"
            }
          >
            <Icon icon={badge()} size={11} />
          </View>
        )}
      </If>
    </View>
  );
}
function LocalControls(p: Row & { agent: string; label: string }) {
  const manage = (action: string) => p.state.manage(p.row, p.agent, action);
  return (
    <Popover
      trigger={
        <Button
          variant={p.page.individual ? "outline" : "ghost"}
          size={p.page.individual ? "md" : "xs"}
          iconOnly={!p.page.individual}
          class={p.page.individual ? "" : "w-6 h-6"}
          accessibilityLabel={p.label}
          tooltip={<Tooltip>{p.label}</Tooltip>}
        >
          <AgentMark id={p.agent} badge={Lock} />
          <If when={p.page.individual}>
            <Text>{t("skills.local")}</Text>
          </If>
        </Button>
      }
    >
      <View class="gap-2 p-2">
        <Text class="text-sm text-muted-foreground">{p.label}</Text>
        <If when={p.row.name}>
          <Button variant="ghost" onPress={() => manage("adopt")}>
            {t("resource.adopt")}
          </Button>
          <Button variant="ghost" onPress={() => manage("replace")}>
            {t("resource.replace")}
          </Button>
        </If>
        <Button variant="destructive" onPress={() => manage(p.row.name ? "delete" : "archive")}>
          {t("resource.deleteLocal")}
        </Button>
      </View>
    </Popover>
  );
}
function Assignment(p: Row & { agent: Option }) {
  const id = () => p.agent.value;
  const status = () => p.row.assignments?.[id()];
  const active = () => enabled(status());
  const label = () =>
    `${p.agent.label} · ${status() === "Local" ? t("resource.protected") : active() ? `${t("resource.assigned")} · ${t("skills.disable")}` : t("skills.enable")}`;
  return (
    <If
      when={status() === "Local"}
      else={
        <Button
          variant={active() ? "secondary" : "ghost"}
          selected={active()}
          iconOnly
          size="xs"
          class={active() ? "w-6 h-6" : "w-6 h-6 opacity-35 hover:opacity-100 focus-visible:opacity-100"}
          accessibilityLabel={label()}
          tooltip={<Tooltip>{label()}</Tooltip>}
          onPress={() => p.state.batch([p.row], [id()], active())}
        >
          <AgentMark id={id()} badge={active() ? Check : undefined} />
        </Button>
      }
    >
      <LocalControls page={p.page} state={p.state} row={p.row} agent={id()} label={label()} />
    </If>
  );
}
function IndividualActions(p: Row) {
  const agent = () => p.page.data.agent;
  return (
    <View class="flex-row gap-2 items-center flex-wrap">
      <If when={p.row.status === "Available"}>
        <Action icon={Download} label={t("skills.install")} run={() => p.state.batch([p.row], [agent()])} />
      </If>
      <If when={p.row.status === "Local"}>
        <LocalControls page={p.page} row={p.row} state={p.state} agent={agent()} label={t("skills.local")} />
      </If>
      <If when={p.row.status === "UpdateAvailable"}>
        <Action
          icon={RotateCw}
          label={t("resource.update")}
          run={() => p.state.manage(p.row, agent(), "update")}
        />
      </If>
      <If when={enabled(p.row.status)}>
        <Action
          icon={Trash}
          label={t("resource.removeSkill")}
          run={() => p.state.manage(p.row, agent(), "remove")}
        />
      </If>
    </View>
  );
}
function SkillRow(p: Row) {
  const s = p.state;
  const agents = () => p.page.data.agents;
  const count = () => agents().filter((a) => enabled(p.row.assignments?.[a.value])).length;
  const pending = () => updateTargets(p.row);
  const expanded = signal(false);
  const summary = () => [s.grouped() ? "" : p.row.name, p.row.detail].filter(Boolean).join(" · ");
  const modify = (op: string) => s.send(op, { name: p.row.name, id: p.row.id });
  return (
    <View class="gap-0.5 py-1.5 px-1 border-b border-border">
      <View class="flex-row items-center gap-2 flex-wrap">
        <If when={s.selecting()}>
          <Checkbox
            accessibilityLabel={p.row.id}
            checked={s.marked().includes(key(p.row))}
            onChange={() => s.marked.update((values) => toggle(values, key(p.row)))}
          />
        </If>
        <If
          when={p.page.individual}
          else={
            <Button
              variant="ghost"
              size="xs"
              class="flex-1 min-w-38 px-0"
              expandable
              expanded={expanded()}
              accessibilityLabel={`${expanded() ? t("skills.collapse") : t("skills.expand")} · ${p.row.id}`}
              onPress={() => expanded.set(!expanded())}
            >
              <View class="flex-1 flex-row items-center gap-2">
                <Icon
                  icon={expanded() ? ChevronDown : ChevronRight}
                  size={14}
                  class="text-muted-foreground"
                />
                <Text class="text-sm font-semibold truncate max-w-[60%]">{p.row.id}</Text>
                <Text class="flex-1 min-w-0 truncate text-sm text-muted-foreground">
                  {expanded() ? p.row.name : summary()}
                </Text>
              </View>
            </Button>
          }
        >
          <View class="flex-1 min-w-38 gap-1">
            <Text class="font-semibold">{p.row.id}</Text>
            <Text class="text-sm text-muted-foreground">{p.row.name || t("skills.local")}</Text>
          </View>
        </If>
        <If when={p.page.individual && !s.selecting()}>
          <IndividualActions state={s} page={p.page} row={p.row} />
        </If>
        <If when={!p.page.individual}>
          <Text class="shrink-0 text-sm text-muted-foreground tabular-nums">
            {t("skills.enabledCount", { enabled: count(), total: agents().length })}
          </Text>
          <If when={!s.selecting() && pending().length > 0}>
            <Button
              variant="ghost"
              size="xs"
              class="text-primary px-1 gap-1"
              disabled={p.page.ui.busy}
              onPress={() => s.send("update", { name: p.row.name, id: p.row.id, targets: pending() })}
            >
              <Icon icon={RotateCw} size={14} />
              <Text class="text-sm">{t("resource.update")}</Text>
            </Button>
          </If>
          <If when={p.row.library && !s.selecting()}>
            <IconAction icon={Download} label={t("skills.refresh")} onPress={() => modify("install")} />
            <IconAction icon={Trash} label={t("skills.forget")} onPress={() => modify("forget")} />
          </If>
        </If>
      </View>
      <If when={p.row.detail && (p.page.individual || expanded())}>
        <Text class="max-w-[34rem] text-pretty text-sm">{p.row.detail}</Text>
      </If>
      <If when={!p.page.individual}>
        <View class="flex-row flex-wrap gap-1 items-center">
          <Each of={agents()} key={(o) => o.value}>
            {(agent) => <Assignment page={p.page} state={s} row={p.row} agent={agent()} />}
          </Each>
        </View>
      </If>
    </View>
  );
}
function Selection(p: Context) {
  const s = p.state;
  const single = () => [p.page.data.agent];
  return (
    <View class="flex-row flex-wrap items-center gap-2 bg-muted/60 p-2 rounded-(--radius)">
      <Button variant="outline" labelClass="tabular-nums" onPress={s.all}>
        {p.page.individual ? t("skills.all") : `${t("skills.all")} ${s.items().length}`}
      </Button>
      <Text class="shrink-0 text-sm tabular-nums">{t("skills.count", { count: s.selected().length })}</Text>
      <If
        when={p.page.individual}
        else={
          <>
            <Popover
              trigger={
                <Button variant="outline">
                  <Icon icon={Users} />
                  <Text>{t("skills.targets")}</Text>
                </Button>
              }
            >
              <View class="gap-3 p-2 w-58">
                <Scroll class="h-60">
                  <View class="gap-3">
                    <Each of={p.page.data.targets} key={(a) => a.value}>
                      {(a) => (
                        <Checkbox
                          checked={s.targets().includes(a().value)}
                          onChange={() => s.targets.update((values) => toggle(values, a().value))}
                        >
                          {a().label}
                        </Checkbox>
                      )}
                    </Each>
                  </View>
                </Scroll>
                <View class="flex-row gap-2">
                  <Button
                    disabled={!s.targets().length || !s.selected().length}
                    onPress={() => s.batch(s.selected(), s.targets())}
                  >
                    {t("skills.enable")}
                  </Button>
                  <Button
                    variant="outline"
                    disabled={!s.targets().length || !s.selected().length}
                    onPress={() => s.batch(s.selected(), s.targets(), true)}
                  >
                    {t("skills.disable")}
                  </Button>
                </View>
              </View>
            </Popover>
            <Each of={[false, true]}>
              {(remove) => (
                <Button
                  variant="ghost"
                  disabled={!s.selected().length || !p.page.data.agents.length}
                  onPress={() =>
                    s.batch(
                      s.selected(),
                      p.page.data.agents.map((a) => a.value),
                      remove(),
                    )
                  }
                >
                  {remove() ? t("skills.off") : t("skills.on")}
                </Button>
              )}
            </Each>
          </>
        }
      >
        <If when={s.tab() === "available"}>
          <Action
            primary
            label={t("skills.install")}
            icon={Download}
            disabled={!s.selected().length}
            run={() => s.batch(s.selected(), single())}
          />
        </If>
        <If when={s.managed().length}>
          <Action label={t("skills.remove")} icon={Trash} run={() => s.batch(s.managed(), single(), true)} />
        </If>
        <If when={s.local().length}>
          <Action
            danger
            label={t("resource.deleteLocal")}
            icon={Trash}
            run={() => s.send("archive", { ids: s.local().map((r) => r.id) })}
          />
        </If>
      </If>
    </View>
  );
}
function AgentTools(p: Context) {
  const open = signal(false),
    from = signal(""),
    skill = signal("");
  const s = p.state;
  return (
    <View class="gap-3">
      <View class="flex-row gap-2 flex-wrap">
        <Action icon={ArrowLeft} label={t("skills.back")} run={() => p.page.ui.navigate("agents")} />
        <If when={p.page.data.origins.length}>
          <Action icon={Copy} label={t("skills.copyOther")} run={() => open.update((v) => !v)} />
        </If>
      </View>
      <If when={open()}>
        <View class="flex-row flex-wrap gap-3 items-center">
          <View class="w-42">
            <Picker
              label={t("resource.from")}
              options={p.page.data.origins}
              value={from()}
              change={(v) => {
                from.set(v);
                skill.set("");
              }}
            />
          </View>
          <View class="w-46">
            <Picker
              label={t("resource.skill")}
              options={options(p.page.data.origins.find((a) => a.value === from())?.ids ?? [])}
              value={skill()}
              change={(v) => skill.set(v)}
            />
          </View>
          <Action
            icon={Copy}
            label={t("resource.copy")}
            disabled={!skill()}
            run={() => s.send("copy", { from: from(), id: skill() })}
          />
        </View>
      </If>
      <View class="flex-row">
        <Choices
          label={t("skills.tabs")}
          options={[
            ["installed", t("skills.installed", { count: s.installed().length })],
            ["available", t("skills.available", { count: s.available().length })],
          ]}
          value={s.tab()}
          change={(v) => {
            s.tab.set(v);
            s.select(false);
          }}
        />
      </View>
    </View>
  );
}
function Discovery(p: Context) {
  const query = signal("");
  const show = signal(true);
  const search = () => {
    if (query().trim() && !p.page.data.searching) {
      show.set(true);
      p.state.send("search", { query: query().trim() });
    }
  };
  const exists = (r: Skill) => p.page.data.rows.some((o) => o.name === r.name && o.id === r.id);
  return (
    <View class="gap-2">
      <View class="flex-row items-center gap-2 flex-wrap">
        <SearchBox
          label={t("skills.input")}
          value={query()}
          change={(v) => query.set(v)}
          submit={search}
          shortcut={false}
        />
        <Action
          primary
          icon={Search}
          label={p.page.data.searching ? t("app.loading") : t("skills.find")}
          disabled={p.page.data.searching || !query().trim()}
          run={search}
        />
      </View>
      <If when={show() ? p.page.data.results : null}>
        {(results) => (
          <View class="gap-2 bg-muted/60 p-3 rounded-(--radius)">
            <View class="items-end">
              <IconAction icon={X} label={t("skills.close")} onPress={() => show.set(false)} />
            </View>
            <If
              when={!results().length}
              else={
                <Scroll class="h-42">
                  <Each of={results()} key={key}>
                    {(r) => (
                      <View class="flex-row items-center gap-3 py-2">
                        <View class="flex-1 min-w-0">
                          <Text class="font-semibold">{r().id}</Text>
                          <Text class="max-w-[34rem] text-sm text-muted-foreground">{`${r().name} · ${r().detail}`}</Text>
                        </View>
                        <Action
                          icon={exists(r()) ? RotateCw : Plus}
                          label={exists(r()) ? t("skills.refresh") : t("skills.add")}
                          run={() => p.state.send("install", { name: r().name, id: r().id })}
                        />
                      </View>
                    )}
                  </Each>
                </Scroll>
              }
            >
              <Text>{t("skills.none")}</Text>
            </If>
          </View>
        )}
      </If>
    </View>
  );
}
export function Skills(p: Page) {
  const s = skillState(p.ui, () => p.data, p.individual);
  return (
    <Pane>
      <If when={p.individual} else={<Discovery state={s} page={p} />}>
        <AgentTools state={s} page={p} />
      </If>
      <View class="flex-row items-center flex-wrap gap-2">
        <SearchBox
          label={p.individual ? t("skills.searchAgent") : t("resource.filter")}
          value={s.query()}
          change={(v) => s.query.set(v)}
        />
        <If when={!p.individual}>
          <View class="w-36">
            <Picker
              label={t("skills.allAgents")}
              options={p.data.agents}
              value={s.filter()}
              change={(v) => s.filter.set(v)}
            />
          </View>
          <Toggle label={t("skills.sort")} value={s.grouped()} change={(v) => s.grouped.set(v)} />
        </If>
        <Button variant="outline" onPress={() => s.select(!s.selecting())}>
          {s.selecting() ? t("skills.done") : t("skills.select")}
        </Button>
      </View>
      <If when={s.selecting()}>
        <Selection state={s} page={p} />
      </If>
      <If when={!s.items().length}>
        <Empty
          label={
            s.query() || !p.individual
              ? t("skills.noMatch")
              : s.tab() === "available"
                ? t("skills.noAvailable")
                : t("skills.noInstalled")
          }
        />
      </If>
      <List
        class="flex-1"
        each={s.groups()}
        estimatedItemSize={p.individual ? 96 : 65}
        keyExtractor={(r) => ("source" in r ? `group:${r.source}` : key(r))}
      >
        {(row) => (
          <If
            when={"source" in row() ? (row() as { source: string; count: number }) : undefined}
            else={<SkillRow page={p} state={s} row={row() as Skill} />}
          >
            {(r) => (
              <View class="flex-row bg-muted/60 py-1">
                <Button variant="ghost" onPress={() => s.folded.update((v) => toggle(v, r().source))}>
                  <Icon icon={s.folded().includes(r().source) ? ChevronRight : ChevronDown} />
                  <Text>{`${r().source}   ${r().count}`}</Text>
                </Button>
              </View>
            )}
          </If>
        )}
      </List>
    </Pane>
  );
}
