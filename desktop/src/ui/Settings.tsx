import { Scroll, signal, Text, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Icon } from "nsh-icon";
import { AppWindow, Bug, Check, ExternalLink, Sliders, Monitor, Puzzle, RotateCw, Scroll as ScrollIcon } from "nsh-icon-kubai";
import { Switch } from "nsh-ui";
import { Brand } from "pica/native";
import { Action, Choices, Entry, Pane, Toggle, type Screen } from "./Common";

export type Preferences = {
  prefs: {
    theme: string;
    omarchy: boolean;
    english: boolean;
    close_action: string;
    sync_minutes: number;
    link_skills: boolean;
    auto_update_skills: boolean;
  };
  palette: string | null;
  startup: string;
  linkAvailable: boolean;
  skills: boolean;
  count: number;
};
export type Release = {
  version: string;
  checking: boolean;
  updates: { automatic: boolean; install: boolean; proxy: string };
};
export function Section(p: { label: string; icon: string; children: JSX.Element }) {
  return (
    <View class="gap-3">
      <View class="flex-row gap-2 items-center pb-2 border-b border-border">
        <Icon icon={p.icon} size={17} />
        <Text class="font-semibold">{p.label}</Text>
      </View>
      {p.children}
    </View>
  );
}
function Row(p: { label: string; children: JSX.Element }) {
  return (
    <View class="flex-row flex-wrap gap-2 justify-between items-center">
      <Text class="text-sm font-medium">{p.label}</Text>
      {p.children}
    </View>
  );
}
export function Settings(p: Screen<Preferences>) {
  const prefs = () => p.data.prefs;
  const set = (delta: Partial<Preferences["prefs"]>) =>
    p.ui.send({ type: "preferences", prefs: { ...prefs(), ...delta } });
  return (
    <Pane>
      <Scroll class="flex-1">
        <View class="gap-6 max-w-190 pb-6">
          <Row label={t("scope.count", { count: p.data.count })}>
            <Action label={t("scope.title")} icon={Sliders} run={() => p.ui.navigate("scope")} />
          </Row>
          <Section label={t("prefs.interface")} icon={Monitor}>
            <Row label={t("prefs.language")}>
              <Choices
                label={t("prefs.language")}
                options={[
                  ["zh", "简体中文"],
                  ["en", "English"],
                ]}
                value={prefs().english ? "en" : "zh"}
                change={(v) => set({ english: v === "en" })}
              />
            </Row>
            <Row label={t("prefs.style")}>
              <Choices
                label={t("prefs.style")}
                options={[
                  ["pica", "Pica"],
                  ["omarchy", "Omarchy"],
                ]}
                value={prefs().omarchy ? "omarchy" : "pica"}
                change={(v) => set({ omarchy: v === "omarchy" })}
              />
            </Row>
            <Row label={t("prefs.theme")}>
              <Choices
                label={t("prefs.theme")}
                options={[
                  ["System", prefs().omarchy ? t("prefs.followOmarchy") : t("prefs.system")],
                  ["Light", t("prefs.light")],
                  ["Dark", t("prefs.dark")],
                ]}
                value={prefs().theme}
                change={(theme) => set({ theme })}
              />
            </Row>
            <If when={p.data.palette}>
              <Text class="text-sm text-muted-foreground">{t("prefs.palette", { name: p.data.palette ?? "" })}</Text>
            </If>
          </Section>
          <Section label={t("prefs.window")} icon={AppWindow}>
            <Row label={t("prefs.launch")}>
              <If when={p.data.startup === "loading"}>
                <Text>{t("prefs.launchChecking")}</Text>
              </If>
              <If when={p.data.startup === "unknown"}>
                <Text>{t("prefs.launchUnknownState")}</Text>
                <Action
                  label={t("prefs.launchRetry")}
                  icon={RotateCw}
                  run={() => p.ui.send({ type: "startup" })}
                />
              </If>
              <If when={p.data.startup === "on" || p.data.startup === "off"}>
                <Switch
                  accessibilityLabel={t("prefs.launchToggle")}
                  checked={p.data.startup === "on"}
                  onChange={({ checked }) => p.ui.send({ type: "startup", enabled: checked })}
                />
              </If>
            </Row>
            <Row label={t("prefs.close")}>
              <Choices
                label={t("prefs.close")}
                options={[
                  ["Ask", t("prefs.ask")],
                  ["Tray", t("app.hide")],
                  ["Quit", t("app.quit")],
                ]}
                value={prefs().close_action}
                change={(close_action) => set({ close_action })}
              />
            </Row>
          </Section>
          <Section label={t("prefs.sync")} icon={RotateCw}>
            <Toggle
              label={t("prefs.syncEnable")}
              value={!!prefs().sync_minutes}
              change={(v) => set({ sync_minutes: v ? 5 : 0 })}
            />
            <View class="flex-row flex-wrap gap-2">
              <Each of={[1, 5, 15, 30, 60]}>
                {(m) => (
                  <Choices
                    label={t("prefs.sync")}
                    options={[[String(m()), t("prefs.minutes", { count: m() })]]}
                    value={String(prefs().sync_minutes)}
                    change={(v) => set({ sync_minutes: Number(v) })}
                  />
                )}
              </Each>
            </View>
            <Text class="max-w-[34rem] text-pretty text-sm text-muted-foreground">{t("prefs.syncHint")}</Text>
          </Section>
          <If when={p.data.skills}>
            <Section label={t("prefs.skills")} icon={Puzzle}>
              <Row label={t("skills.mode")}>
                <Choices
                  label={t("skills.mode")}
                  options={[
                    ["copy", t("skills.copy")],
                    ["link", t("skills.link")],
                  ]}
                  value={prefs().link_skills ? "link" : "copy"}
                  change={(v) => set({ link_skills: v === "link" })}
                />
              </Row>
              <Text class="max-w-[34rem] text-pretty text-sm text-muted-foreground">
                {prefs().link_skills
                  ? p.data.linkAvailable
                    ? t("skills.modeHint")
                    : t("skills.linkUnavailable")
                  : t("skills.copyHint")}
              </Text>
              <Toggle
                label={t("prefs.skillAutoUpdate")}
                value={prefs().auto_update_skills}
                change={(auto_update_skills) => set({ auto_update_skills })}
              />
              <Text class="max-w-[34rem] text-pretty text-sm text-muted-foreground">{t("prefs.skillAutoUpdateHint")}</Text>
            </Section>
          </If>
        </View>
      </Scroll>
    </Pane>
  );
}
export function About(p: Screen<Release>) {
  const settings = signal(p.data.updates);
  const change = (v: Partial<Release["updates"]>) => settings.update((s) => ({ ...s, ...v }));
  const save = () =>
    p.ui.send({ type: "updates", settings: { ...settings(), proxy: settings().proxy.trim() } });
  return (
    <Pane>
      <Scroll class="flex-1">
        <View class="max-w-175 gap-6">
          <View class="flex-row flex-wrap items-center gap-3">
            <Brand />
            <Text class="text-xl font-semibold tabular-nums">{`Pica ${p.data.version}`}</Text>
            <Action
              primary
              disabled={p.data.checking}
              label={p.data.checking ? t("update.checking") : t("prefs.update")}
              icon={RotateCw}
              run={() => p.ui.send({ type: "checkUpdate" })}
            />
          </View>
          <Text class="max-w-[34rem] text-pretty text-muted-foreground">{t("about.description")}</Text>
          <Section label={t("update.settings")} icon={RotateCw}>
            <Toggle
              label={t("update.auto")}
              value={settings().automatic}
              change={(automatic) => change({ automatic })}
            />
            <If when={settings().automatic}>
              <Toggle
                label={t("update.silent")}
                value={settings().install}
                change={(install) => change({ install })}
              />
            </If>
            <Entry
              label={t("update.proxy")}
              value={settings().proxy}
              change={(proxy) => change({ proxy })}
              submit={save}
            />
            <Text class="max-w-[34rem] text-pretty text-sm text-muted-foreground">{t("update.hint")}</Text>
            <View class="flex-row">
              <Action label={t("update.save")} icon={Check} run={save} />
            </View>
          </Section>
          <Section label={t("about.links")} icon={ExternalLink}>
            <View class="flex-row flex-wrap gap-2">
              <Action
                label="GitHub"
                icon={ExternalLink}
                run={() => p.ui.send({ type: "link", target: "github" })}
              />
              <Action
                label={t("about.releases")}
                icon={ScrollIcon}
                run={() => p.ui.send({ type: "link", target: "releases" })}
              />
              <Action
                label={t("about.issues")}
                icon={Bug}
                run={() => p.ui.send({ type: "link", target: "issues" })}
              />
            </View>
          </Section>
        </View>
      </Scroll>
    </Pane>
  );
}
