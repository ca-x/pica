import { keymap, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { ArrowLeft, Check, Pencil, Plus, RotateCw, Trash, X } from "nsh-icon-kubai";
import { Button } from "nsh-ui";
import { Mark } from "pica/native";
import { Action, Entry, Pane, Picker, Toggle, type Screen, type Option } from "./Common";
import { IconAction } from "./Sidebar";

type Template = Option & {
  model: string;
  url: string;
  protocol: "openai" | "chat" | "anthropic" | "gemini" | "magpie";
  manual: boolean;
};
type Source = {
  name: string;
  favicon: string;
  icon: string;
  url: string;
  auto: boolean;
  model: string | null;
  kind: string;
  count: number;
};
export type Providers = { templates: Template[]; sources: Source[]; minimal: boolean; allResources: boolean };
export type Draft = {
  name: string;
  address: string;
  key: string;
  model: string;
  auto: boolean;
  template: string;
};
type Props = Screen<Providers> & { adding: boolean; draft?: Draft; remember: (v?: Draft) => void };
export function Sources(p: Props) {
  const pending = signal("");
  const editing = signal<Source>();
  const action = (action: string, name: string) => p.ui.send({ type: "source", action, name });
  return (
    <Pane>
      <Scroll class="flex-1">
        <View class="gap-4 max-w-236">
          <If
            when={(p.adding || editing()) && p.data.templates.length}
            else={
              <>
                <View class="flex-row flex-wrap items-center gap-3">
                  <If when={p.data.minimal}>
                    <Action icon={ArrowLeft} label={t("scope.switch")} run={() => p.ui.navigate("agents")} />
                  </If>
                  <Action
                    primary
                    icon={Plus}
                    label={t("nav.providers")}
                    run={() => p.ui.navigate("providers")}
                  />
                </View>
                <If when={!p.data.sources.length}>
                  <Text class="text-muted-foreground">{t("source.none")}</Text>
                </If>
                <Each of={p.data.sources} key={(s) => s.name}>
                  {(s) => (
                    <View class="flex-row flex-wrap items-center gap-2 py-3 border-b border-border">
                      <Mark name={s().icon} favicon={s().favicon} />
                      <View class="flex-1 min-w-32 gap-1">
                        <View class="flex-row gap-2 items-center">
                          <Button variant="ghost" onPress={() => action("browse", s().name)}>
                            {s().name}
                          </Button>
                          <Text class="shrink-0 text-sm text-muted-foreground tabular-nums">
                            {t("profile.count", { count: s().count })}
                          </Text>
                        </View>
                        <Text class="text-sm text-muted-foreground truncate">
                          {pending() === s().name ? t("source.keep") : `${s().kind}  ·  ${s().url}`}
                        </Text>
                      </View>
                      <If
                        when={pending() === s().name}
                        else={
                          <>
                            <If when={p.data.templates.some((o) => o.value === s().icon)}>
                              <IconAction
                                icon={Pencil}
                                label={t("source.edit")}
                                onPress={() => editing.set(s())}
                              />
                            </If>
                            <IconAction
                              icon={RotateCw}
                              label={t("source.refresh")}
                              onPress={() => action("refresh", s().name)}
                            />
                            <IconAction
                              icon={Trash}
                              label={t("source.remove")}
                              onPress={() => pending.set(s().name)}
                            />
                          </>
                        }
                      >
                        <IconAction icon={X} label={t("editor.cancel")} onPress={() => pending.set("")} />
                        <Action
                          danger
                          label={t("source.confirm")}
                          icon={Trash}
                          run={() => {
                            action("remove", s().name);
                            pending.set("");
                          }}
                        />
                      </If>
                    </View>
                  )}
                </Each>
              </>
            }
          >
            <Connection
              page={p}
              source={editing()}
              back={() => {
                editing.set(undefined);
                p.ui.navigate("sources");
              }}
            />
          </If>
        </View>
      </Scroll>
    </Pane>
  );
}
function Connection(p: { page: Props; source?: Source; back: () => void }) {
  const templates = () => p.page.data.templates;
  const template = (id: string) => templates().find((o) => o.value === id) ?? templates()[0];
  const initial = (o: Template, s?: Source): Draft => ({
    name: s?.name ?? o.value,
    address: s?.url ?? o.url,
    auto: s?.auto ?? true,
    model: s ? (s.model ?? "") : o.model,
    key: "",
    template: o.value,
  });
  const draft = signal(
    p.source ? initial(template(p.source.icon), p.source) : (p.page.draft ?? initial(template("magpie"))),
  );
  const selected = () => template(draft().template);
  const change = (delta: Partial<Draft>) => {
    draft.update((d) => ({ ...d, ...delta }));
    if (!p.source) p.page.remember(draft());
  };
  const save = () => {
    if (!p.page.ui.busy) {
      p.page.ui.send({ type: "connect", replace: !!p.source, ...draft() });
      if (!p.source) p.page.remember(undefined);
    }
  };
  keymap.bind("mod+s", save, { when: "always" });
  return (
    <View class="max-w-160 gap-4 pb-6">
      <View class="flex-row gap-3 items-center">
        <IconAction icon={ArrowLeft} label={t("source.back")} onPress={p.back} />
        <Mark name={selected().value} />
        <If
          when={p.source}
          else={
            <Picker
              label={t("provider.choose")}
              options={templates()}
              value={draft().template}
              fixed
              change={(v) => change(initial(template(v)))}
            />
          }
        >
          <Text class="font-semibold">{draft().name}</Text>
        </If>
      </View>
      <If when={!p.source}>
        <Entry
          label={t("source.name")}
          value={draft().name}
          change={(name) => change({ name })}
          submit={save}
        />
      </If>
      <Entry
        label={t(`source.${selected().protocol}`)}
        value={draft().address}
        change={(address) => change({ address })}
        submit={save}
      />
      <If when={draft().address.trim() && !/^https:\/\//i.test(draft().address.trim())}>
        <Text class="max-w-[34rem] text-pretty text-destructive text-sm">{t("source.warning")}</Text>
      </If>
      <Entry
        label={p.source ? t("source.reuse") : t("source.key")}
        value={draft().key}
        masked
        change={(key) => change({ key })}
        submit={save}
      />
      <If when={selected().manual}>
        <Entry
          label={t("source.model")}
          value={draft().model}
          change={(model) => change({ model })}
          submit={save}
        />
      </If>
      <Toggle
        label={p.page.data.allResources ? t("source.auto") : t("scope.resourceSync")}
        value={draft().auto}
        change={(auto) => change({ auto })}
      />
      <View class="flex-row">
        <Action primary label={t("source.save")} icon={Check} run={save} disabled={p.page.ui.busy} />
      </View>
    </View>
  );
}
