use std::collections::{BTreeMap, BTreeSet};

fn catalog(json: &str) -> BTreeMap<String, BTreeSet<String>> {
    serde_json::from_str::<BTreeMap<String, String>>(json)
        .unwrap()
        .into_iter()
        .map(|(key, message)| {
            assert!(!message.trim().is_empty(), "{key}");
            let params = message
                .split("%{")
                .skip(1)
                .map(|part| part.split_once('}').unwrap().0.to_owned())
                .collect();
            (key, params)
        })
        .collect()
}

#[test]
fn locales_share_keys_and_arguments() {
    let labels = catalog(include_str!("../desktop/locales/zh-CN.json"));
    for agent in pica::agents::all().unwrap() {
        for field in agent.options() {
            assert!(
                labels.contains_key(&format!("option.{}", field.id)),
                "{} {}",
                agent.id,
                field.id
            );
        }
    }
    assert_eq!(
        catalog(include_str!("../desktop/locales/en.json")),
        catalog(include_str!("../desktop/locales/zh-CN.json"))
    );
}
