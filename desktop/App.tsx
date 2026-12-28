import { computed, mount, signal, type Signal, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { Copy, RotateCw, Undo2, X } from "nsh-icon-kubai";
import { Spinner } from "nsh-ui";
import { Workspace, type ShellState, type WorkspaceRef } from "pica/native";
import { IconAction, Sidebar } from "./src/ui/Sidebar";

import { Screens, type Page } from "./src/ui/Screens";

function App(workspace: Signal<WorkspaceRef | undefined>) {
  const page = signal<Page>();
  const state = signal<ShellState>();
  const narrow = signal(false);
  const collapsed = signal(false);
  const expanded = signal(false);
  const compact = computed(() => (narrow() ? !expanded() : collapsed()));

  return (
    <View
      class="flex-1 flex-row bg-background text-foreground font-sans text-base"
      onLayout={({ bounds }) => narrow.set(bounds.size.width < 800)}
    >
      <Sidebar
        compact={compact()}
        section={state()?.section ?? ""}
        sections={state()?.sections ?? []}
        minimal={!!state()?.minimal}
        toggle={() => (narrow() ? expanded : collapsed).update((value) => !value)}
        navigate={(section) => {
          expanded.set(false);
          workspace()?.navigate(section);
        }}
      />
      <View class={narrow() ? "flex-1 p-3 gap-3" : "flex-1 p-6 gap-4"}>
        <View class="min-h-9 flex-row items-center gap-2">
          <Text role="header" class="flex-1 min-w-0 text-xl font-semibold">
            {state()?.title ?? "Pica"}
          </Text>
          <If
            when={state()?.busy}
            else={
              <If when={state()?.canSync}>
                <IconAction icon={RotateCw} label={t("app.sync")} onPress={() => workspace()?.sync()} />
              </If>
            }
          >
            <Spinner size="sm" accessibilityLabel={t("app.busy")} />
          </If>
        </View>
        <If when={state()?.error}>
          <View class="gap-2 p-3 bg-muted rounded-(--radius)">
            <Text class="max-w-[34rem] text-pretty text-destructive" accessibilityLiveRegion="assertive">
              {state()?.error}
            </Text>
            <View class="flex-row gap-2">
              <IconAction icon={Copy} label={t("app.copyDetails")} onPress={() => workspace()?.copyError()} />
              <IconAction
                icon={X}
                label={t("app.dismissError")}
                onPress={() => workspace()?.dismissError()}
              />
            </View>
          </View>
        </If>
        <Workspace
          ref={workspace}
          class="absolute w-0 h-0"
          onChange={({ value }) => {
            if (value.section !== state()?.section) expanded.set(false);
            state.set(value);
          }}
          onPage={({ value }) => page.set(JSON.parse(value))}
        />
        <Screens
          page={page()}
          narrow={narrow()}
          busy={!!state()?.busy}
          send={(action) => workspace()?.dispatch(JSON.stringify(action))}
          navigate={(id) => workspace()?.navigate(id)}
        />
        <If when={state()?.message || state()?.canUndo}>
          <View class="flex-row items-center gap-2">
            <Text class="flex-1 min-w-0 text-sm tabular-nums" accessibilityLiveRegion="polite">
              {state()?.message}
            </Text>
            <If when={state()?.canUndo}>
              <IconAction icon={Undo2} label={t("models.undo")} onPress={() => workspace()?.undo()} />
            </If>
          </View>
        </If>
      </View>
    </View>
  );
}

mount(() => {
  const workspace = signal<WorkspaceRef | undefined>(undefined);
  return (
    <Window
      id="main"
      closeOnPress={false}
      onFocusChange={({ focused }) => {
        if (focused) workspace()?.dispatch(JSON.stringify({ type: "focus" }));
      }}
      onClosePress={({ reason }) =>
        workspace()?.dispatch(JSON.stringify({ type: "close", system: reason === "system" }))
      }
    >
      {() => App(workspace)}
    </Window>
  );
});
