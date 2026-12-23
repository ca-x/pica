import { signal } from "nsh";
import type { Option, Session } from "../ui/Common";
import type { ProfileData, Target } from "./models";
export type FileDraft = {
  agent: string;
  form: boolean;
  label: string;
  fields: {
    id: string;
    group: number;
    label: string;
    value: string;
    error: string | null;
    choices: Option[];
  }[];
  contents: { path: string; value: string }[];
  backup: string | null;
  target: Target | null;
  profile: ProfileData | null;
};
// Keep the opening snapshot independent from subsequent status/error events.
export function editorState(ui: Session, file: FileDraft) {
  const target = signal(file.target);
  const contents = signal(file.contents.map((f) => f.value));
  const options = signal<Record<string, string>>({});
  const previous = signal<string>();
  function change(id: string, value: string) {
    const next = { ...options() };
    if (file.fields.find((f) => f.id === id)?.value === value) delete next[id];
    else next[id] = value;
    options.set(next);
  }
  const write = (index: number, text: string) =>
    contents.update((values) => values.map((v, i) => (i === index ? text : v)));
  function backup() {
    if (file.backup === null) return;
    const before = previous();
    previous.set(before === undefined ? contents()[0] : undefined);
    write(0, before ?? file.backup);
  }
  const dirty = () =>
    Object.keys(options()).length > 0 ||
    contents().some((v, i) => v !== file.contents[i].value) ||
    target()?.some((v, i) => v !== file.target?.[i]);
  const cancel = () => ui.send({ type: "catalog", op: "cancel", dirty: !!dirty() });
  const save = () => {
    if (!ui.busy)
      ui.send({ type: "catalog", op: "save", target: target(), options: options(), contents: contents() });
  };
  return { target, contents, options, previous, change, write, backup, dirty, cancel, save };
}
