import { signal } from "nsh";
import { type Session } from "./Common";
import { Settings, About, type Preferences, type Release } from "./Settings";
import { ScopeSettings, ManagedAgents, type ScopeData } from "./Scope";
import { Sources, type Providers, type Draft } from "./Sources";
import { Catalog, type Models } from "./Catalog";
import { EditorPage, type FileDraft } from "./Editor";
import { Resources, type Library } from "./Resources";
import { Skills, type SkillsData } from "./Skills";

export type Page = { route: string; data: unknown };
export function Screens(ui: Session & { page?: Page }) {
  const draft = signal<Draft>();
  const at = (route: string) => ui.page?.route === route;
  return (
    <>
      <If when={at("settings")}>
        <Settings ui={ui} data={ui.page!.data as Preferences} />
      </If>
      <If when={at("scope")}>
        <ScopeSettings ui={ui} data={ui.page!.data as ScopeData} />
      </If>
      <If when={at("managed")}>
        <ManagedAgents ui={ui} data={ui.page!.data as ScopeData} />
      </If>
      <If when={at("about")}>
        <About ui={ui} data={ui.page!.data as Release} />
      </If>
      <If when={at("sources") || at("providers")}>
        <Sources
          ui={ui}
          data={ui.page!.data as Providers}
          adding={at("providers")}
          draft={draft()}
          remember={(v) => draft.set(v)}
        />
      </If>
      <If when={at("model")}>
        <Catalog ui={ui} data={ui.page!.data as Models} />
      </If>
      <If when={at("agents")}>
        <Catalog ui={ui} data={ui.page!.data as Models} />
      </If>
      <If when={at("editor")}>
        <EditorPage ui={ui} data={ui.page!.data as FileDraft} />
      </If>
      <If when={at("prompt")}>
        <Resources ui={ui} data={ui.page!.data as Library} prompt />
      </If>
      <If when={at("mcp")}>
        <Resources ui={ui} data={ui.page!.data as Library} prompt={false} />
      </If>
      <If when={at("skill")}>
        <Skills ui={ui} data={ui.page!.data as SkillsData} individual={false} />
      </If>
      <If when={at("agent-skills")}>
        <Skills ui={ui} data={ui.page!.data as SkillsData} individual={true} />
      </If>
    </>
  );
}
