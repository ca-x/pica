import { reduceMotion, Scroll, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Icon } from "nsh-icon";
import {
  Bot,
  Boxes,
  Database,
  Info,
  MessageSquare,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
  Puzzle,
  Settings,
} from "nsh-icon-lucide";
import { Button, Tooltip } from "nsh-longbridge";
import { Brand } from "pica/native";

const hoverMotion = "transition-transform duration-140 ease-out group-hover:scale-110";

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
            <View class={reduceMotion() ? "" : hoverMotion}>
              <Icon icon={item.icon} size={18} />
            </View>
            <If when={!props.compact}>
              <Text class={selected() ? "text-sm font-semibold" : "text-sm"}>{item.label}</Text>
            </If>
          </View>
        </Button>
      </View>
    );
  }

  return (
    <View class="bg-sidebar border-r border-border" style={{ width: props.compact ? 64 : 204 }}>
      <View class="h-20 flex-row items-center justify-center px-3 gap-2">
        <If when={!props.compact}>
          <Brand />
          <Text class="flex-1 text-xl font-semibold">Pica</Text>
        </If>
        <IconAction
          icon={props.compact ? PanelLeftOpen : PanelLeftClose}
          label={props.compact ? t("nav.expand") : t("nav.collapse")}
          onPress={props.toggle}
        />
      </View>
      <Scroll class="flex-1">
        <View class="px-3 pb-3 gap-2">
          <Destination id="model" icon={Boxes} label={t("nav.models")} />
          <Destination id="agents" icon={Bot} label={t("nav.agents")} />
          <Destination id="sources" icon={Database} label={t("nav.sources")} />
          <View class="border-b border-border mx-2 my-3" />
          <Destination id="skill" icon={Puzzle} label={t("nav.skills")} />
          <Destination id="mcp" icon={Plug} label="MCP" />
          <Destination id="prompt" icon={MessageSquare} label={t("nav.prompts")} />
        </View>
      </Scroll>
      <View class="p-3 gap-1 border-t border-border">
        <Destination id="settings" icon={Settings} label={t("nav.settings")} />
        <Destination id="about" icon={Info} label={t("nav.about")} />
      </View>
    </View>
  );
}
