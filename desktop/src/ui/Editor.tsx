import { Clipboard, keymap, Scroll, signal, Text, View } from "nsh";
import { AlertDialog, Editor } from "nsh/base";
import { t } from "nsh/i18n";
import { ArrowLeft, Check, Copy, History, Save } from "nsh-icon-lucide";
import { Action, Entry, options, Pane, Picker, type Screen } from "./Common";
import { IconAction } from "./Sidebar";
import { editorState, type FileDraft } from "../state/draft";
import type { Target, ProfileData } from "../state/models";
export type { FileDraft };
function CopyValue(p: { text: string; label: string }) {
  const copied = signal<string>();
  return (
    <IconAction
      label={copied() === p.text ? t("editor.copied") : p.label}
      icon={copied() === p.text ? Check : Copy}
      onPress={async () => {
        const text = p.text;
        if ((await Clipboard.writeText(text)) !== "failed") copied.set(text);
      }}
    />
  );
}
export function Profile(p: { data: ProfileData; target: Target; change: (v: Target) => void }) {
  const source = () => p.data.sources.find((s) => s.name === p.target[0]);
  return (
    <View class="gap-3 p-4 rounded-(--radius) bg-muted/60">
      <Text class="max-w-[34rem] text-pretty text-sm text-muted-foreground">{p.data.hint}</Text>
      <View class="flex-row flex-wrap gap-3">
        <View class="flex-1 min-w-40 gap-1">
          <Text class="text-sm font-medium">{t("nav.sources")}</Text>
          <Picker
            fixed
            label={t("nav.sources")}
            value={p.target[0]}
            options={options(p.data.sources.map((s) => s.name))}
            change={(name) => {
              const ids = p.data.sources.find((s) => s.name === name)?.ids ?? [];
              p.change([name, ids.includes(p.target[1]) ? p.target[1] : (ids[0] ?? "")]);
            }}
          />
        </View>
        <View class="flex-1 min-w-48 gap-1">
          <Text class="text-sm font-medium">{t("profile.model")}</Text>
          <Picker
            fixed
            label={t("profile.model")}
            value={p.target[1]}
            options={options(source()?.ids ?? [])}
            change={(id) => p.change([p.target[0], id])}
          />
        </View>
      </View>
      <If when={p.data.manual}>
        <View class="flex-row items-center">
          <Text class="flex-1 min-w-0 truncate">{p.target[1]}</Text>
          <CopyValue text={p.target[1]} label={t("models.copyId")} />
        </View>
      </If>
      <Each of={source()?.urls ?? []} key={(u) => u.label}>
        {(u) => (
          <View class="flex-row items-center gap-2">
            <Text class="text-sm text-muted-foreground">{u().label}</Text>
            <Text class="flex-1 min-w-0 text-sm truncate">{u().url}</Text>
            <CopyValue text={u().url} label={t("models.copyUrl")} />
          </View>
        )}
      </Each>
    </View>
  );
}
export function EditorPage(p: Screen<FileDraft>) {
  const file = p.data;
  const state = editorState(p.ui, file);
  keymap.bind("mod+s", state.save, { when: "always" });
  keymap.bind("escape", state.cancel);
  const groups = [
    "form.reasoning",
    "form.roles",
    "form.limits",
    "form.permissions",
    "form.names",
    "form.session",
  ] as const;
  async function preview() {
    if (state.previous() === undefined && state.dirty()) {
      const answer = await AlertDialog.show({
        title: t("editor.unsaved"),
        description: t("editor.backupHint"),
        actions: [
          { id: "preview", label: t("editor.backup") },
          { id: "cancel", role: "cancel", label: t("editor.keepEditing") },
        ],
      });
      if (answer.action !== "preview") return;
    }
    state.backup();
  }
  return (
    <Pane>
      <View class="flex-row items-center flex-wrap gap-2">
        <Action
          icon={ArrowLeft}
          label={file.target ? t("profile.back") : t("editor.cancel")}
          run={state.cancel}
        />
        <View class="flex-1" />
        <If when={file.backup !== null}>
          <Action
            icon={History}
            label={state.previous() === undefined ? t("editor.backup") : t("editor.restoreDraft")}
            run={preview}
          />
        </If>
        <Action
          primary
          icon={Save}
          label={file.target ? t("profile.saveSwitch") : file.form ? t("form.save") : file.label}
          disabled={p.ui.busy}
          run={state.save}
        />
      </View>
      <If
        when={file.form}
        else={
          <>
            <Text class="max-w-[34rem] text-pretty text-sm text-muted-foreground">{t("editor.warning")}</Text>
            <If when={state.previous() !== undefined}>
              <Text class="font-medium">{t("editor.viewingBackup")}</Text>
            </If>
            <Each of={file.contents}>
              {(entry, index) => (
                <View class="flex-1 gap-2">
                  <Text class="text-sm truncate">{entry().path}</Text>
                  <Editor
                    class="flex-1 border border-border rounded-(--radius)"
                    value={state.contents()[index()]}
                    language={entry().path.split(".").pop()}
                    softWrap
                    onChange={({ value }) => state.write(index(), value)}
                  />
                </View>
              )}
            </Each>
          </>
        }
      >
        <Scroll class="flex-1">
          <View class="gap-4 max-w-225 pb-6">
            <If when={file.profile}>
              <Profile data={file.profile!} target={state.target()!} change={(v) => state.target.set(v)} />
            </If>
            <Each of={groups.filter((_, i) => file.fields.some((f) => f.group === i))}>
              {(group) => (
                <View class="gap-3 border-t border-border pt-4">
                  <Text class="font-semibold">{t(group())}</Text>
                  <View class="flex-row flex-wrap gap-4">
                    <Each of={file.fields.filter((f) => groups[f.group] === group())} key={(f) => f.id}>
                      {(f) => (
                        <View class="min-w-55 flex-1 gap-2">
                          <If
                            when={f().choices.length > 0}
                            else={
                              <Entry
                                label={f().label}
                                value={state.options()[f().id] ?? f().value}
                                change={(v) => state.change(f().id, v)}
                                submit={state.save}
                              />
                            }
                          >
                            <Text class="text-sm font-medium">{f().label}</Text>
                            <Picker
                              label={f().label}
                              options={f().choices}
                              value={state.options()[f().id] ?? f().value}
                              change={(v) => state.change(f().id, v)}
                            />
                          </If>
                          <If when={f().error}>
                            <Text class="text-destructive text-sm">{f().error}</Text>
                          </If>
                        </View>
                      )}
                    </Each>
                  </View>
                </View>
              )}
            </Each>
          </View>
        </Scroll>
      </If>
    </Pane>
  );
}
