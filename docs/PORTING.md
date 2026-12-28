# Agent and feature selection in Pica Desktop

Behavioral reference: [CC Switch `0a1f5d2`](https://github.com/farion1231/cc-switch/tree/0a1f5d2cf18e2622f670500fe18c7ee8a869c785). This is a native NSH implementation, not a settings-file importer.

| CC Switch | Pica |
| --- | --- |
| `settings.rs`: `manages`, `managed_apps_after`, `set_app_managed` | `src/management.rs`: `Management::manages`, `validate`, `save`; `desktop/src/scope.rs`: `Session::change_scope` |
| `feature_disabled`, `disabled_features_after`, `features.ts` | `Management::enabled` (positive sense), `FEATURES`, `Session::change_scope` |
| `scope.rs`: `enabled_apps`, `Feature::apps`, `enabled_for`, `require_for` | `scope::targets`, `supports`, `available`; native navigation and command checks, plus the skill updater in `src/skills.rs` |
| `AppsPage`, `FeatureToggles` | `ManagedAgents`, `ScopeSettings` in `desktop/src/ui/Scope.tsx`; `scope::minimal` selects the provider switcher |

An absent `managedAgents` includes future agents. An explicit list needs at least one known agent. Pica displays registry order regardless of JSON order. Unknown `disabledFeatures` survive a round trip; enabling all features only removes known IDs. Disabling management does not delete files or separate shared skill directories.

Pica uses `~/.pica/management.json`, separate from CLI preferences, and starts with everything enabled rather than adding a first-run wizard. The five switches cover Pica's model browser, advanced edits, skills, MCP and prompts. There is no routing or stack dependency. With all five off, switching, undo and provider management remain accessible. Provider library refresh is separate from writing to agents.

## Regression coverage

| CC Switch `settings.rs` test | Pica coverage |
| --- | --- |
| `managed_apps_missing_means_every_app_is_managed`, `managed_apps_list_only_manages_listed_apps`, `disabled_features_keeps_ids_this_version_does_not_know` | `management::tests::defaults_manage_everything_and_preserve_unknown_features` |
| `the_last_app_shown_in_the_sidebar_cannot_be_disabled` | `management::tests::cannot_remove_last_known_agent` |
| `disabling_an_app_materializes_the_list_in_default_order`, `enabling_an_app_adds_it_back_in_default_order`, `disabled_features_is_a_blocklist_that_disappears_when_empty` | Desktop `tests::browse` → `customize` (toggle, restart, restore); `management::tests::invalid_settings_do_not_restore_default_access` checks the empty representation |

`destinations_need_both_a_feature_and_a_capable_managed_agent` covers capability filtering. `auto_update_skills_only_updates_managed_copies` checks that automatic updates respect both controls.

Verify with `cargo test --locked` at the repository root, then `nsh check && nsh build --release && cargo test --locked --features standalone` in `desktop/`. Rebuild the bundle before running headless tests: the Rust executable embeds the JS.

These checks passed on Linux, along with Chinese/light and English/dark GTK smoke tests for changing scope, switching between two providers, undoing a switch and restoring the defaults.
