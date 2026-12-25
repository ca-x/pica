import { createMotion, Easing, keymap, reduceMotion, signal, Text, View, type JSX } from "nsh";
import { Icon } from "nsh-icon";
import { Search } from "nsh-icon-lucide";
import {
  Button,
  Input,
  Select,
  Switch,
  ToggleGroup,
  ToggleGroupItem,
  type InputRef,
} from "nsh-ui";

export type Option = { value: string; label: string };
export type Session = {
  send: (action: { type: string; [field: string]: unknown }) => void;
  navigate: (id: string) => void;
  narrow: boolean;
  busy: boolean;
};
export type Screen<T> = { ui: Session; data: T };
export function Pane(p: { children: JSX.Element }) {
  const motion = createMotion(
    reduceMotion()
      ? {}
      : {
          enter: {
            duration: 150,
            easing: Easing.bezier(0.16, 1, 0.3, 1),
            keyframes: { opacity: [0, 1], translateY: [8, 0] },
          },
        },
  );
  return (
    <View class="flex-1 gap-3" style={motion.style}>
      {p.children}
    </View>
  );
}
export function Action(p: {
  icon: string;
  label: string;
  run: () => void;
  primary?: boolean;
  danger?: boolean;
  disabled?: boolean;
}) {
  return (
    <Button
      variant={p.danger ? "destructive" : p.primary ? "default" : "outline"}
      disabled={p.disabled}
      accessibilityLabel={p.label}
      onPress={p.run}
    >
      <Icon icon={p.icon} size={16} />
      <Text>{p.label}</Text>
    </Button>
  );
}
export function SearchBox(p: {
  shortcut?: boolean;
  label: string;
  value: string;
  change: (v: string) => void;
  submit?: () => void;
}) {
  const input = signal<InputRef>();
  if (p.shortcut !== false) keymap.bind("mod+f", () => input()?.focus(), { when: "always" });
  return (
    <View class="flex-1 min-w-44 max-w-128 flex-row items-center gap-2 px-3 border border-input rounded-(--radius)">
      <Icon icon={Search} class="text-muted-foreground" />
      <Input
        ref={input}
        class="flex-1 min-w-0"
        variant="unstyled"
        value={p.value}
        placeholder={p.label}
        accessibilityLabel={p.label}
        cleanable
        onChange={({ value }) => p.change(value)}
        onSubmit={() => p.submit?.()}
      />
    </View>
  );
}
export function Picker(p: {
  label: string;
  options: Option[];
  value: string;
  change: (v: string) => void;
  fixed?: boolean;
}) {
  return (
    <Select
      class="w-full"
      items={p.options.map((o) => ({ value: o.value, title: o.label }))}
      searchable
      cleanable={!p.fixed}
      value={p.value || null}
      placeholder={p.label}
      accessibilityLabel={p.label}
      onChange={({ value }) => p.change(value ?? "")}
    />
  );
}
export const options = (values: string[]) => values.map((value) => ({ value, label: value }));
export function Choices(p: {
  label: string;
  options: [string, string][];
  value: string;
  change: (v: string) => void;
}) {
  return (
    <ToggleGroup
      variant="outline"
      role="radiogroup"
      accessibilityLabel={p.label}
      value={[p.value]}
      onChange={({ value }) => {
        if (value.length) p.change(value[0]);
      }}
    >
      <Each of={p.options} key={(o) => o[0]}>
        {(o) => <ToggleGroupItem value={o()[0]} labelClass="tabular-nums">{o()[1]}</ToggleGroupItem>}
      </Each>
    </ToggleGroup>
  );
}
export function Toggle(p: { label: string; value: boolean; change: (v: boolean) => void }) {
  return (
    <Switch checked={p.value} accessibilityLabel={p.label} onChange={({ checked }) => p.change(checked)}>
      <Text>{p.label}</Text>
    </Switch>
  );
}
export function Entry(p: {
  label: string;
  value: string;
  change: (v: string) => void;
  masked?: boolean;
  submit?: () => void;
}) {
  return (
    <View class="gap-1">
      <Text class="text-sm font-medium text-foreground">{p.label}</Text>
      <Input
        value={p.value}
        masked={p.masked}
        accessibilityLabel={p.label}
        onChange={({ value }) => p.change(value)}
        onSubmit={() => p.submit?.()}
      />
    </View>
  );
}
export function Empty(p: { label: string }) {
  return (
    <View class="py-10 items-center gap-3">
      <Icon icon={Search} size={26} class="text-muted-foreground" />
      <Text class="text-sm text-muted-foreground">{p.label}</Text>
    </View>
  );
}
