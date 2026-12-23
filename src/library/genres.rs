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

    fn pick(&self, item: &Item) -> Option<&str> {
        let name = &*item.name;
        let (key, inferred) = title(name);
        let year = item.year.or(inferred);
        if let Some(entries) = self.titles.get(&(item.kind().into(), key)) {
            if let Some(y) = year {
                if let Some(g) = entries.get(&y) {
                    return Some(g);
                }
            } else if entries.len() == 1 {
                return entries.values().next().map(String::as_str);
            }
        }
        let tags = item
            .genres
            .iter()
            .map(|g| search::fold(g))
            .collect::<Vec<_>>();
        let fields = [name, &item.overview].map(|field| format!(" {} ", search::fold(field)));
        for rule in &self.rules {
            if rule.all.iter().all(|t| tags.contains(t))
                && ((rule.any.is_empty() && rule.phrases.is_empty())
                    || rule.any.iter().any(|t| tags.contains(t))
                    || rule.phrases.iter().any(|p| {
                        let phrase = format!(" {p} ");
                        fields.iter().any(|field| field.contains(&phrase))
                    }))
            {
                return Some(&rule.genre);
            }
        }
        None
    }

    pub(crate) fn retain_movie_genres(&self, items: &mut [Item], prev: &[Item]) {
        let mut known = Map::new();
        for old in prev.iter().filter(|i| i.kind() == "Movie") {
            let key = old.path.with_extension("");
            known
                .entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some(old));
        }
        for item in items
            .iter_mut()
            .filter(|i| i.kind() == "Movie" && i.genres.is_empty())
        {
            let Some(Some(old)) = known.get(&item.path.with_extension("")) else {
                continue;
            };
            if (old.year.is_none() || item.year.is_none() || old.year == item.year)
                && title(&old.name).0 == title(&item.name).0
            {
                item.genre_hint = if old
                    .path
                    .extension()
                    .unwrap_or_default()
                    .eq_ignore_ascii_case(item.path.extension().unwrap_or_default())
                {
                    old.genre_hint.clone()
                } else {
                    old.genres
                        .first()
                        .map(AsRef::as_ref)
                        .filter(|g| *g != self.fallback)
                        .map(Box::from)
                };
            }
        }
    }

    pub(crate) fn apply(&self, items: &mut [Item]) {
        let mut series = Map::new();
        for item in items
            .iter_mut()
            .filter(|i| matches!(i.kind(), "Movie" | "Series"))
        {
            let pick = self.pick(item);
            if pick.is_none()
                && let Some(hint) = item.genre_hint.clone()
            {
                item.set_genre(&hint);
                continue;
            }
            let g = pick.unwrap_or(&self.fallback);
            if item.kind() == "Series" {
                series.insert(item.key.clone(), g);
            }
            item.set_genre(g);
        }
        for item in items
            .iter_mut()
            .filter(|i| matches!(i.kind(), "Season" | "Episode"))
        {
            if let Some(g) = item.series_id.as_deref().and_then(|id| series.get(id)) {
                item.set_genre(g);
            }
        }
    }
}

impl Item {
    fn set_genre(&mut self, g: &str) {
        self.original_genres = Some(std::mem::replace(
            &mut self.genres,
            Box::new([SharedStr::from(g)]),
        ));
    }
}
