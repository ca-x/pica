import { computed, List, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { ArrowLeft, Bot, Check, ChevronRight, Database, Sliders } from "nsh-icon-kubai";
import { Switch } from "nsh-ui";
import { Mark } from "pica/native";
import { Action, Empty, Pane, SearchBox, type Screen } from "./Common";
import { Section } from "./Settings";
import { IconAction } from "./Sidebar";

type Choice = { id: string; enabled: boolean };
export type ScopeData = {
  current: string;
  count: number;
  total: number;
  rows: (Choice & { name: string })[] | null;
  features: (Choice & { id: "model" | "advanced" | "skill" | "mcp" | "prompt"; supported: boolean })[];
};

export function ScopeSettings(p: Screen<ScopeData>) {
  const all = (enabled: boolean) => p.ui.send({ type: "scope", op: "allFeatures", enabled });
  return (
    <Pane>
      <View class="items-start">
        <Action icon={ArrowLeft} label={t("scope.settings")} run={() => p.ui.navigate("settings")} />
      </View>
      <Scroll class="flex-1">
        <View class="gap-6 max-w-190 pb-6">
          <Section label={t("scope.agents")} icon={Bot}>
            <View class="flex-row flex-wrap gap-2 justify-between items-center">
              <Text class="text-sm tabular-nums">{t("scope.count", { count: p.data.count })}</Text>
              <Action icon={ChevronRight} label={t("scope.choose")} run={() => p.ui.navigate("managed")} />
            </View>
            <Text class="text-sm text-muted-foreground text-pretty max-w-[34rem]">{t("scope.hint")}</Text>
          </Section>
          <Section label={t("scope.features")} icon={Sliders}>
            <View class="flex-row flex-wrap gap-2">
              <Action
                label={t("scope.minimal")}
                icon={Database}
                disabled={p.ui.busy || !p.data.features.some((f) => f.enabled)}
                run={() => all(false)}
              />
              <Action
                label={t("scope.full")}
                icon={Check}
                disabled={p.ui.busy || p.data.features.every((f) => f.enabled)}
                run={() => all(true)}
              />
            </View>
            <Each of={p.data.features} key={(f) => f.id}>
              {(f) => (
                <View class="flex-row items-center gap-3 min-h-9">
                  <View class="flex-1 min-w-0">
                    <Text class="text-sm font-medium">{t(`scope.${f().id}`)}</Text>
                    <If when={!f().supported}>
                      <Text class="text-sm text-muted-foreground">{t("scope.unsupported")}</Text>
                    </If>
                  </View>
                  <Switch
                    accessibilityLabel={t(`scope.${f().id}`)}
                    checked={f().enabled}
                    disabled={p.ui.busy}
                    onChange={({ checked }) => p.ui.send({ type: "scope", op: "feature", id: f().id, enabled: checked })}
                  />
                </View>
              )}
            </Each>
          </Section>
        </View>
      </Scroll>
    </Pane>
  );
}

export function ManagedAgents(p: Screen<ScopeData>) {
  const query = signal("");
  const matches = computed(() => {
    const q = query().trim().toLowerCase();
    return (p.data.rows ?? []).filter((a) => `${a.name} ${a.id}`.toLowerCase().includes(q));
  });
  return (
    <Pane>
      <View class="flex-1 gap-3 max-w-190">
        <View class="flex-row items-center gap-2">
          <IconAction icon={ArrowLeft} label={t("scope.back")} onPress={() => p.ui.navigate("scope")} />
          <SearchBox label={t("scope.search")} value={query()} change={(value) => query.set(value)} />
        </View>
        <View class="flex-row flex-wrap items-center gap-2">
          <Text class="text-sm font-medium tabular-nums flex-1 min-w-32">{t("scope.count", { count: p.data.count })}</Text>
          <If when={p.data.current}>
            <Action
              icon={Bot}
              label={t("scope.only", { name: p.data.current })}
              disabled={p.ui.busy || p.data.count === 1}
              run={() => p.ui.send({ type: "scope", op: "onlyCurrent" })}
            />
          </If>
          <Action
            icon={Check}
            label={t("scope.all")}
            disabled={p.ui.busy || p.data.count === p.data.total}
            run={() => p.ui.send({ type: "scope", op: "allAgents" })}
          />
        </View>
        <Text class="text-sm text-muted-foreground">{t("scope.last")}</Text>
        <If when={!matches().length}><Empty label={t("scope.empty")} /></If>
        <List class="flex-1 border-t border-border" each={matches()} keyExtractor={(a) => a.id} estimatedItemSize={52}>
          {(a) => (
            <View class="flex-row gap-3 items-center min-h-13 py-2 border-b border-border">
              <Mark name={a().id} agent />
              <Text class="flex-1 min-w-0 text-sm font-medium">{a().name}</Text>
              <Switch
                accessibilityLabel={a().name}
                checked={a().enabled}
                disabled={p.ui.busy || (a().enabled && p.data.count === 1)}
                onChange={({ checked }) => p.ui.send({ type: "scope", op: "agent", id: a().id, enabled: checked })}
              />
            </View>
          )}
        </List>
      </View>
    </Pane>
  );
}
