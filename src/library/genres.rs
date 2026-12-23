use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    overrides: Vec<Pick>,
    assignments: Vec<Pick>,
    rules: Vec<Rule>,
    fallback: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pick {
    kind: String,
    title: String,
    year: u32,
    genre: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    genre: String,
    #[serde(default)]
    all: Vec<String>,
    #[serde(default)]
    any: Vec<String>,
    #[serde(default)]
    phrases: Vec<String>,
}

pub(crate) struct Rules {
    titles: Map<(String, String), Map<u32, String>>,
    rules: Vec<Rule>,
    fallback: String,
}

fn title(s: &str) -> (String, Option<u32>) {
    let (name, year) = clean_title(s);
    (search::fold(&name), year)
}

impl Rules {
    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        let mut policy: Policy = serde_json::from_slice(bytes).ok()?;
        let mut titles = Map::<_, Map<_, _>>::new();
        for picks in [policy.assignments, policy.overrides] {
            let mut seen = std::collections::HashSet::new();
            for p in picks {
                let key = (p.kind, title(&p.title).0);
                if !matches!(key.0.as_str(), "Movie" | "Series")
                    || key.1.is_empty()
                    || !(1800..=2100).contains(&p.year)
                    || p.genre.trim().is_empty()
                    || !seen.insert((key.clone(), p.year))
                {
                    return None;
                }
                titles.entry(key).or_default().insert(p.year, p.genre);
            }
        }
        for rule in &mut policy.rules {
            if rule.genre.trim().is_empty()
                || (rule.all.is_empty() && rule.any.is_empty() && rule.phrases.is_empty())
            {
                return None;
            }
            for term in rule
                .all
                .iter_mut()
                .chain(&mut rule.any)
                .chain(&mut rule.phrases)
            {
                *term = search::fold(term);
                if term.is_empty() {
                    return None;
                }
            }
        }
        if policy.fallback.trim().is_empty() {
            return None;
        }
        Some(Self {
            titles,
            rules: policy.rules,
            fallback: policy.fallback,
        })
    }

    fn pick(&self, item: &Item) -> &str {
        let d = &item.data;
        let name = d["Name"].as_str().unwrap_or_default();
        let (key, inferred) = title(name);
        let year = d["ProductionYear"].as_u64().map(|v| v as u32).or(inferred);
        if let Some(entries) = self.titles.get(&(item.kind().into(), key)) {
            if let Some(y) = year {
                if let Some(g) = entries.get(&y) {
                    return g;
                }
            } else if entries.len() == 1 {
                return entries.values().next().unwrap();
            }
        }
        let tags = d["Genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
            .map(search::fold)
            .collect::<Vec<_>>();
        let text = format!(
            " {} {} ",
            search::fold(name),
            search::fold(d["Overview"].as_str().unwrap_or_default())
        );
        for rule in &self.rules {
            if rule.all.iter().all(|t| tags.contains(t))
                && ((rule.any.is_empty() && rule.phrases.is_empty())
                    || rule.any.iter().any(|t| tags.contains(t))
                    || rule
                        .phrases
                        .iter()
                        .any(|p| text.contains(&format!(" {p} "))))
            {
                return &rule.genre;
            }
        }
        &self.fallback
    }

    pub(crate) fn retain_movie_genres(&self, items: &mut [Item], prev: &[Item]) {
        let mut known = Map::new();
        for old in prev.iter().filter(|i| i.kind() == "Movie") {
            let Some(g) = old.data["Genres"][0]
                .as_str()
                .filter(|g| *g != self.fallback)
            else {
                continue;
            };
            let key = old.path.with_extension("");
            known
                .entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some((old, g)));
        }
        for item in items
            .iter_mut()
            .filter(|i| i.kind() == "Movie" && i.data["Genres"][0].is_null())
        {
            let Some(Some((old, g))) = known.get(&item.path.with_extension("")) else {
                continue;
            };
            let before = &old.data["ProductionYear"];
            let now = &item.data["ProductionYear"];
            if (before.is_null() || now.is_null() || before == now)
                && title(old.data["Name"].as_str().unwrap_or_default()).0
                    == title(item.data["Name"].as_str().unwrap_or_default()).0
            {
                item.genre_hint = Some((*g).to_owned());
            }
        }
    }

    pub(crate) fn apply(&self, items: &mut [Item]) {
        let mut series = Map::new();
        for item in items
            .iter_mut()
            .filter(|i| matches!(i.kind(), "Movie" | "Series"))
        {
            let g = self.pick(item);
            if g == self.fallback
                && let Some(hint) = item.genre_hint.clone()
            {
                item.set_genre(&hint);
                continue;
            }
            if item.kind() == "Series" {
                series.insert(item.key.clone(), g);
            }
            item.set_genre(g);
        }
        for item in items
            .iter_mut()
            .filter(|i| matches!(i.kind(), "Season" | "Episode"))
        {
            if let Some(g) = item.data["SeriesId"].as_str().and_then(|id| series.get(id)) {
                item.set_genre(g);
            }
        }
    }
}

impl Item {
    fn set_genre(&mut self, g: &str) {
        self.original_genres = Some((self.data["Genres"].take(), self.data["GenreItems"].take()));
        self.data["Genres"] = json!([g]);
        self.data["GenreItems"] = json!([{"Name":g,"Id":&hash(g)[..32]}]);
    }
}
