import { Scroll, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Icon } from "nsh-icon";
import {
  Bot,
  LayoutGrid,
  Database,
  Info,
  MessageSquare,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
  Puzzle,
  Settings,
} from "nsh-icon-kubai";
import { Button, Tooltip } from "nsh-ui";
import { Brand } from "pica/native";

export function IconAction(props: { label: string; icon: string; selected?: boolean; onPress: () => void }) {
  return (
    <Button
      variant={props.selected ? "secondary" : "ghost"}
      selected={props.selected}
      iconOnly
      accessibilityLabel={props.label}
      tooltip={<Tooltip>{props.label}</Tooltip>}
      onPress={props.onPress}
    >
      <Icon icon={props.icon} size={18} />
    </Button>
  );
}

export function Sidebar(props: {
  compact: boolean;
  section: string;
  sections: string[];
  minimal: boolean;
  toggle: () => void;
  navigate: (section: string) => void;
}) {
  function Destination(item: { id: string; icon: string; label: string }) {
    const selected = () => item.id === props.section;
    return (
      <View class={props.compact ? "group items-center" : "group"}>
        <Button
          size="lg"
          variant={selected() ? "secondary" : "ghost"}
          selected={selected()}
          iconOnly={props.compact}
          accessibilityLabel={item.label}
          tooltip={props.compact ? <Tooltip placement="right">{item.label}</Tooltip> : undefined}
          onPress={() => props.navigate(item.id)}
        >
          <View class={props.compact ? "" : "flex-1 flex-row items-center gap-3"}>
            <Icon icon={item.icon} size={18} />
            <If when={!props.compact}>
              <Text class={selected() ? "min-w-0 truncate text-sm font-semibold" : "min-w-0 truncate text-sm"}>{item.label}</Text>
            </If>
          </View>
        </Button>
      </View>
    );
  }

  return (
    <View class={props.compact ? "bg-sidebar border-e border-border w-16" : "bg-sidebar border-e border-border w-51"}>
      <View class="min-h-20 flex-row items-center justify-center px-3 gap-2">
        <If when={!props.compact}>
          <Brand />
          <Text class="flex-1 min-w-0 text-lg font-semibold">Pica</Text>
        </If>
        <IconAction
          icon={props.compact ? PanelLeftOpen : PanelLeftClose}
          label={props.compact ? t("nav.expand") : t("nav.collapse")}
          onPress={props.toggle}
        />
      </View>
      <Scroll class="flex-1">
        <View class="px-3 pb-3 gap-2">
          <If when={props.sections.includes("model")}>
            <Destination id="model" icon={LayoutGrid} label={t("nav.models")} />
          </If>
          <If when={props.sections.includes("agents")}>
            <Destination id="agents" icon={Bot} label={props.minimal ? t("scope.switch") : t("nav.agents")} />
          </If>
          <If when={!props.minimal}>
            <Destination id="sources" icon={Database} label={t("nav.sources")} />
          </If>
          <If when={props.sections.some((id) => ["skill", "mcp", "prompt"].includes(id))}>
            <View class="border-b border-border mx-2 my-3" />
          </If>
          <If when={props.sections.includes("skill")}>
            <Destination id="skill" icon={Puzzle} label={t("nav.skills")} />
          </If>
          <If when={props.sections.includes("mcp")}>
            <Destination id="mcp" icon={Plug} label="MCP" />
          </If>
          <If when={props.sections.includes("prompt")}>
            <Destination id="prompt" icon={MessageSquare} label={t("nav.prompts")} />
          </If>
        </View>
      </Scroll>
      <View class="p-3 gap-1 border-t border-border">
        <Destination id="settings" icon={Settings} label={t("nav.settings")} />
        <Destination id="about" icon={Info} label={t("nav.about")} />
      </View>
    </View>
  );
}
