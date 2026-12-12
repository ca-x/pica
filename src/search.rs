use crate::Store;

#[derive(Clone, PartialEq, Default)]
pub struct Model {
    pub source: String,
    pub vendor: String,
    pub id: String,
    pub label: String,
    pub icon: String,
    pub favorite: bool,
    terms: String,
}
fn compact(input: &str) -> String {
    input
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
pub fn index(store: &Store) -> Vec<Model> {
    let mut rows = vec![];
    for (name, source) in &store.sources {
        for (id, vendor) in &source.models {
            let label = source.labels.get(id).cloned().unwrap_or_default();
            let terms = compact(&format!("{name} {vendor} {id} {label}"));
            rows.push(Model {
                favorite: store.favorites.contains(&(name.clone(), id.clone())),
                source: name.clone(),
                id: id.clone(),
                vendor: vendor.clone(),
                label,
                terms,
                icon: if source.kind == "magpie" {
                    vendor.clone()
                } else {
                    source.icon.clone()
                },
            });
        }
    }
    rows
}
pub fn find(rows: &[Model], query: &str, vendor: &str, source: &str) -> Vec<usize> {
    let words: Vec<_> = query.split_whitespace().map(compact).collect();
    let needle = compact(query);
    let mut hits = vec![];
    for (index, row) in rows.iter().enumerate() {
        if !vendor.is_empty() && !row.vendor.eq_ignore_ascii_case(vendor)
            || !source.is_empty() && row.source != source
            || !words.iter().all(|word| row.terms.contains(word))
        {
            continue;
        }
        let score = if needle.is_empty() || row.id.eq_ignore_ascii_case(query.trim()) {
            0
        } else {
            let tail = compact(row.id.rsplit('/').next().unwrap_or_default());
            if tail == needle {
                1
            } else if tail.starts_with(&needle) {
                2
            } else if tail.contains(&needle) {
                3
            } else {
                4
            }
        };
        hits.push((score, !row.favorite, index));
    }
    hits.sort_unstable();
    hits.into_iter().map(|(_, _, index)| index).collect()
}
